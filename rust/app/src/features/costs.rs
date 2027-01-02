//! What Claude and Meshy cost (rust/maker/src/costs.rs). Everyone sees their own; an admin also sees what everybody's came to, but not what it
//! was about.

use super::word;
use crate::{
    Desk, Request, Said,
    agents::{Call, Out},
    each,
};
use chrono::{Datelike, Local, Months, NaiveDate, TimeZone};
use serde_json::Value;
use studio3d_maker::costs::{self, Asked};
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, at},
};

fn time(r: &Request, k: &str) -> Res<Option<f64>> {
    let t = r.q(k);
    if t.is_empty() {
        return Ok(None);
    }
    let t: Option<f64> = t.parse().ok().filter(|t: &f64| t.is_finite());
    t.map(Some)
        .ok_or_else(|| Fail::Value(format!("{k} must be a time in seconds")))
}

fn asked<'a>(r: &'a Request, desk: &'a Desk) -> Res<Asked<'a>> {
    let all = r.q("who") == "all";
    if all {
        desk.need("admin")?;
    }
    Ok(Asked {
        home: (!all).then_some(desk.home.as_str()),
        from: time(r, "from")?.unwrap_or_default(),
        to: time(r, "to")?,
        chat: Some(r.q("chat")).filter(|c| !c.is_empty()),
    })
}

/// The credits left are the account's, so they are for who may spend them.
fn left(desk: &Desk) -> Res {
    let mut out = costs::left(desk.ctx())?;
    if !desk.may("credits") && !desk.may("admin") {
        out["left"] = Value::Null;
    }
    Ok(out)
}

pub fn route(r: &Request, asked_for: &str, private: bool) -> Said {
    let (desk, ctx) = (&r.desk, r.desk.ctx());
    let go = || -> Option<Res> {
        Some(match (asked_for, private) {
            ("GET /api/costs", false) => asked(r, desk).and_then(|q| costs::summary(ctx, &q)),
            ("GET /api/costs/entries", false) => {
                asked(r, desk).and_then(|q| costs::entries(ctx, &q, &desk.home, r.q("before").parse().ok(), None))
            }
            ("GET /api/costs/left", false) => left(desk),
            // Claude is called by the web server too, which says here what it used
            ("POST /private/costs", true) => r.json().and_then(|d| costs::claude(ctx, &d)),
            ("POST /private/costs/before", true) => r
                .json()
                .and_then(|d| costs::before(ctx, &each(&d["chats"]).cloned().collect::<Vec<_>>())),
            _ => return None,
        })
    };
    Some(go()?.map(Into::into))
}

/// A month such as 2027-01, from its first moment to the next one's.
fn month(said: &str) -> Res<(f64, f64)> {
    let first = if said.is_empty() {
        Local::now().date_naive().with_day(1)
    } else {
        NaiveDate::parse_from_str(&format!("{said}-01"), "%Y-%m-%d").ok()
    };
    let start = |d: NaiveDate| {
        let t = d.and_hms_opt(0, 0, 0)?;
        Local.from_local_datetime(&t).earliest().map(|t| t.timestamp() as f64)
    };
    let both = first.and_then(|d| Some((start(d)?, start(d.checked_add_months(Months::new(1))?)?)));
    both.ok_or_else(|| Fail::Value("give the month like 2027-01".into()))
}

fn read(c: &Call, a: &Obj) -> Res {
    let (desk, ctx) = (&c.desk, c.desk.ctx());
    let project = word(a, "project", "");
    let (from, to) = if project.is_empty() {
        month(&word(a, "month", ""))?
    } else {
        (0.0, f64::MAX)
    };
    let most = at(a, "limit").as_i64().unwrap_or(20);
    if !(1..=200).contains(&most) {
        return no("limit must be between 1 and 200");
    }
    let q = Asked {
        home: Some(&desk.home),
        from,
        to: Some(to),
        chat: Some(project.as_str()).filter(|p| !p.is_empty()),
    };
    let mut out = costs::summary(ctx, &q)?;
    if let Some(o) = out.as_object_mut() {
        o.shift_remove("times");
    }
    let all = costs::entries(ctx, &q, &desk.home, None, Some(most as usize))?;
    out["entries"] = all["entries"].clone();
    out["more"] = all["more"].clone();
    out["meshy_credits_left"] = left(desk)?["left"].take();
    Ok(out)
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    (name == "costs_get").then(|| read(c, a).map(Into::into))
}
