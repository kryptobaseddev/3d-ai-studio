//! Hands the web server what to tell phones. There is no tool and no route for people: what they hear about is theirs to choose, in
//! the web server.

use crate::{Request, Said, each, need};
use serde_json::json;
use studio3d_spools::{Res, py::text};

/// A printer that is out of reach for this many seconds is no news.
pub const AWAY: i64 = 180;

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    if !private {
        return None;
    }
    let d = || r.json();
    let app = &r.desk.app;
    let fine = json!({"ok": true});
    let done: Res = match asked {
        "GET /private/notices" => app.ask("notices.waiting", json!({})).map(|n| json!({"notices": n})),
        "POST /private/notices/sent" => d().and_then(|d| {
            let ids: Vec<String> = each(need(&d, "ids")?).map(text).collect();
            app.ask("notices.sent", json!({"ids": ids})).map(|_| fine)
        }),
        "POST /private/notices/seen" => d().and_then(|d| {
            let what = text(need(&d, "what")?);
            app.ask("notices.seen", json!({"home": r.desk.home, "what": what}))
                .map(|_| fine)
        }),
        "POST /private/notices/asking" => d().and_then(|d| {
            let chat = text(need(&d, "chat")?);
            Ok(json!({"asking": app.ask("notices.asking", json!({"chat": chat}))?}))
        }),
        _ => return None,
    };
    Some(done.map(Into::into))
}
