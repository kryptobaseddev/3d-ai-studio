//! What Claude and Meshy cost: one line for every paid call, kept where the call is made. Only this opens costs.db.
//!
//! Claude never says what a call cost, so dollars are worked out from the tokens it reports and the prices in maker/prices.json. Meshy's
//! credits are what a task should take until Meshy says what it took. `sure` is 0 for a guess: a model newer than the prices, or a
//! task Meshy has said nothing about yet.

use crate::{keys, meshy};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use studio3d_spools::{
    Ctx, Fail, Res, journal,
    py::{Obj, or_text},
    store::Db,
};

const SCHEMA: &str = "
create table if not exists costs(
  id integer primary key autoincrement, at real not null, home text not null, service text not null, what text not null,
  chat text, about text, agent text, ref text unique not null, model text, usd real not null default 0, credits real not null default 0,
  sure integer not null default 1, fresh integer not null default 0, written integer not null default 0, cached integer not null default 0,
  answered integer not null default 0, searches integer not null default 0, calls integer not null default 1);
create index if not exists costs_at on costs(at);
create index if not exists costs_chat on costs(chat);
";

/// Entries at a time.
const PAGE: usize = 40;
/// Seconds after which Meshy is no longer asked what a task took.
const ASK_FOR: f64 = 3.0 * 86400.0;

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// In one transaction: all of it happens, or none.
fn with<T>(ctx: &Ctx, f: impl FnOnce(&Db) -> Res<T>) -> Res<T> {
    let path = ctx.config.join("costs.db");
    if !path.exists() {
        fs::create_dir_all(&ctx.config)?;
        let mut how = OpenOptions::new();
        how.create(true).truncate(false).write(true).mode(0o600).open(&path)?;
    }
    let c = Connection::open(&path)?;
    c.busy_timeout(Duration::from_secs(10))?;
    c.execute_batch("begin immediate")?;
    c.execute_batch(SCHEMA)?;
    let db = Db::from(c);
    let out = f(&db)?; // closing without a commit undoes it
    db.run("commit", &[])?;
    Ok(out)
}

// ---- Claude

fn prices(ctx: &Ctx) -> Res<&'static Value> {
    static ALL: OnceLock<Value> = OnceLock::new();
    if let Some(all) = ALL.get() {
        return Ok(all);
    }
    let all = serde_json::from_slice(&fs::read(ctx.data.join("maker/prices.json"))?)
        .map_err(|e| Fail::Broken(format!("the prices: {e}")))?;
    Ok(ALL.get_or_init(|| all))
}

/// Dollars for what one model read and wrote, and whether its price is known.
fn priced(all: &Value, used: &Value) -> (f64, bool) {
    let id = used["model"].as_str().unwrap_or_default();
    let known = &all["models"][id];
    let price = if known.is_null() {
        &all["models"][all["newer"].as_str().unwrap_or_default()]
    } else {
        known
    };
    let usd: f64 = ["in", "write", "hour", "cached", "out"]
        .iter()
        .map(|k| used[*k].as_f64().unwrap_or_default().max(0.0) * price[*k].as_f64().unwrap_or_default())
        .sum();
    (usd / 1e6, !known.is_null())
}

/// One call to Claude: {what, chat, about, ref, searches, used: [{model, in, write, hour, cached, out}]}. Calls with the same `ref` are
/// one line: an answer takes a call for every step.
pub fn claude(ctx: &Ctx, d: &Value) -> Res {
    let all = prices(ctx)?;
    let n = |u: &Value, k: &str| u[k].as_f64().unwrap_or_default().max(0.0) as i64;
    let (mut usd, mut sure, mut sums) = (0.0, true, [0i64; 4]);
    let used = d["used"].as_array().map(Vec::as_slice).unwrap_or_default();
    for u in used {
        let (cost, known) = priced(all, u);
        usd += cost;
        sure &= known;
        for (sum, more) in sums
            .iter_mut()
            .zip([n(u, "in"), n(u, "write") + n(u, "hour"), n(u, "cached"), n(u, "out")])
        {
            *sum += more;
        }
    }
    let searches = n(d, "searches");
    usd += searches as f64 * all["search"].as_f64().unwrap_or_default();
    let model = used.last().map_or(Value::Null, |u| u["model"].clone());
    let about: String = or_text(&d["about"]).chars().take(80).collect();
    let about = if about.is_empty() { Value::Null } else { about.into() };
    let id = match or_text(&d["ref"]) {
        r if r.is_empty() => uuid::Uuid::new_v4().to_string(),
        r => r,
    };
    let row = [
        json!(now()),
        whose().into(),
        or_text(&d["what"]).into(),
        d["chat"].clone(),
        about,
        id.into(),
        model,
        json!(usd),
        sure.into(),
        sums[0].into(),
        sums[1].into(),
        sums[2].into(),
        sums[3].into(),
        searches.into(),
    ];
    with(ctx, |db| {
        db.run(
            "insert into costs(at, home, service, what, chat, about, ref, model, usd, sure, fresh, written, cached, answered, searches) \
             values(?,?,'claude',?,?,?,?,?,?,?,?,?,?,?,?) on conflict(ref) do update set usd=usd+excluded.usd, sure=min(sure, excluded.sure), \
             model=excluded.model, fresh=fresh+excluded.fresh, written=written+excluded.written, cached=cached+excluded.cached, \
             answered=answered+excluded.answered, searches=searches+excluded.searches, calls=calls+1",
            &row,
        )
    })?;
    Ok(json!({"kept": true}))
}

