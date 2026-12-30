"""The updater, with real containers: a small stand-in for the app, a registry of its own, and Docker on this machine."""
import json
import os
import shutil
import socket
import subprocess
import time
import uuid

import pytest

ROOT = os.path.join(os.path.dirname(__file__), "..")
EXE = os.path.join(ROOT, "rust", "target", "release", "studio3d-updater")


def docker(*a, ok=True, stdin=None):
    r = subprocess.run(["docker", *a], capture_output=True, text=True, input=stdin)
    assert not ok or r.returncode == 0, r.stderr
    return r.stdout.strip()


pytestmark = pytest.mark.skipif(not os.access(EXE, os.X_OK) or not shutil.which("docker") or subprocess.run(["docker", "info"], capture_output=True).returncode != 0,
                                reason="needs Docker and the built updater")

# Each version notes in the data that it ran, as a new version that changes the data would.
APP = """FROM alpine:3
ENV WHO={v}
LABEL org.opencontainers.image.revision={v}
RUN adduser -D -u 1000 app && mkdir /data && chown 1000:1000 /data
USER app
VOLUME /data
HEALTHCHECK --interval=1s --retries=1 CMD test -e /tmp/well
CMD ["sh", "-c", "echo $WHO >> /data/ran; rm -f /data/only-{v}; touch /data/new-{v}; {then}"]
"""
WELL = "touch /tmp/well; exec sleep 1000"


class Site:
    def __init__(self, tmp):
        self.id = "upd" + uuid.uuid4().hex[:8]
        self.tmp, self.made = tmp, []
        docker("run", "-d", "--name", f"{self.id}-reg", "-p", "127.0.0.1::5000", "registry:2")
        self.repo = "localhost:" + docker("port", f"{self.id}-reg", "5000").rsplit(":", 1)[1] + "/me/app"
        docker("network", "create", self.id), docker("network", "create", self.id + "2")
        for v in ("data", "backups", "door"):
            docker("volume", "create", f"{self.id}-{v}")

    def publish(self, v, then=WELL):
        """Someone else puts it on the registry. What this machine calls `edge` stays what it was."""
        image, had = f"{self.repo}:edge", bool(self.made)
        if had:
            docker("tag", image, f"{self.repo}:mine")
        docker("build", "-q", "-t", image, "-", stdin=APP.format(v=v, then=then))
        docker("push", "-q", image)
        self.made.append(docker("image", "inspect", "-f", "{{.Id}}", image))
        if had:
            docker("tag", f"{self.repo}:mine", image), docker("rmi", f"{self.repo}:mine")

    def start(self, wait=20):
        docker("run", "-d", "--name", self.id, "--network", self.id, "--network-alias", "the-app", "--restart", "unless-stopped", "--memory", "64m",
               "--cap-drop", "ALL", "-e", "MINE=yes", "-l", "com.docker.compose.image=old", "-v", f"{self.id}-data:/data", f"{self.repo}:edge")
        docker("network", "connect", "--alias", "second", self.id + "2", self.id)
        docker("exec", self.id, "sh", "-c", "mkdir /data/keys; echo secret > /data/keys/a; chmod 600 /data/keys/a; ln -s keys/a /data/link; touch /data/only-two /data/only-bad")
        self.helper(wait)

    def helper(self, wait=20, data=None):
        docker("rm", "-f", f"{self.id}-helper", ok=False)
        docker("run", "-d", "--name", f"{self.id}-helper", "--network", "none", "--read-only", "--cap-drop", "ALL", "--cap-add", "DAC_OVERRIDE", "--cap-add", "CHOWN",
               "--cap-add", "FOWNER", "--security-opt", "no-new-privileges:true", "-e", f"UPDATE_IMAGE={self.repo}:edge", "-e", f"UPDATE_CONTAINER={self.id}",
               "-e", f"UPDATE_WAIT={wait}", "-v", f"{data or self.id + '-data'}:/data", "-v", f"{self.id}-backups:/backups", "-v", f"{self.id}-door:/run/updates",
               "-v", "/var/run/docker.sock:/var/run/docker.sock", "-v", f"{EXE}:/updater:ro", "debian:stable-slim", "/updater")

    def say(self, word):
        """As the app does it: user 1000, the door mounted read-only, one word."""
        for _ in range(50):
            r = subprocess.run(["docker", "run", "--rm", "-i", "--user", "1000", "--cap-drop", "ALL", "--network", "none", "-v", f"{self.id}-door:/run/updates:ro", "alpine:3",
                                "nc", "local:/run/updates/updates.sock"], input=word + "\n", capture_output=True, text=True)
            if r.stdout:
                return json.loads(r.stdout)
            time.sleep(0.2)
        raise AssertionError(docker("logs", f"{self.id}-helper") + r.stderr)

    def until(self, *states):
        for _ in range(200):
            s = self.say("status")
            if s["state"] in states:
                return s
            time.sleep(0.2)
        raise AssertionError(s)

    def update(self):
        self.say("fetch")
        s = self.until("ready", "idle")
        if s["state"] == "ready":
            self.say("install")
            s = self.until("idle")
        return s

    def look(self):
        c, = json.loads(docker("inspect", self.id))
        return c

    def data(self, what="cat /data/ran"):
        return docker("run", "--rm", "-v", f"{self.id}-data:/data", "alpine:3", "sh", "-c", what).split()

    def close(self):
        docker("rm", "-f", "-v", *(self.id + x for x in ("", "-before", "-helper", "-reg")), ok=False)
        docker("volume", "rm", *(f"{self.id}-{v}" for v in ("data", "backups", "door")), ok=False)
        docker("network", "rm", self.id, self.id + "2", ok=False)
        docker("rmi", "-f", *set(self.made), f"{self.repo}:edge", f"{self.repo}:previous", ok=False)


