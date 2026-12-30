"""The NAS folders: only models inside them are ever offered or read, and template files are taken in once."""
import os
import time

import pytest
import trimesh

from studio3d import templates
from studio3d.app.features import library
from studio3d.app.server import Workspace


@pytest.fixture
def shelf(tmp_path, monkeypatch):
    m, t = tmp_path / "models", tmp_path / "templates"
    (m / "Hooks").mkdir(parents=True), (m / "@eaDir").mkdir(), t.mkdir()
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "cfg"))
    monkeypatch.setenv("STUDIO3D_MODELS", str(m))
    monkeypatch.setenv("STUDIO3D_TEMPLATES", str(t))
    box = trimesh.creation.box((10, 10, 10))
    for p in ("Hooks/wall hook.stl", "cube.stl", "@eaDir/cube.stl", ".hidden.stl"):
        box.export(m / p)
    (m / "notes.txt").write_text("x")
    box.export(tmp_path / "secret.stl")
    os.symlink(tmp_path / "secret.stl", m / "link.stl")
    return m, t, Workspace(str(tmp_path / "out"))


def test_models_are_found_and_used(shelf):
    _, _, app = shelf
    assert {f["path"] for f in library.models()["files"]} == {"cube.stl", os.path.join("Hooks", "wall hook.stl")}
    hit, = library.models("hooks wall")["files"]
    assert os.path.isfile(app.upload_path(library.use(app, hit["path"])["upload"]))


@pytest.mark.parametrize("path", ["../secret.stl", "link.stl", "/etc/passwd", "notes.txt", "", None, "gone.stl"])
def test_nothing_outside_the_folder_can_be_reached(shelf, path):
    with pytest.raises(FileNotFoundError):
        library.use(shelf[2], path)


def test_without_folders_nothing_is_offered(shelf, monkeypatch):
    monkeypatch.delenv("STUDIO3D_MODELS"), monkeypatch.delenv("STUDIO3D_TEMPLATES")
    assert library.models() == {"connected": False, "files": [], "more": 0} and library.take_templates() == {}
    with pytest.raises(FileNotFoundError):
        library.use(shelf[2], "cube.stl")
    assert [p["set"] for p in library.storage(shelf[2])["places"]] == [True, False, False]


def test_template_files_are_taken_in_once(shelf):
    _, t, app = shelf
    d = templates.save("Door sign", base="name_sign", values={"text": "Attic"})
    name, body = templates.share([d["id"]])
    templates.delete(d["id"])
    (t / name).write_bytes(body), (t / "bad.template").write_bytes(b"nope")
    before = set(templates.tools())
    library.take_templates()
    assert set(templates.tools()) == before                       # may still be being copied in
    old = time.time() - 60
    for n in (name, "bad.template"):
        os.utime(t / n, (old, old))
    assert library.take_templates() == {"bad.template": "that isn't a template file"}
    new = set(templates.tools()) - before
    assert len(new) == 1
    templates.delete(new.pop())                                   # deleting it in the app is not undone by the file
    library.take_templates()
    assert set(templates.tools()) == before
    assert {p["id"]: p["ready"] for p in library.storage(app)["places"]} == {"data": True, "models": True, "templates": True}


def test_docker_without_a_chosen_folder_counts_as_not_set_up(shelf, monkeypatch):
    monkeypatch.setenv("STUDIO3D_MODELS_NAME", "")
    assert not library.models()["connected"]
    monkeypatch.setenv("STUDIO3D_MODELS_NAME", "/volume1/3d/models")
    assert library.storage(shelf[2])["places"][1]["name"] == "/volume1/3d/models"