/// The same for work that must not stop because of it.
pub fn note_claude(ctx: &Ctx, d: &Value) {
    unkept(claude(ctx, d).map(drop));
}

/// What chats had cost before each call was kept: [{chat, about, home, at, usd}]. Safe to send again.
pub fn before(ctx: &Ctx, chats: &[Value]) -> Res {
    with(ctx, |db| {
        for c in chats {
            let row = ["at", "home", "chat", "about"].map(|k| c[k].clone());
            let mut row = row.to_vec();
            row.extend([format!("before:{}", or_text(&c["chat"])).into(), c["usd"].clone()]);
            db.run(
                "insert into costs(at, home, service, what, chat, about, ref, usd, sure, calls) values(?,?,'claude','before',?,?,?,?,0,0) \
                 on conflict(ref) do nothing",
                &row,
            )?;
        }
        Ok(json!({"kept": chats.len()}))
    })
}

// ---- Meshy

/// What a paid use of Meshy is part of.
pub struct Use<'a> {
    pub what: &'a str,
    pub chat: &'a str,
    pub about: &'a str,
    pub agent: Option<&'a str>,
}

/// Something was started at Meshy that should take this many credits. Never stops the work it is about: it is paid for already.
pub fn credits(ctx: &Ctx, u: &Use, task: Option<&str>, n: f64, sure: bool) {
    let about: String = u.about.chars().take(80).collect();
    let id = task.map_or_else(|| format!("guess:{}", uuid::Uuid::new_v4()), |t| format!("meshy:{t}"));
    let row = [
        json!(now()),
        whose().into(),
        u.what.into(),
        u.chat.into(),
        if about.is_empty() { Value::Null } else { about.into() },
        json!(u.agent),
        id.into(),
        json!(n),
        sure.into(),
    ];
    unkept(with(ctx, |db| {
        db.run(
            "insert into costs(at, home, service, what, chat, about, agent, ref, credits, sure) values(?,?,'meshy',?,?,?,?,?,?,?) \
             on conflict(ref) do nothing",
            &row,
        )
    }));
}

/// Meshy said what a task took, which is nothing when it failed.
pub fn settle(ctx: &Ctx, task: &str, t: &Value) {
    let Some(n) = t["consumed_credits"].as_f64() else {
        return;
    };
    unkept(with(ctx, |db| {
        db.run(
            "update costs set credits=?, sure=1 where ref=?",
            &[json!(n), format!("meshy:{task}").into()],
        )
    }));
}

/// Asks about tasks nobody waited for.
fn catch_up(ctx: &Ctx) -> Res<()> {
    let open = with(ctx, |db| {
        db.rows(
            "select substr(ref, 7) as task from costs where ref like 'meshy:%' and sure=0 and at>? order by id desc limit 5",
            &[json!(now() - ASK_FOR)],
        )
    })?;
    for o in open {
        let task = or_text(&o["task"]);
        if let Ok(t) = meshy::look(ctx, &task) {
            settle(ctx, &task, &t);
        }
    }
    Ok(())
}

fn whose() -> String {
    journal::home().unwrap_or_else(|| "main".into())
}

fn unkept(r: Res<()>) {
    if let Err(e) = r {
        eprintln!("a cost was not kept: {}", e.words());
        journal::line("costs.unkept", &json!({"error": journal::kind(&e)}));
    }
}

// ---- looking

/// Whose costs, from when to when, and of which chat.
#[derive(Default)]
pub struct Asked<'a> {
    /// none: everyone's, for an admin
    pub home: Option<&'a str>,
    pub from: f64,
    pub to: Option<f64>,
    pub chat: Option<&'a str>,
}

