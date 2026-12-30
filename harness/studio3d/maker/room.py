"""Each chat's models and cards. The words are kept by the web server; this keeps what the tools made.

A tool run reports what happens as it goes: working{text}, model{...}, ask{ask,text,cost,picture}, answered{ask,yes},
picture{url,text}, found{words,results,sites}, job{...}, print{job,ticket,printer,filament}. Each carries `call`, the tool call it belongs to, so the page can
put the card in the right place, and can still do so after a reload.
"""
from __future__ import annotations

import base64
import contextvars
import json
import os
import queue
import re
import secrets
import threading
import time

from ..app.people import RIGHTS
from . import asks
from .tools import Work, seen

CHAT = re.compile(r"[a-z0-9][a-z0-9-]{0,47}")
QUIET = 15          # seconds between signs of life while a tool works


class Chat:
    def __init__(self, room: "Room", cid: str):
        self.id = cid
        self.turn = threading.Lock()                # one thing at a time changes the model
        self._stops = self._mine = 0                # stops so far, and how many there were when this run was asked for
        self._call: str | None = None
        self._out: queue.SimpleQueue | None = None
        self.work = Work(room.root, cid, room.out, self._emit, lambda: self._stops != self._mine, room.lock, may=room.may)
        self._log = os.path.join(self.work.dir, "events.jsonl")

    def _emit(self, **e) -> None:
        e = {"call": self._call, "at": round(time.time(), 1), **e}
        if e["type"] != "working":
            with open(self._log, "a", encoding="utf-8") as f:
                f.write(json.dumps(e) + "\n")
        if self._out:
            self._out.put(e)

    def events(self) -> list[dict]:
        try:
            with open(self._log, encoding="utf-8") as f:
                return [json.loads(x) for x in f if x.endswith("\n")]
        except FileNotFoundError:
            return []

    def run(self, call: str, tool: str, inputs: dict):
        """Yields events, then one {"type": "result", content, error}. The tool finishes even if nobody is listening."""
        out: queue.SimpleQueue = queue.SimpleQueue()
        stops = self._stops

        def go():
            with self.turn:
                self._call, self._out, self._mine = call, out, stops
                try:
                    if self.work.stopped():
                        raise RuntimeError("The person pressed stop before this ran.")
                    r = {"content": [self._light(b) for b in self.work.run(tool, inputs)], "error": False}
                except Exception as e:
                    r = {"content": [{"type": "text", "text": (str(e) or type(e).__name__)[-3000:]}], "error": True}
                finally:
                    self._call = self._out = None
            out.put({"type": "result", **r})
        threading.Thread(target=contextvars.copy_context().run, args=(go,), daemon=True).start()
        while True:
            try:
                e = out.get(timeout=QUIET)
            except queue.Empty:
                e = {"type": "waiting"}
            yield e
            if e["type"] == "result":
                return

    def _light(self, b: dict) -> dict:
        """Pictures are kept as files and passed on as links, so a long chat stays small."""
        if b["type"] != "image":
            return b
        data = base64.b64decode(b["source"]["data"])
        ext = {"image/png": "png", "image/jpeg": "jpg", "image/webp": "webp"}.get(b["source"]["media_type"])
        if not ext:
            return {"type": "text", "text": "[a picture in a format that can't be shown]"}
        return {"type": "image", "url": seen(self.work, data, ext)}

    def adjust(self, values: dict) -> dict:
        if not self.turn.acquire(blocking=False):
            raise ValueError("still working on the last message; wait or press stop")
        try:
            return self.work.card(self.work.by_hand(values))
        finally:
            self.turn.release()

    def open(self, source: str, params: dict | None = None) -> dict:
        """Bring in a model the person already has, for a page that is about to talk about it."""
        if not self.turn.acquire(blocking=False):
            raise ValueError("still working on the last message; wait or press stop")
        try:
            return self.work.card(self.work.open(source, params))
        finally:
            self.turn.release()

    def stop(self) -> None:
        """Stops what is running or queued, and withdraws its question."""
        self._stops += 1
        for a in asks.pending(self.work.root):
            if a["chat"] == self.id:
                try:
                    asks.answer(self.work.root, a["id"], False)
                except ValueError:
                    pass                                # the tool withdrew it first


class Room:
    """Every chat, for one output folder."""

    def __init__(self, out: str, lock=None, may=lambda: frozenset(RIGHTS)):
        self.may = may                              # what its owner may do right now
        self.out = os.path.abspath(out)
        self.root = os.path.join(self.out, "_maker")
        self.lock = lock or threading.Lock()
        self._chats: dict[str, Chat] = {}
        self._guard = threading.Lock()
        os.makedirs(self.root, exist_ok=True)

    def new(self) -> Chat:
        return self.get(secrets.token_hex(6), new=True)

    def get(self, cid: str, new: bool = False) -> Chat:
        if not CHAT.fullmatch(cid or "") or not (new or os.path.isdir(os.path.join(self.root, cid))):
            raise ValueError("unknown chat")
        with self._guard:
            if cid not in self._chats:
                self._chats[cid] = Chat(self, cid)
            return self._chats[cid]

    def unfinished(self) -> bool:
        with self._guard:
            return any(c.turn.locked() for c in self._chats.values())

    def previews(self) -> dict[str, str]:
        out = {}
        for n in os.listdir(self.root):
            if CHAT.fullmatch(n) and (vs := self.get(n).work.versions()):
                out[n] = f"/api/maker/file?chat={n}&name=v{vs[-1]}/preview.png"
        return out

    def questions(self) -> list[dict]:
        return asks.pending(self.root)