@pytest.fixture
def site(tmp_path):
    s = Site(tmp_path)
    try:
        yield s
    finally:
        s.close()


def test_updates_and_keeps_everything(site):
    site.publish("one")
    site.start()
    was = site.look()
    assert "newest" in site.update()["why"]
    site.publish("two")
    r = site.update()
    assert r["last"]["ok"] and (r["last"]["from"], r["last"]["to"]) == ("one", "two"), r
    c = site.look()
    assert c["Id"] != was["Id"] and c["State"]["Health"]["Status"] == "healthy"
    assert "WHO=two" in c["Config"]["Env"] and "MINE=yes" in c["Config"]["Env"] and "WHO=one" not in c["Config"]["Env"]
    assert c["Config"]["Image"] == f"{site.repo}:edge" and c["Config"]["Labels"]["com.docker.compose.image"] == c["Image"]
    for k in ("Memory", "CapDrop", "RestartPolicy", "Binds", "NetworkMode"):
        assert c["HostConfig"][k] == was["HostConfig"][k]
    nets = c["NetworkSettings"]["Networks"]
    assert "the-app" in nets[site.id]["Aliases"] and "second" in nets[site.id + "2"]["Aliases"]
    assert site.data() == ["one", "two"] and not docker("ps", "-aq", "-f", f"name={site.id}-before")
    # the copy holds everything, as it was, for nobody else to read
    kept = docker("run", "--rm", "-v", f"{site.id}-backups:/b", "alpine:3", "sh", "-c", "stat -c %a /b/before-*; mkdir /x; tar xzf /b/before-* -C /x; stat -c '%u %a' /x/keys/a; cat /x/link /x/ran")
    assert kept.split("\n") == ["600", "1000 600", "secret", "one"]


@pytest.mark.parametrize("then", ["exit 1", "exec sleep 1000"], ids=["stops", "never well"])
def test_goes_back_when_the_new_one_fails(site, then):
    site.publish("one")
    site.start(wait=8)
    was = site.look()["Id"]
    before = docker("image", "inspect", "-f", "{{.Id}}", f"{site.repo}:edge")
    site.publish("bad", then)
    r = site.update()
    assert not r["last"]["ok"] and r["last"]["to"] == "bad" and r["last"]["why"], r
    c = site.look()
    assert c["Id"] == was and c["State"]["Running"]
    assert "bad" not in site.data()                                               # what the new one did to the data is undone
    assert site.data("ls -A /data") == sorted(["keys", "link", "new-one", "only-bad", "only-two", "ran"])
    assert site.data("stat -c '%u %a' /data/keys/a") == ["1000", "600"]
    assert docker("image", "inspect", "-f", "{{.Id}}", f"{site.repo}:edge") == before      # `compose up` starts the one that works
    site.publish("two")
    assert site.update()["last"]["ok"]


def test_a_power_cut_in_the_middle(site):
    site.publish("one")
    site.start(wait=8)
    was = site.look()["Id"]
    site.publish("bad", "exec sleep 1000")
    site.say("fetch"), site.until("ready"), site.say("install")
    for _ in range(100):
        if "bad" in site.data():
            break
        time.sleep(0.1)
    docker("kill", f"{site.id}-helper")
    assert site.look()["Id"] != was
    site.helper(wait=3)
    r = site.until("idle")
    assert not r["last"]["ok"] and site.look()["Id"] == was and site.look()["State"]["Running"] and "bad" not in site.data()


def test_refuses_what_it_was_not_made_for(site):
    site.publish("one")
    site.start()
    was = site.look()["Id"]
    site.publish("two")
    assert site.say("install")["state"] == "idle" and site.say("rm -rf /")["state"] == "idle"
    docker("volume", "create", f"{site.id}-door")
    site.helper(data=f"{site.id}-other")
    try:
        assert "same data folder" in site.update()["why"]
    finally:
        docker("rm", "-f", f"{site.id}-helper"), docker("volume", "rm", f"{site.id}-other")
    assert site.look()["Id"] == was
    # the door opens to the app's user only
    r = subprocess.run(["docker", "run", "--rm", "-i", "--user", "1001", "-v", f"{site.id}-door:/run/updates:ro", "alpine:3", "nc", "local:/run/updates/updates.sock"],
                       input="status\n", capture_output=True, text=True)
    assert not r.stdout
