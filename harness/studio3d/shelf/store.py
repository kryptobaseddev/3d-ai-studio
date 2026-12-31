"""What people keep: who owns each model and template, who may see it, and where its files are.

Only this module opens library.db and the folder beside it. Every item has a random id for good, so names can change and
repeat, and sharing changes one field and moves no files. `owner` may pass to someone else; `maker` never does. A model or a template's shape is written once into
<id>/v<version>/; only the words on a template change in place.
`who` is always a person's sign-in id. Nothing here knows about folders on a NAS or about browsers.

`_db(who)` sees and changes only what that person may: `items` and `marks` are then filtered views in front of the tables, and a trigger stops a change to
somebody else's row, whatever a query says. Changes name the table itself (`main.items`). `_db(EVERYONE)` is for what goes across people, and stands only where
the rule is checked beside it. web/src/server/rows.server.ts does the same for chats and accounts.

All of it has a Rust twin, which is what runs: change both (rust/shelf).
"""
from __future__ import annotations

import contextlib
import functools
import json
import os
import re
import secrets
import shutil
import sqlite3
import threading
import time

from .. import rust
from ..profiles import config_dir

KINDS, SEEN = ("model", "template"), ("private", "shared")
WORDS = {"name": 80, "note": 400, "collection": 120}
_ID = re.compile(r"[mt][a-z0-9]{11}")
_LETTERS = "23456789abcdefghjkmnpqrstuvwxyz"
_lock = threading.RLock()
_ready: set[str] = set()
VERSION = 1
SCHEMA = """
create table if not exists items (
  id text primary key, kind text not null, owner text not null, maker text not null, creator text not null default '', visibility text not null default 'private',
  name text not null, note text not null default '', collection text not null default '', version integer not null default 1,
  file text not null default '', sha text not null default '', size integer not null default 0, about text not null default '{}',
  copy_of text, was text, was_shared integer not null default 0, gone integer not null default 0, made real not null, changed real not null);
create index if not exists items_owner on items (owner, gone);
create index if not exists items_sha on items (sha);
create table if not exists marks (person text not null, item text not null, star integer not null default 0, hide integer not null default 0,
  primary key (person, item));
create table if not exists facts (what text primary key, value text not null);
"""
EVERYONE = None
both = functools.partial(rust.either, area="shelf")
# temporary: these belong to one connection and are never in the file
_OTHER = "begin select raise(abort, 'that belongs to someone else'); end;"
GUARD = """
create temp view items as select * from main.items where owner = me() or visibility = 'shared';
create temp view marks as select * from main.marks where person = me();
""" + "".join(f"create temp trigger {t}_{name} before {what} on main.{t} when {row}.{col} is not me() {_OTHER}\n"
              for t, col in (("items", "owner"), ("marks", "person"))
              for name, what, row in (("add", "insert", "new"), ("from", "update", "old"), ("to", "update", "new"), ("drop", "delete", "old")))


def root() -> str:
    return os.path.join(config_dir(), "library")


@contextlib.contextmanager
def _db(who: str | None):
    if who is not EVERYONE and not who:
        raise PermissionError("sign in first")
    path = os.path.join(config_dir(), "library.db")
    with _lock:
        fresh = path not in _ready or not os.path.exists(path)
        if fresh:
            os.makedirs(config_dir(), exist_ok=True)
            os.close(os.open(path, os.O_CREAT | os.O_RDWR, 0o600))
        db = sqlite3.connect(path, timeout=20)
        db.row_factory = sqlite3.Row
        try:
            if fresh:
                if db.execute("pragma user_version").fetchone()[0] > VERSION:
                    raise ValueError("the library was made by a newer version of this app. Update the app to open it")
                db.executescript(SCHEMA + f"pragma user_version = {VERSION};")
                _ready.add(path)
            if who is not EVERYONE:
                db.create_function("me", 0, lambda: who, deterministic=True)
                db.executescript(GUARD)
            with db:
                yield db
        finally:
            db.close()


def _tidy(k: str, v) -> str:
    return re.sub(r"\s+", " ", str(v or "")).strip()[:WORDS[k]]


def _item(row, who: str) -> dict:
    d = dict(row)
    return {**d, "about": json.loads(d["about"]), "mine": d["owner"] == who, "star": bool(d.get("star")), "hide": bool(d.get("hide"))}


_SELECT = "select i.*, m.star, m.hide from items i left join marks m on m.item = i.id and m.person = :who "


@both
def listing(who: str) -> list[dict]:
    """Everything this person may see, newest first."""
    with _db(who) as db:
        return [_item(r, who) for r in db.execute(_SELECT + "where not i.gone and (i.owner = :who or i.visibility = 'shared') order by i.made desc, i.id", {"who": who})]