impl Asked<'_> {
    fn filter(&self) -> (String, Vec<Value>) {
        let mut sql = "at>=?".to_string();
        let mut v = vec![json!(self.from)];
        let more = [
            (self.to.map(|t| json!(t)), "at<?"),
            (self.home.map(Value::from), "home=?"),
            (self.chat.map(Value::from), "chat=?"),
        ];
        for (value, how) in more {
            if let Some(value) = value {
                sql += &format!(" and {how}");
                v.push(value);
            }
        }
        (sql, v)
    }
}

const SUMS: &str = "sum(usd) as usd, sum(credits) as credits, min(case when service='claude' then sure else 1 end) as usd_sure, \
     min(case when service='meshy' then sure else 1 end) as credits_sure, count(*) as times";

/// The totals, and what they are made of.
pub fn summary(ctx: &Ctx, q: &Asked) -> Res {
    let (only, v) = q.filter();
    with(ctx, |db| {
        let by = |what: &str, and: &str| {
            let sql = format!(
                "select {what}, {SUMS} from costs where {only}{and} group by 1 order by sum(usd) desc, sum(credits) desc limit 50"
            );
            db.rows(&sql, &v)
        };
        let total = db.row(
            &format!("select {SUMS}, sum(calls) as calls, sum(fresh) as fresh, sum(written) as written, sum(cached) as cached, \
                      sum(answered) as answered, sum(searches) as searches from costs where {only}"),
            &v,
        )?;
        // a chat is called what was asked first
        let chats = by(
            "chat, (select about from costs n where n.chat=costs.chat and n.what in ('chat', 'before') and n.about is not null order by at limit 1) as title, \
             max(agent) as agent, max(about) as about",
            " and chat is not null",
        )?;
        let (mine, me) = match q.home {
            Some(h) => ("where home=?", vec![Value::from(h)]),
            None => ("", vec![]),
        };
        let first = db.row(&format!("select min(at) as at from costs {mine}"), &me)?;
        // a quarter of an hour fits every time zone, so the page can make its own days of them
        let times = db.rows(
            &format!("select cast(at/900 as integer)*900 as at, sum(usd) as usd, sum(credits) as credits from costs where {only} group by 1 order by 1"),
            &v,
        )?;
        let mut out = json!({
            "total": total, "first": first.map(|f| f["at"].clone()), "times": times, "what": by("service || ':' || what as what", "")?,
        });
        if q.home.is_some() {
            out["chats"] = json!(chats);
        } else {
            out["people"] = json!(by("home", "")?);
        }
        Ok(out)
    })
}

/// Every line, newest first. What other people's were about stays theirs: `me` is who is looking.
pub fn entries(ctx: &Ctx, q: &Asked, me: &str, before: Option<i64>, most: Option<usize>) -> Res {
    let (mut only, mut v) = q.filter();
    if let Some(id) = before {
        only += " and (at, id) < (select at, id from costs where id=?)";
        v.push(id.into());
    }
    let most = most.unwrap_or(PAGE).clamp(1, 200);
    v.push((most + 1).into());
    let mut all = with(ctx, |db| {
        db.rows(
            &format!("select id, at, home, service, what, chat, about, agent, model, usd, credits, sure, fresh, written, cached, answered, searches, calls \
                      from costs where {only} order by at desc, id desc limit ?"),
            &v,
        )
    })?;
    let more = all.len() > most;
    all.truncate(most);
    for r in all.iter_mut().filter(|r| r["home"] != me) {
        for k in ["chat", "about", "agent"] {
            r.insert(k.into(), Value::Null);
        }
    }
    Ok(json!({"entries": all, "more": more}))
}

/// What the services themselves say right now.
pub fn left(ctx: &Ctx) -> Res {
    let has = |s: &str| keys::get(ctx, s).map(|k| k.is_some_and(|k| !k.is_empty()));
    let meshy = has("meshy")?;
    if meshy {
        catch_up(ctx)?;
    }
    Ok(json!({"claude": has("claude")?, "meshy": meshy, "left": if meshy { meshy::balance(ctx) } else { Value::Null }}))
}

/// Somebody's account was removed. What was paid stays in the totals, without whose or what about.
pub fn forget(ctx: &Ctx, home: &str) -> Res<()> {
    with(ctx, |db| {
        db.run(
            "update costs set home='', chat=null, about=null, agent=null where home=?",
            &[home.into()],
        )
    })
}

