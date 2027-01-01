//! What Docker asks every 30 seconds (`studio3d health`). Docker only notes that an app is unwell and leaves it so. After six bad
//! answers in a row this stops the app, and the restart setting in the compose file brings it back. What was going on then carries on
//! by itself.

use rustix::process::{Pid, Signal, kill_process};
use serde_json::Value;
use std::{env, fs, path::Path, process::ExitCode, time::Duration};
use ureq::{Agent, tls::TlsConfig};

const MOST: i32 = 6;

/// A field of /proc/…/stat, counted from the state.
fn stat(pid: &str, field: usize) -> Option<String> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s.rsplit_once(')')?.1.split_whitespace().nth(field).map(Into::into)
}

fn answers() -> bool {
    let set = |k: &str| env::var(k).unwrap_or_default();
    let safe = set("STUDIO3D_HTTPS") == "1" || !set("STUDIO3D_TLS_CERT").is_empty();
    // it is our own certificate, on this machine
    let how = Agent::config_builder()
        .timeout_global(Some(Duration::from_millis(3500)))
        .proxy(None)
        .tls_config(TlsConfig::builder().disable_verification(safe).build());
    let at = format!("{}://127.0.0.1:8765/health", if safe { "https" } else { "http" });
    let said = how.build().new_agent().get(at).call().ok();
    let said = said.and_then(|mut r| r.body_mut().read_to_string().ok());
    said.and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .is_some_and(|v| v["engine"] == true)
}

/// The count after this answer. -1: not well yet since this start, so still starting.
fn after(bad: i32, well: bool) -> i32 {
    match (well, bad) {
        (true, _) => 0,
        (false, ..0) => bad,
        (false, _) => bad + 1,
    }
}

pub fn ask(count: &Path) -> ExitCode {
    // when this start of the container began, so an earlier one's count never matters
    let now = stat("1", 19).unwrap_or_default();
    let was = fs::read_to_string(count).unwrap_or_default();
    let bad = was
        .split_once(' ')
        .filter(|(when, _)| *when == now)
        .and_then(|(_, n)| n.trim().parse().ok())
        .unwrap_or(-1);
    let write = |n: i32| fs::write(count, format!("{now} {n}")).ok();
    write(after(bad, false)); // before asking, as Docker cuts this off after five seconds
    let well = answers();
    let bad = after(bad, well);
    write(bad);
    if bad >= MOST {
        println!("no answer six times in a row; stopping the app so that it starts again");
        // the app itself, beside tini, and not with a kind word, as it may be stuck
        for p in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let name = p.file_name().to_string_lossy().into_owned();
            let Ok(id) = name.parse::<i32>() else { continue };
            if id != 1 && id != std::process::id() as i32 && stat(&name, 1).as_deref() == Some("1") {
                Pid::from_raw(id).map(|p| kill_process(p, Signal::KILL));
            }
        }
    }
    if well { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::after;

    #[test]
    fn only_an_app_that_was_well_is_counted() {
        let run = |all: &[bool]| all.iter().fold(-1, |bad, well| after(bad, *well));
        assert_eq!(run(&[false; 9]), -1);
        assert_eq!(run(&[true, false, false]), 2);
        assert_eq!(run(&[true, false, false, true, false]), 1);
        assert_eq!(
            run(&[false, true, false, false, false, false, false, false]),
            super::MOST
        );
    }
}