@both
def get(who: str, iid: str, change: bool = False) -> dict:
    """One item. Somebody else's private one doesn't exist, as far as anyone can tell."""
    r = None
    if is_id(iid):
        with _db(who) as db:
            r = db.execute(_SELECT + "where i.id = :id and not i.gone and (i.owner = :who or i.visibility = 'shared')", {"who": who, "id": iid}).fetchone()
    if not r:
        raise FileNotFoundError("that isn't in the library any more")
    if change and r["owner"] != who:
        raise PermissionError("only the person who made this can change it. Save a copy to make it your own")
    return _item(r, who)


@both
def folder(who: str, iid: str, version: int | None = None) -> str | None:
    """Where an item's files are. A shared template that was deleted still answers, for the prints made with it."""
    if not is_id(iid):
        return None
    with _db(EVERYONE) as db:
        r = db.execute("select owner, visibility, version, was_shared from items where id = ?", (iid,)).fetchone()
    if not r or not (r["owner"] == who or r["visibility"] == "shared" or r["was_shared"] and version):
        return None
    d = os.path.join(root(), iid, f"v{version or r['version']}")
    return d if os.path.isdir(d) else None


@both
def path(who: str, iid: str) -> str:
    d, at = get(who, iid), folder(who, iid)
    p = os.path.join(at or "", d["file"])
    if not at or not d["file"] or not os.path.isfile(p):
        raise FileNotFoundError("the file of that model is missing")
    return p


@both
def same(who: str, sha: str) -> str | None:
    """The id of an item of theirs with exactly this file."""
    with _db(who) as db:
        r = db.execute("select id from items where owner = ? and sha = ? and sha != '' and not gone order by made, id", (who, sha)).fetchone()
    return r["id"] if r else None


def is_id(iid) -> bool:
    return isinstance(iid, str) and bool(_ID.fullmatch(iid))


@both
def versions(iid: str) -> list[int]:
    """The versions whose files are here, newest first."""
    d = os.path.join(root(), iid) if is_id(iid) else ""
    return sorted((int(n[1:]) for n in (os.listdir(d) if os.path.isdir(d) else ()) if n[1:].isdigit() and n[0] == "v"), reverse=True)


def new_id(kind: str) -> str:
    return kind[0] + "".join(secrets.choice(_LETTERS) for _ in range(11))


def _place(draft: str, iid: str, version: int) -> None:
    """Copy next to the final place first, so a full disk or a power cut never leaves half an item there."""
    home = os.path.join(root(), iid)
    os.makedirs(home, exist_ok=True)
    part = os.path.join(home, f".part-{secrets.token_hex(4)}")
    try:
        shutil.copytree(draft, part)
        os.rename(part, os.path.join(home, f"v{version}"))
    finally:
        shutil.rmtree(part, ignore_errors=True)


@both
def add(who: str, kind: str, name: str, draft: str, *, iid: str | None = None, creator: str = "", note: str = "", collection: str = "", file: str = "",
        sha: str = "", about: dict | None = None, shared: bool = False, copy_of: str | None = None, was: str | None = None, made: float | None = None) -> str:
    """Take a folder of finished files in as a new item. Returns its id."""
    if not who:
        raise PermissionError("sign in first")
    if kind not in KINDS:
        raise ValueError("a library item is a model or a template")
    iid, now = iid or new_id(kind), time.time()
    size = sum(os.path.getsize(os.path.join(b, n)) for b, _, names in os.walk(draft) for n in names)
    _place(draft, iid, 1)
    try:
        with _db(who) as db:
            db.execute("insert into main.items (id, kind, owner, maker, creator, visibility, name, note, collection, file, sha, size, about, copy_of, was, was_shared, made, changed) "
                       "values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                       (iid, kind, who, who, creator[:80], SEEN[shared], _tidy("name", name) or "Untitled", _tidy("note", note), _tidy("collection", collection), file, sha, size,
                        json.dumps(about or {}), copy_of, was, int(shared), made or now, now))
    except BaseException:
        shutil.rmtree(os.path.join(root(), iid), ignore_errors=True)
        raise
    return iid


@both
def renew(who: str, iid: str, draft: str, name: str | None = None, **about) -> int:
    """A new version of an item of theirs. The older ones stay for what was made with them."""
    with _lock:
        d = get(who, iid, change=True)
        n = d["version"] + 1
        shutil.rmtree(os.path.join(root(), iid, f"v{n}"), ignore_errors=True)       # left by a save that never finished
        _place(draft, iid, n)
        with _db(who) as db:
            db.execute("update main.items set version = ?, name = ?, about = ?, changed = ? where id = ?", (n, _tidy("name", name or d["name"]), json.dumps({**d["about"], **about}), time.time(), iid))
    return n


