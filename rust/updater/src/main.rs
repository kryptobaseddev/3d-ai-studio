//! Replaces the app's container with a newer one, and goes back when that doesn't work. docs/UPDATES.md has the whole picture.
//!
//! Whoever controls Docker controls the machine, so this is a program of its own that the app can't reach into. It has no
//! network. Over a socket file it understands three words: `status`, `fetch` and `install`. Which container, which image and
//! which folders are set where it is started, never by who asks.

mod copy;
mod docker;

use docker::{Docker, Res};
use serde_json::{Map, Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{PermissionsExt, chown},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const APP_USER: u32 = 1000;
/// The tag, on this machine only, that keeps the version before.
const PREVIOUS: &str = "previous";
/// How a new updater knows which one it replaces, and what it is called until it has.
const REPLACES: &str = "UPDATE_REPLACES";
const NEXT: &str = "-next";

struct Updater {
    docker: Docker,
    /// the container, its image without and with the tag
    app: String,
    repo: String,
    tag: String,
    data: PathBuf,
    backups: PathBuf,
    wait: Duration,
    keep: usize,
    now: Mutex<Now>,
}

/// What it is doing. `last` is how the last update went; it and `going` outlive a restart.
#[derive(Default)]
struct Now {
    state: &'static str,
    percent: u64,
    ready: Option<String>,
    why: Option<String>,
    kept: Value,
}

fn said(name: &str, usual: &str) -> String {
    env::var(name).ok().filter(|v| !v.is_empty()).unwrap_or(usual.into())
}

fn at() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn main() -> Result<(), String> {
    let image = env::var("UPDATE_IMAGE").map_err(|_| "UPDATE_IMAGE is not set, see docs/UPDATES.md")?;
    let (repo, tag) = image
        .rsplit_once(':')
        .filter(|(_, t)| !t.contains('/'))
        .ok_or("UPDATE_IMAGE needs a tag")?;
    if repo.contains('@') {
        return Err("UPDATE_IMAGE must not be fixed to a digest, or nothing newer can ever be found".into());
    }
    let door = PathBuf::from(said("UPDATE_SOCKET", "/run/updates/updates.sock"));
    let socket = PathBuf::from(said("DOCKER_SOCKET", "/var/run/docker.sock"));
    let docker = Docker::new(socket.clone()).or_else(|why| {
        if env::var(REPLACES).is_ok() {
            return Err(why); // then the one before stays
        }
        // Without a door the app shows no button, and works the same.
        let _ = fs::remove_file(&door);
        eprintln!("no Update button: {why}. Set UPDATER=0 to leave this container out, see docs/UPDATES.md");
        loop {
            thread::sleep(Duration::from_secs(60));
            if let Ok(d) = Docker::new(socket.clone()) {
                return Ok(d);
            }
        }
    })?;
    let u = Arc::new(Updater {
        docker,
        app: said("UPDATE_CONTAINER", "bambuly"),
        repo: repo.into(),
        tag: tag.into(),
        data: said("UPDATE_DATA", "/data").into(),
        backups: said("UPDATE_BACKUPS", "/backups").into(),
        wait: Duration::from_secs(
            said("UPDATE_WAIT", "180")
                .parse()
                .map_err(|_| "UPDATE_WAIT is not a number")?,
        ),
        keep: said("UPDATE_KEEP", "3")
            .parse()
            .map_err(|_| "UPDATE_KEEP is not a number")?,
        now: Mutex::default(),
    });
    u.take_over()?;
    u.clear_next();
    {
        let mut n = u.now.lock().unwrap();
        n.state = "idle";
        n.kept = fs::read(u.backups.join("state.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| json!({}));
    }
    u.pick_up();

    let _ = fs::remove_file(&door);
    let listener = UnixListener::bind(&door).map_err(|e| format!("{}: {e}", door.display()))?;
    // the app's user may knock, nobody else
    fs::set_permissions(&door, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    chown(&door, Some(APP_USER), Some(APP_USER)).map_err(|e| e.to_string())?;
    println!("ready to update {} from {}:{}", u.app, u.repo, u.tag);
    for c in listener.incoming().flatten() {
        let _ = u.hear(c);
    }
    Ok(())
}

impl Updater {
    fn hear(self: &Arc<Self>, c: UnixStream) -> std::io::Result<()> {
        c.set_read_timeout(Some(Duration::from_secs(5)))?;
        c.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut word = String::new();
        BufReader::new((&c).take(64)).read_line(&mut word)?;
        let mut n = self.now.lock().unwrap();
        match word.trim() {
            "fetch" if n.state != "fetching" && n.state != "installing" => {
                (n.state, n.percent, n.why, n.ready) = ("fetching", 0, None, None);
                self.work(Self::fetch);
            }
            "install" if n.state == "ready" => {
                n.state = "installing";
                self.work(Self::install);
            }
            _ => {}
        }
        writeln!(
            &c,
            "{}",
            json!({"state": n.state, "percent": n.percent, "why": n.why, "last": n.kept["last"], "image": format!("{}:{}", self.repo, self.tag)})
        )
    }

    fn work(self: &Arc<Self>, what: fn(&Self) -> Res<&'static str>) {
        let u = self.clone();
        thread::spawn(move || {
            let r = what(&u);
            let mut n = u.now.lock().unwrap();
            match r {
                Ok(state) => n.state = state,
                Err(why) => {
                    eprintln!("{why}");
                    (n.state, n.why) = ("idle", Some(why));
                }
            }
        });
    }

    fn keep(&self, change: impl FnOnce(&mut Value)) -> Res<()> {
        let mut n = self.now.lock().unwrap();
        change(&mut n.kept);
        let (to, new) = (self.backups.join("state.json"), self.backups.join("state.new"));
        fs::File::create(&new)
            .and_then(|mut f| f.write_all(n.kept.to_string().as_bytes()).and_then(|()| f.sync_all()))
            .and_then(|()| fs::rename(&new, &to))
            .map_err(|e| format!("the backup folder can't be written: {e}"))
    }

    fn container(&self, name: &str) -> Res<Value> {
        self.docker.get(&format!("/containers/{name}/json"))
    }

    fn before(&self) -> String {
        format!("{}-before", self.app)
    }

    // ---- first the download, while the app keeps running

    fn fetch(&self) -> Res<&'static str> {
        let now = self.container(&self.app)?;
        let from = now["Config"]["Image"].as_str().unwrap_or("");
        if from
            .split_once('@')
            .map_or(from, |x| x.0)
            .trim_end_matches(&format!(":{}", tag_of(from)))
            != self.repo
        {
            return Err(format!("the container {} runs {from}, not {}", self.app, self.repo));
        }
        self.same_data(&now)?;
        // The way back: without a name of its own the image could be cleaned up as soon as the tag moves on.
        let was = text(&now["Image"]);
        self.docker
            .post(&format!("/images/{was}/tag?repo={}&tag={PREVIOUS}", self.repo))
            .map_err(|e| format!("the running version's image is gone, so there would be no way back ({e}). Run `docker compose up -d` once"))?;
        // the registry says which exact image the tag means, and that one is fetched
        let found = self
            .docker
            .get(&format!("/distribution/{}:{}/json", self.repo, self.tag))?;
        let digest = found["Descriptor"]["digest"]
            .as_str()
            .ok_or("the registry gave no digest")?;
        self.docker.pull(&self.repo, digest, |p| {
            let mut n = self.now.lock().unwrap();
            n.percent = n.percent.max(p.min(99));
        })?;
        let new = self.docker.get(&format!("/images/{}@{digest}/json", self.repo))?;
        let id = new["Id"].as_str().ok_or("the new image is missing")?;
        if now["Image"] == id {
            return Err("this is the newest version already".into());
        }
        copy::room(&self.data, &self.backups)?;
        self.now.lock().unwrap().ready = Some(id.into());
        Ok("ready")
    }

    /// This program's own container.
    fn me(&self) -> Res<Value> {
        let host = fs::read_to_string("/etc/hostname").map_err(|e| e.to_string())?;
        self.container(host.trim())
    }

    /// The backup is worth nothing unless it is of the folder the app really uses.
    fn same_data(&self, app: &Value) -> Res<()> {
        let place = |c: &Value, to: &str| {
            let m = c["Mounts"].as_array()?.iter().find(|m| m["Destination"] == to)?;
            m["Source"].as_str().map(str::to_owned)
        };
        let mine = place(&self.me()?, &self.data.to_string_lossy());
        if mine.is_none() || mine != place(app, "/data") {
            return Err("the updater and the app don't have the same data folder, so no backup can be made".into());
        }
        Ok(())
    }

    // ---- then the swap, about a minute

    fn install(&self) -> Res<&'static str> {
        let id = self.now.lock().unwrap().ready.take().ok_or("nothing is ready")?;
        let (old, new) = (
            self.container(&self.app)?,
            self.docker.get(&format!("/images/{id}/json"))?,
        );
        let was = self.docker.get(&format!("/images/{}/json", text(&old["Image"])))?;
        let copy = self.backups.join(format!("before-{}.tar.gz", at()));
        let made = replacement(&old, &was, &new, &format!("{}:{}", self.repo, self.tag));

        self.keep(|k| {
            k["going"] = json!({"step": "copy", "old": old["Id"], "was": old["Image"], "new": id, "copy": copy,
                                "from": label(&was), "to": label(&new)});
        })?;
        let ready = self
            .docker
            .post(&format!("/containers/{}/stop?t=30", self.app))
            .and_then(|_| copy::save(&self.data, &copy));
        if let Err(why) = ready {
            let _ = fs::remove_file(copy.with_extension("part"));
            return self.undo(&why).map(|()| "idle");
        }
        self.keep(|k| k["going"]["step"] = json!("swap"))?;
        match self.swap(&id, &made).and_then(|()| self.healthy()) {
            Ok(()) => {
                self.done()?;
                if let Err(why) = self.renew(&id) {
                    eprintln!("the updater stays on its own old version: {why}");
                }
            }
            Err(why) => self.undo(&why)?,
        }
        Ok("idle")
    }

    fn swap(&self, id: &str, (body, networks): &(Value, Map<String, Value>)) -> Res<()> {
        let d = &self.docker;
        d.post(&format!("/containers/{}/rename?name={}", self.app, self.before()))?;
        d.post(&format!("/images/{id}/tag?repo={}&tag={}", self.repo, self.tag))?;
        let c = d.ask("POST", &format!("/containers/create?name={}", self.app), Some(body))?;
        for (net, how) in networks {
            let join = json!({"Container": c["Id"], "EndpointConfig": how});
            d.ask("POST", &format!("/networks/{net}/connect"), Some(&join))?;
        }
        self.keep(|k| k["going"]["step"] = json!("start"))?;
        d.post(&format!("/containers/{}/start", self.app)).map(|_| ())
    }

    /// Wait until the app says it is well. One without a health check only has to keep running.
    fn healthy(&self) -> Res<()> {
        let began = Instant::now();
        loop {
            let c = self.container(&self.app)?;
            let s = &c["State"];
            match s["Health"]["Status"].as_str() {
                Some("healthy") => return Ok(()),
                None | Some("none") if s["Running"] == true && began.elapsed() > Duration::from_secs(10) => {
                    return Ok(());
                }
                _ => {}
            }
            if c["RestartCount"].as_u64() > Some(2) || s["Status"] == "exited" {
                return Err("the new version stopped right after it started".into());
            }
            if began.elapsed() > self.wait {
                return Err("the new version did not start in time".into());
            }
            thread::sleep(Duration::from_secs(1));
        }
    }

    fn done(&self) -> Res<()> {
        let _ = self
            .docker
            .ask("DELETE", &format!("/containers/{}", self.before()), None);
        let mut older = None;
        self.keep(|k| {
            let g = k["going"].take();
            older = k["previous"]
                .as_str()
                .filter(|p| g["was"] != *p && g["new"] != *p)
                .map(str::to_owned);
            k["previous"] = g["was"].clone();
            k["last"] = json!({"ok": true, "at": at(), "from": g["from"], "to": g["to"]});
        })?;
        // the version before stays on disk, the one before that goes. Docker refuses while something still uses it
        if let Some(older) = older {
            let _ = self.docker.ask("DELETE", &format!("/images/{older}"), None);
        }
        copy::tidy(&self.backups, self.keep);
        println!("updated");
        Ok(())
    }

    // ---- then itself

    /// After the app, this program too: a second one from the new image starts, sees that it can do the work, and removes this one.
    fn renew(&self, id: &str) -> Res<()> {
        let (d, me) = (&self.docker, self.me()?);
        if me["Image"] == id {
            return Ok(());
        }
        let was = d.get(&format!("/images/{}/json", text(&me["Image"])))?;
        let new = d.get(&format!("/images/{id}/json"))?;
        let (mut body, _) = replacement(&me, &was, &new, &format!("{}:{}", self.repo, self.tag));
        let mut said: Vec<Value> = body["Env"].as_array().cloned().unwrap_or_default();
        said.retain(|e| !e.as_str().is_some_and(|e| e.starts_with(REPLACES)));
        said.push(json!(format!("{REPLACES}={}", text(&me["Id"]))));
        body["Env"] = said.into();
        let name = format!("{}{NEXT}", text(&me["Name"]).trim_start_matches('/'));
        let drop = format!("/containers/{name}?force=1");
        let _ = d.ask("DELETE", &drop, None);
        d.ask("POST", &format!("/containers/create?name={name}"), Some(&body))?;
        let r = d.post(&format!("/containers/{name}/start"));
        if r.is_ok() {
            thread::sleep(Duration::from_secs(60)); // it ends us long before
        }
        let _ = d.ask("DELETE", &drop, None);
        r.and(Err("the new one did not take over".into()))
    }

    /// The other side of `renew`. Nothing of the old one is touched until this one has shown that it can work.
    fn take_over(&self) -> Res<()> {
        let old = said(REPLACES, "");
        if old.is_empty() {
            return Ok(());
        }
        let me = self.me()?;
        if self.container(&old).is_ok() {
            self.same_data(&self.container(&self.app)?)?;
            self.docker.ask("DELETE", &format!("/containers/{old}?force=1"), None)?;
        }
        if let Some(name) = text(&me["Name"]).trim_start_matches('/').strip_suffix(NEXT) {
            self.docker
                .post(&format!("/containers/{}/rename?name={name}", text(&me["Id"])))?;
        }
        Ok(())
    }

    /// The machine went off while this one was being replaced. The new one gets its minute, and goes if it can't take over.
    fn clear_next(self: &Arc<Self>) {
        let Ok(me) = self.me() else { return };
        let name = format!("{}{NEXT}", text(&me["Name"]).trim_start_matches('/'));
        let Ok(next) = self.container(&name) else { return };
        let u = self.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(60));
            let _ = u
                .docker
                .ask("DELETE", &format!("/containers/{}?force=1", text(&next["Id"])), None);
        });
    }

    /// Back to how it was before, from wherever it stopped.
    fn undo(&self, why: &str) -> Res<()> {
        eprintln!("going back: {why}");
        let d = &self.docker;
        let g = self.now.lock().unwrap().kept["going"].clone();
        let (old, copy) = (text(&g["old"]), PathBuf::from(text(&g["copy"])));
        if let Ok(c) = self.container(&self.app)
            && c["Id"] != old
        {
            let _ = fs::write(self.backups.join("failed.log"), d.logs(&self.app));
            d.ask("DELETE", &format!("/containers/{}?force=1", self.app), None)?;
        }
        if g["step"] == "start" {
            copy::put_back(&copy, &self.data)?;
            // from here the data is the old version's again, and must not be put back a second time over newer work
            self.keep(|k| k["going"]["step"] = json!("swap"))?;
        }
        if self.container(&old)?["Name"] != format!("/{}", self.app) {
            d.post(&format!("/containers/{old}/rename?name={}", self.app))?;
        }
        d.post(&format!(
            "/images/{}/tag?repo={}&tag={}",
            text(&g["was"]),
            self.repo,
            self.tag
        ))?;
        d.post(&format!("/containers/{old}/start"))?;
        copy::tidy(&self.backups, self.keep);
        self.keep(|k| {
            k["going"] = Value::Null;
            k["last"] = json!({"ok": false, "at": at(), "from": g["from"], "to": g["to"], "why": why});
        })
    }

    /// The machine went off in the middle of an update: finish it, or go back.
    fn pick_up(&self) {
        let step = self.now.lock().unwrap().kept["going"]["step"]
            .as_str()
            .map(str::to_owned);
        let r = match step.as_deref() {
            None => return,
            Some("start") => match self
                .docker
                .post(&format!("/containers/{}/start", self.app))
                .and_then(|_| self.healthy())
            {
                Ok(()) => self.done(),
                Err(why) => self.undo(&why),
            },
            Some(_) => self.undo("the update was interrupted"),
        };
        if let Err(why) = r {
            eprintln!("{why}");
            self.now.lock().unwrap().why = Some(why);
        }
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").into()
}