pub(crate) fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    Some(match name {
        "costs.claude" => claude(ctx, &Value::from(a.clone())),
        "costs.before" => before(ctx, a.get("chats").and_then(Value::as_array).map_or(&[], Vec::as_slice)),
        "costs.forget" => forget(ctx, a.get("home").and_then(Value::as_str).unwrap_or_default()).map(|()| Value::Null),
        "costs.left" => left(ctx),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(name: &str) -> Ctx {
        let config = std::env::temp_dir().join(format!("costs-{name}-{}", uuid::Uuid::new_v4().simple()));
        Ctx {
            db: config.join("spools.db"),
            data: concat!(env!("CARGO_MANIFEST_DIR"), "/../../harness/studio3d").into(),
            config,
            bambu: None,
        }
    }

    fn near(v: &Value, want: f64) {
        assert!((v.as_f64().unwrap() - want).abs() < 1e-9, "{v} is not {want}");
    }

    #[test]
    fn an_answer_is_one_line_at_the_listed_prices() {
        let c = ctx("claude");
        let step = json!({"what": "chat", "chat": "abc", "about": "A hook", "ref": "run-1",
            "used": [{"model": "claude-opus-5-6", "in": 1000, "write": 2000, "cached": 10000, "out": 500}]});
        claude(&c, &step).unwrap();
        claude(&c, &step).unwrap();
        claude(&c, &json!({"what": "search", "ref": "s", "searches": 1, "used": [{"model": "claude-opus-9", "in": 1000, "out": 0}]})).unwrap();
        let one = 0.004 + 0.01 + 0.002 + 0.01;
        let s = summary(
            &c,
            &Asked {
                home: Some("main"),
                ..Asked::default()
            },
        )
        .unwrap();
        near(&s["total"]["usd"], one * 2.0 + 0.01 + 0.004);
        assert_eq!(s["total"]["usd_sure"], 0, "a newer model's price is a guess");
        assert_eq!(
            (&s["chats"][0]["title"], &s["chats"][0]["usd_sure"]),
            (&json!("A hook"), &json!(1))
        );
        let all = entries(&c, &Asked::default(), "main", None, None).unwrap();
        assert_eq!(all["entries"].as_array().unwrap().len(), 2);
        assert_eq!(
            (&all["entries"][1]["calls"], &all["entries"][1]["cached"]),
            (&json!(2), &json!(20000))
        );
        fs::remove_dir_all(c.config).ok();
    }

    #[test]
    fn meshy_has_the_last_word_and_others_see_no_names() {
        let c = ctx("meshy");
        let u = Use {
            what: "shape",
            chat: "abc",
            about: "a secret",
            agent: None,
        };
        credits(&c, &u, Some("t-1"), 20.0, false);
        credits(&c, &u, Some("t-1"), 20.0, false);
        credits(&c, &u, Some("t-2"), 20.0, false);
        settle(&c, "t-1", &json!({"consumed_credits": 15}));
        settle(&c, "t-2", &json!({"consumed_credits": null}));
        let s = summary(&c, &Asked::default()).unwrap();
        near(&s["total"]["credits"], 35.0);
        assert_eq!(s["people"][0]["credits_sure"], 0);
        let seen = entries(&c, &Asked::default(), "another1", None, Some(1)).unwrap();
        assert_eq!(
            (&seen["more"], &seen["entries"][0]["about"]),
            (&json!(true), &Value::Null)
        );
        let id = seen["entries"][0]["id"].as_i64();
        let rest = entries(&c, &Asked::default(), "main", id, None).unwrap();
        assert_eq!((&rest["more"], &rest["entries"][0]["sure"]), (&json!(false), &json!(1)));
        forget(&c, "main").unwrap();
        let s = summary(&c, &Asked::default()).unwrap();
        near(&s["total"]["credits"], 35.0);
        assert_eq!(s["people"][0]["home"], "");
        fs::remove_dir_all(c.config).ok();
    }

    #[test]
    fn what_was_spent_before_is_taken_over_once() {
        let c = ctx("before");
        let old = [json!({"chat": "abc", "about": "Old", "home": "main", "at": 5.0, "usd": 0.21})];
        before(&c, &old).unwrap();
        before(&c, &old).unwrap();
        let q = Asked {
            home: Some("main"),
            chat: Some("abc"),
            to: Some(6.0),
            from: 5.0,
        };
        near(&summary(&c, &q).unwrap()["total"]["usd"], 0.21);
        fs::remove_dir_all(c.config).ok();
    }
}
