//! Runs another program (the slicer) so that it never outlives us (`harness/studio3d/helper.py`).

use std::{
    io::{Read, Write},
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Child, Command, Stdio},
    sync::mpsc::{RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};

/// It is told what to watch, then waits for a word. When the line goes dead first, because we were stopped or let go of it, it stops the
/// program with everything that was started from there.
const WATCH: &str = "read n && { read done || kill -9 -$n; }";

struct Watch(Child);

impl Watch {
    fn new() -> std::io::Result<Self> {
        let mut sh = Command::new("/bin/sh");
        sh.args(["-c", WATCH]).current_dir("/").process_group(0);
        sh.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        sh.spawn().map(Self)
    }

    fn say(&mut self, word: &str) {
        if let Some(to) = &mut self.0.stdin {
            writeln!(to, "{word}").ok();
        }
    }

    /// Ends the program if it wasn't told that it is done.
    fn close(mut self) {
        drop(self.0.stdin.take());
        self.0.wait().ok();
    }
}

/// Runs it to its end. Gives back its exit code (-1 without one) and what it said last, which may explain a missing file.
pub fn run(cmd: &mut Command, seconds: f64) -> (i32, String) {
    match go(cmd, seconds) {
        Ok(said) => said,
        Err(e) => (-1, format!("{}: {e}", cmd.get_program().display())),
    }
}

fn go(cmd: &mut Command, seconds: f64) -> std::io::Result<(i32, String)> {
    let mut watch = Watch::new()?; // there first, so nothing is unwatched while it starts
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = cmd.spawn()?;
    watch.say(&child.id().to_string());
    let (tell, news) = channel();
    let listen = |n: usize, from: Option<Box<dyn Read + Send>>| {
        let tell = tell.clone();
        thread::spawn(move || {
            let mut all = vec![];
            if let Some(mut from) = from {
                from.read_to_end(&mut all).ok();
            }
            tell.send((n, all)).ok();
        });
    };
    listen(0, child.stdout.take().map(|s| Box::new(s) as _));
    listen(1, child.stderr.take().map(|s| Box::new(s) as _));
    let end = Instant::now() + Duration::from_secs_f64(seconds.max(0.0));
    let mut said = [vec![], vec![]];
    for _ in 0..2 {
        match news.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok((n, all)) => said[n] = all,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                watch.close();
                child.wait()?;
                return Ok((-1, format!("slicer timed out after {seconds:.0}s")));
            }
        }
    }
    let ended = child.wait()?;
    watch.say("done");
    watch.close();
    let code = ended.code().or(ended.signal().map(|s| -s)).unwrap_or(-1);
    if code == -9 || code == 137 {
        // the system does that when memory runs out
        return Ok((
            code,
            "This print is too big for the memory Bambu Studio was given. Make it smaller, or give it more: \
                   in Docker that is BAMBULY_MEMORY, for example 8g."
                .into(),
        ));
    }
    // it always complains about its missing window; if it worked shows in the file it makes, not here
    let last = if said[1].is_empty() { &said[0] } else { &said[1] };
    Ok((code, tail(String::from_utf8_lossy(last).trim(), 800).into()))
}

/// The last so many letters.
pub fn tail(s: &str, most: usize) -> &str {
    s.char_indices().rev().nth(most - 1).map_or(s, |(i, _)| &s[i..])
}