@both
def edit(who: str, iid: str, **new) -> dict:
    with _lock:
        d = get(who, iid, change=True)
        w = {k: _tidy(k, new.get(k)) if new.get(k) is not None else d[k] for k in WORDS}
        if not w["name"]:
            raise ValueError("give it a name")
        about = {**d["about"], **(new.get("about") or {})}
        with _db(who) as db:
            db.execute("update main.items set name = ?, note = ?, collection = ?, about = ?, changed = ? where id = ?", (*w.values(), json.dumps(about), time.time(), iid))
    return get(who, iid)


@both
def share(who: str, iid: str, on: bool, admin: bool = False) -> dict:
    """Let everyone here use it, or stop. An admin can stop anyone's sharing, and share only what is theirs."""
    d = get(who, iid)
    if not d["mine"] and not (admin and not on):
        raise PermissionError("only the person who made this can share it")
    if on and (d["about"].get("licence") or {}).get("share") is False:
        raise ValueError("its license doesn't allow sharing the file")
    if on and d["about"].get("script"):
        raise ValueError("this was made from a chat script, which can't be shared")
    with _db(who if d["mine"] else EVERYONE) as db:
        db.execute("update main.items set visibility = ?, was_shared = max(was_shared, ?), changed = ? where id = ?", (SEEN[on], int(on), time.time(), iid))
    return {**d, "visibility": SEEN[on]}


@both
def delete(who: str, iid: str, admin: bool = False) -> None:
    d = get(who, iid)
    if not d["mine"] and not admin:
        raise PermissionError("only the person who made this can delete it; hide it instead")
    _remove([d])


def _remove(items: list) -> None:
    """A template that others could use keeps its small files, so that what they made with it still opens. Everyone's stars on it go too."""
    with _db(EVERYONE) as db:
        for d in items:
            db.execute("delete from main.marks where item = ?", (d["id"],))
            if d["kind"] == "template" and d["was_shared"]:
                db.execute("update main.items set gone = 1, visibility = 'private' where id = ?", (d["id"],))
            else:
                db.execute("delete from main.items where id = ?", (d["id"],))
    for d in items:
        if not (d["kind"] == "template" and d["was_shared"]):
            shutil.rmtree(os.path.join(root(), d["id"]), ignore_errors=True)


@both
def mark(who: str, iid: str, star: bool | None = None, hide: bool | None = None) -> None:
    """A person's own star or hidden mark, also on Bambuly's templates, whose ids are not in the store."""
    with _db(who) as db:
        db.execute("insert or ignore into main.marks (person, item) values (?, ?)", (who, iid))
        for k, on in (("star", star), ("hide", hide)):
            if on is not None:
                db.execute(f"update main.marks set {k} = ? where person = ? and item = ?", (int(on), who, iid))
        db.execute("delete from main.marks where person = ? and not star and not hide", (who,))


@both
def marks(who: str) -> dict[str, list[str]]:
    with _db(who) as db:
        rows = db.execute("select item, star, hide from marks where person = ? order by item", (who,)).fetchall()
    return {k: [r["item"] for r in rows if r[k]] for k in ("star", "hide")}


@both
def was(who: str, old: str) -> str | None:
    """The id now of a template that was saved under a name, before there were ids."""
    with _db(EVERYONE) as db:
        r = db.execute("select id from items where was = ? and (owner = ? or was_shared) order by owner = ? desc, made, id limit 1", (old, who, who)).fetchone()
    return r["id"] if r else None


@both
def leave(who: str, heir: str) -> None:
    """Someone's account is removed: what they shared passes to the heir under the maker's name, the rest goes."""
    if not who or not heir or who == heir:
        raise ValueError("say who takes over")
    with _db(EVERYONE) as db:
        mine = [dict(r) for r in db.execute("select id, kind, visibility, was_shared from items where owner = ? and visibility != 'shared' order by id", (who,))]
        db.execute("update main.items set owner = ? where owner = ? and visibility = 'shared'", (heir, who))
        db.execute("delete from main.marks where person = ?", (who,))
    _remove(mine)
    with _db(EVERYONE) as db:
        db.execute("update main.items set owner = ? where owner = ?", (heir, who))         # the remains of deleted shared templates


@both
def fact(what: str, value: str | None = None) -> str | None:
    """A small thing the library must remember about itself. With a value, it is set."""
    with _db(EVERYONE) as db:
        if value is not None:
            db.execute("insert into facts (what, value) values (?, ?) on conflict (what) do update set value = excluded.value", (what, value))
        r = db.execute("select value from facts where what = ?", (what,)).fetchone()
    return r["value"] if r else None


@both
def rename(old: str, new: str) -> None:
    """The same person under a new account."""
    with _db(EVERYONE) as db:
        db.execute("update main.items set owner = ? where owner = ?", (new, old))
        db.execute("update main.items set maker = ? where maker = ?", (new, old))
        db.execute("insert or replace into main.marks (person, item, star, hide) select ?, item, star, hide from marks where person = ?", (new, old))
        db.execute("delete from main.marks where person = ?", (old,))

