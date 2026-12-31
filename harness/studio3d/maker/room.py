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
import sys
import threading
import time

from .. import journal, keep, rust
from ..app.people import RIGHTS
from . import asks
from .tools import Work, seen

CHAT = re.compile(r"[a-z0-9][a-z0-9-]{0,47}")
CALL = re.compile(r"[\w-]{1,120}")
QUIET = 15          # seconds between signs of life while a tool works


def _said(text: str) -> dict:
    return {"content": [{"type": "text", "text": text}], "error": True}


class Chat:
    def __init__(self, room: "Room", cid: str):
        self.id = cid
        self.turn = rust.Turn(f"turn:{os.path.join(room.root, cid)}")                # one thing at a time changes the model
        self._going: set[str] = set()               # calls at work, or waiting for their turn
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

    # ---- so a restart never makes a tool run twice

    def _kept(self, call: str) -> str:
        if not CALL.fullmatch(call):
            raise ValueError("bad request")
        return os.path.join(self.work.dir, "calls", call + ".json")

    def _write(self, call: str, d: dict) -> None:
        path = self._kept(call)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        keep.write_json(path, d)

    def _tidy(self) -> None:
        d = os.path.join(self.work.dir, "calls")
        for n in os.listdir(d) if os.path.isdir(d) else ():
            p = os.path.join(d, n)
            if time.time() - os.path.getmtime(p) > 2 * 24 * 3600:
                os.remove(p)

    def _ended(self, call: str) -> dict:
        """How a call from before a restart ended, as its result. It is never run again from here."""
        try:
            with open(self._kept(call), encoding="utf-8") as f:
                d = json.load(f)
        except FileNotFoundError:
            return _said("The app restarted before this began, so nothing was done. Call it again if it is still wanted.")
        if d.get("result"):
            return d["result"]
        mine = [e for e in self.events() if e.get("call") == call]
        if task := next((e["task"] for e in reversed(mine) if e["type"] == "task"), None):
            return _said(f"The app restarted while Meshy was working. It is already paid for: call {d.get('tool')} again with the same inputs and "
                         f"task {task} to pick it up for free. Without the task it would be charged twice.")
        asked = [e["ask"] for e in mine if e["type"] == "ask"]
        if asked and not any(e["type"] == "answered" and e["ask"] == asked[-1] for e in mine):
            return _said("The app restarted while this waited for the person's yes, so nothing was done. Call it again with the same inputs if it is still wanted.")
        return _said("The app restarted while this was running, so it is unclear if it finished. Look first at what is there now: the current model, the printer or "
                     "the prints. Repeat it only if it clearly didn't happen. If it cost money or told a printer to do something, ask the person before you repeat it.")

    def again(self, call: str):
        """Like run, for a call that was already made: its result, once it has one."""
        self._kept(call)
        if rust.on():
            yield from self._in_rust(call=call, again=True)
            return
        while call in self._going:                             # the web server lost the line, but the tool is at work or waits its turn
            time.sleep(0.2)
            yield {"type": "waiting"}
        while not self.turn.acquire(timeout=QUIET):
            yield {"type": "waiting"}
        try:
            r = self._ended(call)
        finally:
            self.turn.release()
        yield {"type": "result", **r}

    def _in_rust(self, **what):
        """Follows it from a thread of its own, so it hears what its person may do until the end, also when nobody listens anymore."""
        out: queue.SimpleQueue = queue.SimpleQueue()
        work = Work(self.work.root, self.id, self.work.out, lambda **e: out.put(e), may=self.work.may)

        def go():
            try:
                out.put(work.go(**what))
            except Exception as e:
                out.put({"type": "result", **_said(str(e) or type(e).__name__)})
        threading.Thread(target=contextvars.copy_context().run, args=(go,), daemon=True).start()
        yield from self._until_done(out)

    @staticmethod
    def _until_done(out: queue.SimpleQueue):
        while True:
            try:
                e = out.get(timeout=QUIET)
            except queue.Empty:
                e = {"type": "waiting"}
            yield e
            if e["type"] == "result":
                return

    def run(self, call: str, tool: str, inputs: dict):
        """Yields events, then one {"type": "result", content, error}. The tool finishes even if nobody is listening."""
        self._kept(call)
        if rust.on():
            yield from self._in_rust(call=call, tool=tool, inputs=inputs)
            return
        out: queue.SimpleQueue = queue.SimpleQueue()
        stops = self._stops

        def go():
            try:
                work()
            finally:
                self._going.discard(call)

        def work():
            with self.turn:
                self._call, self._out, self._mine = call, out, stops
                try:
                    self._tidy()
                    self._write(call, {"tool": tool, "at": time.time()})
                    if self.work.stopped():
                        raise RuntimeError("The person pressed stop before this ran.")
                    r = {"content": [self._light(b) for b in self.work.run(tool, inputs)], "error": False}
                except Exception as e:
                    if not self.work.stopped():
                        journal.note("chat.step", error=e)
                    r = {"content": [{"type": "text", "text": (str(e) or type(e).__name__)[-3000:]}], "error": True}
                finally:
                    self._call = self._out = None
                try:
                    self._write(call, {"tool": tool, "at": time.time(), "result": r})
                except OSError as e:
                    journal.note("chat.unkept", error=e)
                    print(f"a tool's result was not kept: {e}", file=sys.stderr)
            out.put({"type": "result", **r})
        self._going.add(call)
        threading.Thread(target=contextvars.copy_context().run, args=(go,), daemon=True).start()
        yield from self._until_done(out)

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
        if rust.on():
            return rust.ask("chat.adjust", {"desk": self.work.desk(), "values": values})
        if not self.turn.acquire(blocking=False):
            raise ValueError("still working on the last message; wait or press stop")
        try:
            return self.work.card(self.work.by_hand(values))
        finally:
            self.turn.release()

    def open(self, source: str, params: dict | None = None) -> dict:
        """Bring in a model the person already has, for a page that is about to talk about it."""
        if rust.on():
            return rust.ask("chat.open", {"desk": self.work.desk(), "source": source, "params": params or {}})
        if not self.turn.acquire(blocking=False):
            raise ValueError("still working on the last message; wait or press stop")
        try:
            return self.work.card(self.work.open(source, params))
        finally:
            self.turn.release()

    def stop(self) -> None:
        """Stops what is running or queued, and withdraws its question."""
        if rust.on():
            return rust.ask("chat.stop", {"desk": self.work.desk()})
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

    def previews(self) -> dict[str, str]:
        out = {}
        for n in os.listdir(self.root):
            if CHAT.fullmatch(n) and (vs := self.get(n).work.versions()):
                out[n] = f"/api/maker/file?chat={n}&name=v{vs[-1]}/preview.png"
        return out

    def questions(self) -> list[dict]:
        return asks.pending(self.root)
