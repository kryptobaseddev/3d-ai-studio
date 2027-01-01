//! How far the app is with setting up a program it fetches after a person's yes: Blender and OrcaSlicer.

use std::{
    fs,
    os::unix::fs::MetadataExt,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    thread,
};
use studio3d_spools::{Fail, Res};

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Idle,
    Working,
    Done,
    Failed,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }
}

pub struct Setup {
    what: &'static str,
    now: Mutex<(State, String)>,
    news: Condvar,
}

impl Setup {
    pub const fn new(what: &'static str) -> Self {
        Self {
            what,
            now: Mutex::new((State::Idle, String::new())),
            news: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, (State, String)> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state in words, with how much of the download is in this folder.
    pub fn now(&self, new: &Path) -> (State, String) {
        let (state, mut text) = self.lock().clone();
        if state == State::Working && text.starts_with("Downloading") {
            text += &format!(", {} MB so far", size(new) as u64 / 1_000_000);
        }
        (state, text)
    }

    pub fn working(&self) -> bool {
        self.lock().0 == State::Working
    }

    pub fn say(&self, text: impl Into<String>, state: State) {
        *self.lock() = (state, text.into());
        self.news.notify_all();
    }

    /// Does it beside everything else, unless it is being done. It gives back the version that is ready.
    pub fn start(&'static self, go: impl FnOnce() -> Res<String> + Send + 'static) {
        let mut now = self.lock();
        if now.0 == State::Working {
            return;
        }
        *now = (State::Working, "Checking this computer".into());
        drop(now);
        thread::spawn(move || match catch_unwind(AssertUnwindSafe(go)) {
            Ok(Ok(version)) => self.say(format!("{} {version} is ready", self.what), State::Done),
            Ok(Err(e)) => self.say(e.words().chars().take(400).collect::<String>(), State::Failed),
            Err(_) => self.say(format!("{} couldn't be set up", self.what), State::Failed),
        });
    }

    pub fn wait(&self) {
        let now = self.lock();
        drop(
            self.news
                .wait_while(now, |s| s.0 == State::Working)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }
}

/// Stops when this much is not free there.
pub fn room(dir: &Path, what: &str, bytes: u64) -> Res<()> {
    let disk = rustix::fs::statvfs(dir).map_err(std::io::Error::from)?;
    if disk.f_bavail * disk.f_frsize < bytes {
        let gb = bytes as f64 / 1e9;
        return Err(Fail::Runtime(format!(
            "{what} needs {gb} GB free on this computer while it is set up"
        )));
    }
    Ok(())
}

fn size(dir: &Path) -> f64 {
    let each = fs::read_dir(dir).into_iter().flatten().flatten();
    each.map(|e| match e.metadata() {
        Ok(m) if m.is_dir() => size(&e.path()),
        Ok(m) => m.len() as f64 / m.nlink().max(1) as f64,
        Err(_) => 0.0,
    })
    .sum()
}
