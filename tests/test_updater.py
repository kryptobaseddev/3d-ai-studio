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

# Each version brings the updater along, as the real image does, and notes in the data that it ran, as a new version that changes the data would.
APP = """FROM debian:stable-slim
ENV WHO={v}
LABEL org.opencontainers.image.revision={v}
RUN useradd -u 1000 app && ln -s {updater} /run-updater && mkdir /data && chown 1000:1000 /data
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

    def publish(self, v, then=WELL, updater="/updater"):
        """Someone else puts it on the registry. What this machine calls `edge` stays what it was."""
        image, had = f"{self.repo}:edge", bool(self.made)
        if had:
            docker("tag", image, f"{self.repo}:mine")
        docker("build", "-q", "-t", image, "-", stdin=APP.format(v=v, then=then, updater=updater))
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
               "-v", "/var/run/docker.sock:/var/run/docker.sock", "-v", f"{EXE}:/updater:ro", "--user", "0", "--no-healthcheck",
               "--entrypoint", "/run-updater", f"{self.repo}:edge")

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
        docker("rm", "-f", "-v", *(self.id + x for x in ("", "-before", "-helper", "-helper-next", "-reg")), ok=False)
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


def helper_now(site):
    c, = json.loads(docker("inspect", f"{site.id}-helper"))
    return c


def test_renews_itself_too(site):
    site.publish("one")
    site.start()
    for v in ("two", "three"):                                        # the one that was put there by the last must do it again
        was, before = helper_now(site), site.look()["Image"]
        site.publish(v)
        assert site.update()["last"]["to"] == v
        now = helper_now(site)
        assert now["Id"] != was["Id"] and now["State"]["Running"] and now["Image"] == site.look()["Image"] != before
        for k in ("CapAdd", "CapDrop", "ReadonlyRootfs", "NetworkMode", "Binds", "SecurityOpt"):
            assert now["HostConfig"][k] == was["HostConfig"][k]
        assert now["Config"]["User"] == "0" and sum(e.startswith("UPDATE_REPLACES=") for e in now["Config"]["Env"]) == 1
        assert not docker("ps", "-aq", "-f", f"name={site.id}-helper-next")


def test_a_broken_new_updater_changes_nothing(site):
    site.publish("one")
    site.start()
    was = helper_now(site)["Id"]
    site.publish("two", updater="/bin/false")
    site.say("fetch"), site.until("ready"), site.say("install")
    for _ in range(300):
        if docker("ps", "-aq", "-f", f"name={site.id}-helper-next"):
            break
        time.sleep(0.1)
    docker("kill", f"{site.id}-helper"), docker("start", f"{site.id}-helper")            # and the power goes off just then
    s = None
    for _ in range(90):
        s = site.say("status")
        if not docker("ps", "-aq", "-f", f"name={site.id}-helper-next"):
            break
        time.sleep(1)
    assert s["state"] == "idle" and s["last"]["ok"] and site.look()["State"]["Running"] and "WHO=two" in site.look()["Config"]["Env"]
    assert helper_now(site)["Id"] == was and not docker("ps", "-aq", "-f", f"name={site.id}-helper-next")


def test_a_power_cut_while_it_renews_itself(site):
    site.publish("one")
    site.start()
    was = helper_now(site)["Id"]
    site.publish("two")
    site.say("fetch"), site.until("ready"), site.say("install")
    both = [f"{site.id}-helper", f"{site.id}-helper-next"]
    for _ in range(2000):
        if docker("ps", "-aq", "-f", f"name={both[1]}"):
            break
        time.sleep(0.02)
    docker("kill", *both, ok=False)
    for x in both:
        docker("start", x, ok=False)                                              # as Docker does when the machine is back
    for _ in range(75):
        if not docker("ps", "-aq", "-f", f"name={both[1]}"):
            break
        time.sleep(1)
    assert not docker("ps", "-aq", "-f", f"name={both[1]}") and helper_now(site)["State"]["Running"]
    assert site.say("status")["last"]["ok"] and site.look()["State"]["Running"]
    print("replaced" if helper_now(site)["Id"] != was else "stayed")
    site.publish("three")
    assert site.update()["last"]["to"] == "three"


def test_without_docker_there_is_no_button(site):
    """Podman, or a socket somewhere else: it waits quietly instead of starting over and over."""
    site.publish("one")
    docker("run", "-d", "--name", f"{site.id}-helper", "--network", "none", "-e", f"UPDATE_IMAGE={site.repo}:edge", "-v", f"{site.id}-door:/run/updates",
           "-v", f"{EXE}:/updater:ro", "--user", "0", "--no-healthcheck", "--entrypoint", "/run-updater", f"{site.repo}:edge")
    time.sleep(2)
    assert helper_now(site)["State"]["Running"] and "no Update button" in subprocess.run(["docker", "logs", f"{site.id}-helper"], capture_output=True, text=True).stderr
    assert not docker("run", "--rm", "-v", f"{site.id}-door:/d", "alpine:3", "ls", "/d")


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


def kept(site):
    return [c["name"].split("-")[0] for c in site.say("status")["copies"]]


def test_a_copy_while_it_runs_and_going_back_to_it(site):
    site.publish("one")
    site.start()
    was = site.look()
    docker("exec", site.id, "sh", "-c", "mkdir -p /data/.copy/keys /data/w; echo half > /data/keys/a.db; echo x > /data/keys/a.db-wal; echo whole > /data/.copy/keys/a.db; "
           "touch /data/log; (while :; do head -c 100000 /dev/zero >> /data/log; done) & echo $! > /tmp/busy")          # a file that never stops growing
    site.say("copy 2")
    s = site.until("idle")
    assert s["copied"]["ok"] and len(s["copies"]) == 1 and s["copies"][0]["size"] > 100, s
    assert site.look()["State"]["StartedAt"] == was["State"]["StartedAt"]                     # it went on all the while
    docker("exec", site.id, "sh", "-c", "kill $(cat /tmp/busy); rm /data/log; echo changed > /data/keys/a; touch /data/later")
    name = s["copies"][0]["name"]
    site.say("restore " + name)
    s = site.until("idle")
    assert s["restored"]["ok"] and s["restored"]["of"] == s["copies"][-1]["at"], s
    c = site.look()
    assert c["Id"] == was["Id"] and c["State"]["Health"]["Status"] == "healthy" and c["State"]["StartedAt"] != was["State"]["StartedAt"]
    assert site.data("cat /data/keys/a /data/keys/a.db; ls -A /data /data/keys; stat -c '%u %a' /data/keys/a") == [
        "secret", "whole", "/data:", "keys", "link", "log", "new-one", "only-bad", "only-two", "ran", "w", "/data/keys:", "a", "a.db", "1000", "600"]
    # and back again: what it had was kept
    assert kept(site) == ["undo", "copy"]
    site.say("restore " + s["copies"][0]["name"])
    assert site.until("idle")["restored"]["ok"]
    assert site.data("cat /data/keys/a; ls /data/later") == ["changed", "/data/later"]
    for _ in range(3):
        time.sleep(1.1)
        site.say("copy 2"), site.until("idle")
    assert sorted(kept(site)) == ["copy", "copy", "undo", "undo"]
    for bad in ("restore ../state.json", "restore /etc/passwd", "restore copy-1.tar.gz", "restore"):
        site.say(bad)
        assert "gone" in site.until("idle")["why"]


def test_a_copy_that_does_not_start_or_cannot_be_read_changes_nothing(site):
    site.publish("one", "test -e /data/broken && exit 1; " + WELL)
    site.start(wait=8)
    docker("exec", site.id, "touch", "/data/broken")
    site.say("copy 7")
    name = site.until("idle")["copies"][0]["name"]
    docker("exec", site.id, "sh", "-c", "rm /data/broken; touch /data/mine")
    site.say("restore " + name)
    s = site.until("idle")
    assert not s["restored"]["ok"] and s["restored"]["why"], s
    assert site.look()["State"]["Running"] and site.data("ls /data/mine /data/broken 2>/dev/null; ls -A /data | grep -c '^[.]' || true") == ["/data/mine", "0"]
    began = site.look()["State"]["StartedAt"]
    docker("run", "--rm", "-v", f"{site.id}-backups:/b", "alpine:3", "sh", "-c", f"head -c 200 /b/{name} > /b/x; cat /b/x > /b/{name}")
    site.say("restore " + name)
    assert "can't be read" in site.until("idle")["why"] and site.look()["State"]["StartedAt"] == began          # noticed before anything is stopped


@pytest.mark.parametrize("step", ["copy", "back", "start"])
def test_a_power_cut_while_it_restores(site, step):
    site.publish("one")
    site.start()
    docker("exec", site.id, "sh", "-c", "head -c 60000000 /dev/urandom > /data/big")               # so that each step takes a moment
    site.say("copy 7")
    name = site.until("idle")["copies"][0]["name"]
    docker("exec", site.id, "sh", "-c", "touch /data/later")
    site.say("restore " + name)
    helper = f"{site.id}-helper"
    for _ in range(600):
        now = json.loads(docker("exec", helper, "cat", "/backups/state.json"))
        if (now.get("restoring") or {}).get("step") == step:
            break
        time.sleep(0.02)
    docker("kill", helper), docker("start", helper)
    s = site.until("idle")
    assert s["restored"]["ok"] == (step != "copy"), s
    assert site.look()["State"]["Running"]
    assert site.data("ls -A /data") == sorted(["big", "keys", "link", "new-one", "only-bad", "only-two", "ran", *(["later"] if step == "copy" else [])])
