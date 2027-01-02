//! How a phone reaches the app, and the keys for agents outside it. An agent must never be able to widen what it may do, so none of
//! these has a tool.

use crate::{Request, Said, need, serve, some};
use serde_json::{Value, json};
use std::time::Instant;
use studio3d_spools::{Res, no, py::or_text};

fn status(r: &Request) -> Res {
    let full = serve::set;
    let inside = serve::in_container();
    let host = full("APP_HOST").unwrap_or("127.0.0.1".into());
    let open = !["127.0.0.1", "localhost", "::1"].contains(&host.as_str());
    let url = full("STUDIO3D_URL").or_else(|| {
        let ip = (open && !inside).then(serve::lan_ip)??;
        let safe = full("STUDIO3D_HTTPS").as_deref() == Some("1");
        let port = full("APP_PORT").unwrap_or("8765".into());
        Some(format!("{}://{ip}:{port}", if safe { "https" } else { "http" }))
    });
    Ok(json!({"agents": r.desk.app.agents.auth.agents(&r.desk.home)?, "phone_url": url, "container": inside}))
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let (desk, app) = (&r.desk, &r.desk.app);
    let (auth, home) = (&app.agents.auth, desk.home.as_str());
    let d = || r.json();
    let now = || Ok(json!({"agents": auth.agents(home)?}));
    let id = |d: &Value| need(d, "id").map(or_text);
    let go = || -> Option<Res> {
        Some(match (asked, private) {
            ("GET /api/account", false) => status(r),
            ("POST /api/account/agent", false) => desk
                .need("agents")
                .and_then(|()| auth.new_agent(&or_text(&d()?["name"]), home)),
            ("POST /api/account/agent/allow", false) => d().and_then(|d| {
                let (what, on) = (or_text(need(&d, "what")?), d["on"] == true);
                if what == "reports" && on {
                    desk.need("agents")?;
                }
                auth.allow(&id(&d)?, &what, on, home)?;
                now()
            }),
            ("POST /api/account/agent/rename", false) => d().and_then(|d| {
                auth.rename(&id(&d)?, &or_text(need(&d, "name")?), home)?;
                now()
            }),
            ("POST /api/account/agent/remove", false) => d().and_then(|d| {
                auth.remove(&id(&d)?, home)?;
                now()
            }),
            // what this agent would get right now
            ("POST /api/account/agent/check", false) => d().and_then(|d| {
                let (id, began) = (id(&d)?, Instant::now());
                if !auth.agents(home)?.iter().any(|a| a["id"] == *id) {
                    return no("that agent was already removed");
                }
                let (tools, all) = (app.agents.count(false), app.agents.count(true));
                Ok(json!({"tools": tools, "all": all, "ms": began.elapsed().as_millis() as u64}))
            }),
            // whose agent holds this key, so the web server can look up what that person may do
            ("POST /private/agent-owner", true) => d().and_then(|d| {
                let a = auth.agent(&format!("Bearer {}", or_text(need(&d, "key")?)))?;
                Ok(json!({"home": a.map(|a| a["home"].clone())}))
            }),
            // the person pressed Allow for an agent that signs in
            ("POST /private/agent-connected", true) => desk.need("agents").and_then(|()| {
                let d = d()?;
                auth.connected(need(&d, "client")?, &or_text(&d["name"]), home)
            }),
            ("POST /private/agent-of", true) => d().and_then(|d| {
                let a = auth.of(home, need(&d, "client")?, "")?;
                Ok(json!({"id": a.map(|a| a["id"].clone())}))
            }),
            // an admin removed a person: their folder and keys go; the web server deletes the account and the chats
            ("POST /private/person-gone", true) => d().and_then(|d| {
                let gone = or_text(need(&d, "home")?);
                desk.need("admin")?;
                {
                    let _turn = desk.turn();
                    app.forget(&gone)?;
                    if let Some(user) = some(&d, "user") {
                        app.ask("shelf.leave", json!({"who": user, "heir": desk.known().user}))?;
                    }
                }
                auth.forget(&gone)?;
                crate::log::forget(&gone);
                studio3d_maker::costs::forget(desk.ctx(), &gone)?;
                app.ask("notices.forget", json!({"home": gone}))?;
                Ok(json!({"gone": true}))
            }),
            _ => return None,
        })
    };
    Some(go()?.map(Into::into))
}
