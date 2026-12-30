"""No test may touch the real saved printers, keys or profiles, on any system."""
import pytest


@pytest.fixture(autouse=True)
def private_config(tmp_path, monkeypatch):
    monkeypatch.setenv("STUDIO3D_CONFIG", str(tmp_path / "cfg"))
