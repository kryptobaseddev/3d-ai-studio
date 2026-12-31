"""No test may touch the real saved printers, keys or profiles, on any system."""
import os
import sys

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "harness"))


@pytest.fixture(autouse=True)
def private_config(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "cfg"))


HOME = {"X-Home": "main", "X-May": "admin,prints,filament,settings,share,agents,chat,credits"}     # what the web server says about the first account
