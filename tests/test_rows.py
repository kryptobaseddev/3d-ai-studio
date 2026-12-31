"""Each database keeps one person's rows from another by itself, also when a query forgets to ask whose they are."""
import json
import re
import sqlite3
import subprocess
from pathlib import Path

import pytest

from studio3d.shelf import store

ROOT = Path(__file__).resolve().parent.parent
SERVER = ROOT / "web" / "src" / "server"


def test_the_web_servers_databases_keep_people_apart(tmp_path):
    f = tmp_path / "notes.db"
    r = subprocess.run(["node", "--no-warnings", str(ROOT / "tests" / "fakes" / "rows.mjs"), str(f)], capture_output=True, text=True, timeout=60)
    assert r.returncode == 0, r.stderr
    got = json.loads(r.stdout)
    assert got["ann"] == ["a1"] and got["ben"] == ["b1"] and got["asked_for_all"] == ["a1"] and got["everyone"] == ["a1", "b1"]
    assert "say whose rows" in got["nobody"] and "say whose rows" in got["empty"] and "say whose rows" in got["after"]
    for k in ("add_for_ben", "over_bens", "change", "give", "drop"):
        assert "someone else" in got[k], k
    assert "wait" in got["waits"] and got["inside"] == [["a1"], ["a1", "b1"]]
    assert got["left"] == ["a1 ann x", "b1 ben x"] and got["own"] == 1
    # nothing of it is in the file: an older version opens it as before
    assert [r[0] for r in sqlite3.connect(f).execute("select type from sqlite_master where name not like 'sqlite_%'")] == ["table"]


def test_every_table_with_a_persons_things_is_guarded():
    code = {p: p.read_text() for p in SERVER.rglob("*.ts")}
    text = "\n".join(code.values())
    guarded = {}
    for block in re.findall(r"guard\(db, \{([^}]*)\}\)", text):
        guarded |= dict(re.findall(r'(\w+): "(\w+)"', block))
    owned = {t: m[1] for t, cols in re.findall(r"create table if not exists (\w+)\(([^;`\"]*)", text) if (m := re.search(r"\b(person|user|owner) text", cols))}
    assert owned and guarded == owned
    # reads go through the view, changes name the table
    names = "|".join(guarded)
    for p, s in code.items():
        assert not re.search(rf"\b(from|join) main\.({names})\b", s.replace("delete from main.", "")), f"{p.name} reads around the guard"


def test_the_library_keeps_people_apart(tmp_path):
    made = {}
    for who, shared in (("ann", False), ("ben", False), ("ben", True)):
        d = tmp_path / f"{who}{shared}"
        d.mkdir()
        (d / "model.stl").write_bytes(b"solid")
        made[who, shared] = store.add(who, "model", "Thing", str(d), file="model.stl", shared=shared)
    store.mark("ben", made["ben", True], star=True)
    with store._db("ann") as db:
        assert {r["id"] for r in db.execute("select id from items")} == {made["ann", False], made["ben", True]}
        assert not db.execute("select * from marks").fetchall()
    for sql in ("update main.items set name = 'x'", f"delete from main.items where id = '{made['ben', True]}'", f"update main.items set owner = 'ben' where id = '{made['ann', False]}'",
                "delete from main.marks", "insert into main.marks (person, item) values ('ben', 'x')"):
        with pytest.raises(sqlite3.IntegrityError, match="someone else"), store._db("ann") as db:
            db.execute(sql)
    with pytest.raises(PermissionError), store._db(""):
        pass
    assert [d["name"] for d in store.listing("ben")] == ["Thing", "Thing"]
    # an admin may still stop a sharing, and delete
    assert store.share("ann", made["ben", True], False, admin=True)["visibility"] == "private"
    store.share("ben", made["ben", True], True)
    store.delete("ann", made["ben", True], admin=True)
    assert len(store.listing("ben")) == 1
