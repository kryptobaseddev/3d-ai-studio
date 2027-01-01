"""What only the Rust printers do: leaving one model out of a print, and the files on a printer."""
import json
import os
import time

import pytest

from studio3d import rust
from studio3d.bambu.link import PrinterError
from test_bambu import fake  # noqa: F401

pytestmark = pytest.mark.skipif(not rust.on(), reason="the Rust part is not built")


def ask(what, **more):
    return rust.ask(f"printer.{what}", {"name": "Small", **more})


def test_one_model_is_left_out(fake):  # noqa: F811
    assert ask("models")["can"] is False
    with open(os.path.join(rust.places()["config"], "models.json"), "w") as f:
        json.dump({"Small": {"title": "three", "task": "1", "objects": [{"id": i, "name": str(i), "box": None} for i in (8, 12, 16)]}}, f)

    def now(**said):
        fake.report.update(said)
        fake.push({"command": "push_status", **said})
        time.sleep(.3)
        return ask("models")
    first = now(gcode_state="RUNNING", subtask_name="three", layer_num=1, total_layer_num=50)
    assert not first["can"] and "first layer" in first["why"]
    assert now(layer_num=4)["can"]
    for wrong in ("99", "", "8,12,16", [8, 8, 12, 16]):
        with pytest.raises((ValueError, PrinterError)):
            ask("control", action="skip", value=wrong)
    ask("control", action="skip", value="12")
    assert [g["obj_list"] for g in fake.got if g["command"] == "skip_objects"] == [[12]]
    assert [o["skipped"] for o in now(s_obj=[12])["objects"]] == [False, True, False]
    with pytest.raises(ValueError):
        ask("control", action="skip", value="12")
    assert now(subtask_name="another")["objects"] == []


def test_the_files_on_a_printer(fake):  # noqa: F811
    fake.files = {"/tag (2).gcode.3mf": b"x" * 70_000, "/notes.txt": b"n", "/timelapse/video_1.mp4": b"v" * 10, "/timelapse/a.jpg": b"j"}
    got = ask("files")["files"]
    assert [(f["path"], f["kind"], f["size"]) for f in got] == [("/tag (2).gcode.3mf", "print", 70_000), ("/timelapse/video_1.mp4", "timelapse", 10)]
    assert got[0]["time"] == "Dec 30 12:00"
    for wrong in ("/notes.txt", "/../x.3mf", "/timelapse/../tag (2).gcode.3mf", "/etc/a.3mf", "/a.3mf\r\nDELE /b", ""):
        with pytest.raises(ValueError):
            ask("delete_files", paths=[wrong])
    with pytest.raises(ValueError):
        ask("delete_files", paths=[])
    fake.report.update(gcode_state="RUNNING")
    fake.push({"command": "push_status", "gcode_state": "RUNNING"})
    time.sleep(.3)
    with pytest.raises(PrinterError):
        ask("delete_files", paths=[got[0]["path"]])
    assert ask("delete_files", paths=[got[1]["path"]]) == {"deleted": 1}
    assert "/timelapse/video_1.mp4" not in fake.files and got[0]["path"] in fake.files
