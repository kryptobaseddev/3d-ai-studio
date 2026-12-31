"""bin/version.py: a number for every commit on main that nobody picks, and the version that brought each entry of the changelog."""
import json
import os
import re
import shutil
import subprocess
import sys

from studio3d.app.features import updates

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def test_counts_merges_and_finds_what_each_brought(tmp_path):
    repo = tmp_path / "r"
    (repo / "bin").mkdir(parents=True)
    shutil.copy(os.path.join(ROOT, "bin/version.py"), repo / "bin")

    def git(*a, at="2027-01-30T10:00:00Z"):
        subprocess.run(["git", "-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *a], cwd=repo, check=True,
                       capture_output=True, env={**os.environ, "GIT_COMMITTER_DATE": at, "GIT_AUTHOR_DATE": at})

    def note(entry):
        f = repo / "CHANGELOG.md"
        f.write_text(f"## {entry} Words\n- New: x\n" + (f.read_text() if f.exists() else ""))
        git("add", ".")

    def run(*a):
        return subprocess.run([sys.executable, "-I", "bin/version.py", *a], cwd=repo, capture_output=True, text=True)

    git("init", "-b", "main")
    note("2027-01-30 09:00")
    git("commit", "-m", "one")
    for name in ("a", "b"):                                    # two branches at once, several commits each
        git("checkout", "-b", name, "main")
        for n in range(3):
            git("commit", "--allow-empty", "-m", f"{name}{n}")
    note("2027-01-30 11:00")
    git("commit", "-m", "words")
    git("checkout", "main")
    git("merge", "--no-ff", "-m", "a", "a", at="2027-01-31T23:59:59Z")
    git("merge", "--no-ff", "-m", "b", "b", at="2027-01-31T20:00:00-05:00")            # February already, in UTC
    git("commit", "--allow-empty", "-m", "a slow clock", at="2027-01-31T23:00:00Z")
    r = json.loads(run().stdout)
    assert r["version"] == "2027.2.2"
    assert r["notes"] == {"2027-01-30T11:00:00Z": {"version": "2027.2.1", "at": "2027-02-01T01:00:00Z"}, "2027-01-30T09:00:00Z": {"version": "2027.1.1", "at": "2027-01-30T10:00:00Z"}}

    labels = dict(x.split("=", 1) for x in run("--labels").stdout.splitlines())
    assert labels["org.opencontainers.image.version"] == "2027.2.2" and not re.search(r"[\",]", labels[updates.NOTES])
    read = {m.group(1): m.group(2) for m in re.finditer(rf"(\S+?)=({updates.VERSION})/", labels[updates.NOTES])}
    assert read == {k: v["version"] for k, v in r["notes"].items()}

    subprocess.run(["git", "clone", "-q", "--depth", "1", f"file://{repo}", str(tmp_path / "s")], check=True)
    r = subprocess.run([sys.executable, "-I", "bin/version.py"], cwd=tmp_path / "s", capture_output=True, text=True)
    assert r.returncode and "whole history" in r.stderr                      # a wrong number is worse than none