fn tag_of(image: &str) -> &str {
    let image = image.split_once('@').map_or(image, |x| x.0);
    image
        .rsplit_once(':')
        .map(|x| x.1)
        .filter(|t| !t.contains('/'))
        .unwrap_or("")
}

/// The commit an image was made from.
fn label(image: &Value) -> Value {
    image["Config"]["Labels"]["org.opencontainers.image.revision"].clone()
}

/// The same container with another image: what the image itself said is left out, so the new image's own word counts.
/// Also the networks beyond the first, which are joined one by one.
fn replacement(old: &Value, was: &Value, new: &Value, image: &str) -> (Value, Map<String, Value>) {
    let mut c = old["Config"].clone();
    let usual = &was["Config"];
    if let Some(c) = c.as_object_mut() {
        for (k, v) in usual.as_object().into_iter().flatten() {
            match (c.get_mut(k), v) {
                (Some(Value::Array(mine)), Value::Array(theirs)) if k == "Env" => mine.retain(|x| !theirs.contains(x)),
                (Some(Value::Object(mine)), Value::Object(theirs)) if k != "Healthcheck" => {
                    mine.retain(|x, y| theirs.get(x) != Some(y));
                }
                (Some(mine), theirs) if mine == theirs => {
                    c.remove(k);
                }
                _ => {}
            }
        }
        let id = text(&old["Id"]);
        if c.get("Hostname")
            .and_then(Value::as_str)
            .is_some_and(|h| !h.is_empty() && id.starts_with(h))
        {
            c.remove("Hostname");
        }
        c.remove("MacAddress");
        c.insert("Image".into(), json!(image));
        // the label Docker Compose compares with the image the file names
        if let Some(l) = c.get_mut("Labels").and_then(Value::as_object_mut)
            && l.contains_key("com.docker.compose.image")
        {
            l.insert("com.docker.compose.image".into(), new["Id"].clone());
        }
    }
    let short: String = text(&old["Id"]).chars().take(12).collect();
    let mut nets: Map<String, Value> = Map::new();
    for (name, n) in old["NetworkSettings"]["Networks"].as_object().into_iter().flatten() {
        let names: Vec<_> = n["Aliases"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| **a != short)
            .collect();
        nets.insert(
            name.clone(),
            json!({"Aliases": names, "IPAMConfig": n["IPAMConfig"], "Links": n["Links"], "DriverOpts": n["DriverOpts"]}),
        );
    }
    let host = old["HostConfig"].clone();
    let main = text(&host["NetworkMode"]);
    let first = nets
        .remove(&main)
        .or_else(|| nets.remove("bridge").filter(|_| main == "default"));
    if let Some(n) = first
        && !["default", "bridge", "host", "none"].contains(&main.as_str())
    {
        c["NetworkingConfig"] = json!({"EndpointsConfig": {main: n}});
    }
    c["HostConfig"] = host;
    (c, nets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_image_keeps_its_own_word() {
        let was =
            json!({"Config": {"Env": ["PATH=/a", "V=1"], "Cmd": ["run"], "Labels": {"rev": "1"}, "User": "ubuntu"}});
        let old = json!({"Id": "abcdef0123456789", "Config": {"Image": "r:edge@sha256:1", "Hostname": "abcdef012345", "Env": ["PATH=/a", "V=1", "URL=x"],
            "Cmd": ["run"], "User": "7", "Labels": {"rev": "1", "com.docker.compose.image": "sha256:old", "mine": "y"}},
            "HostConfig": {"NetworkMode": "npm", "Memory": 5},
            "NetworkSettings": {"Networks": {"npm": {"Aliases": ["bambuly", "abcdef012345"], "IPAddress": "1.2.3.4"}, "two": {"Aliases": null}}}});
        let (c, more) = replacement(&old, &was, &json!({"Id": "sha256:new"}), "r:latest");
        assert_eq!(c["Env"], json!(["URL=x"]));
        assert_eq!(c["User"], "7");
        assert_eq!(
            c["Labels"],
            json!({"com.docker.compose.image": "sha256:new", "mine": "y"})
        );
        assert!(c.get("Cmd").is_none() && c.get("Hostname").is_none());
        assert_eq!(
            (&c["Image"], &c["HostConfig"]["Memory"]),
            (&json!("r:latest"), &json!(5))
        );
        assert_eq!(
            c["NetworkingConfig"]["EndpointsConfig"]["npm"]["Aliases"],
            json!(["bambuly"])
        );
        assert_eq!(more.keys().collect::<Vec<_>>(), ["two"]);
    }

    #[test]
    fn tags() {
        assert_eq!(tag_of("localhost:5000/a/b"), "");
        assert_eq!(tag_of("localhost:5000/a/b:edge@sha256:12"), "edge");
    }
}
