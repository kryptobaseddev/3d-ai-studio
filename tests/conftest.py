"""No test may touch the real saved printers, keys or profiles, on any system."""
import os
import sys

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))

if os.environ.get("TEST_APP") == "rust":                 # the same tests of the app's addresses, asked of its Rust server
    import rust_app
    from studio3d.app import server
    server.App = rust_app.App
    if os.environ.get("TEST_ASK"):
        rust_app.answer_for_python()


@pytest.fixture(autouse=True)
def private_config(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "cfg"))
    monkeypatch.setenv("STUDIO3D_MESHY_URL", "http://127.0.0.1:9")          # nobody there: no test may ever reach the real one


HOME = {"X-Home": "main", "X-May": "admin,prints,filament,settings,share,agents,chat,credits"}     # what the web server says about the first account
