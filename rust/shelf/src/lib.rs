//! What people keep: who owns each model and template, who may see it, and where its files are. Only this opens library.db and the folder
//! beside it.
//!
//! Every item has a random id for good, so names can change and repeat, and sharing changes one field and moves no files. `owner` may pass
//! to someone else; `maker` never does. A model or a template's shape is written once into <id>/v<version>/; only the words on a template
//! change in place. `who` is always a person's sign-in id. Nothing here knows about folders on a NAS or about browsers.
//!
//! `with(ctx, One(who), …)` sees and changes only what that person may: `items` and `marks` are then filtered views in front of the tables,
//! and a trigger stops a change to somebody else's row, whatever a query says. Changes name the table itself (`main.items`). `Everyone` is
//! for what goes across people, and stands only where the rule is checked beside it. web/src/server/rows.server.ts does the same for chats
//! and accounts.

pub mod files;

use rusqlite::{Connection, functions::FunctionFlags};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::OpenOptions,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{self, Obj, at, or_text, text, truthy},
    store::Db,
};

const VERSION: i64 = 1;
const SCHEMA: &str = "
create table if not exists items (
  id text primary key, kind text not null, owner text not null, maker text not null, creator text not null default '', visibility text not null default 'private',
  name text not null, note text not null default '', collection text not null default '', version integer not null default 1,
  file text not null default '', sha text not null default '', size integer not null default 0, about text not null default '{}',
  copy_of text, was text, was_shared integer not null default 0, gone integer not null default 0, made real not null, changed real not null);
create index if not exists items_owner on items (owner, gone);
create index if not exists items_sha on items (sha);
create table if not exists marks (person text not null, item text not null, star integer not null default 0, hide integer not null default 0,
  primary key (person, item));
create table if not exists facts (what text primary key, value text not null);
";
/// These belong to one connection and are never in the file. What a query sees and changes is one person's, whatever it says.
const GUARD: &str = "
create temp view items as select * from main.items where owner = me() or visibility = 'shared';
create temp view marks as select * from main.marks where person = me();
create temp trigger items_add before insert on main.items when new.owner is not me() begin select raise(abort, 'that belongs to someone else'); end;
create temp trigger items_from before update on main.items when old.owner is not me() begin select raise(abort, 'that belongs to someone else'); end;
create temp trigger items_to before update on main.items when new.owner is not me() begin select raise(abort, 'that belongs to someone else'); end;
create temp trigger items_drop before delete on main.items when old.owner is not me() begin select raise(abort, 'that belongs to someone else'); end;
create temp trigger marks_add before insert on main.marks when new.person is not me() begin select raise(abort, 'that belongs to someone else'); end;
create temp trigger marks_from before update on main.marks when old.person is not me() begin select raise(abort, 'that belongs to someone else'); end;
create temp trigger marks_to before update on main.marks when new.person is not me() begin select raise(abort, 'that belongs to someone else'); end;
create temp trigger marks_drop before delete on main.marks when old.person is not me() begin select raise(abort, 'that belongs to someone else'); end;
";
const SELECT: &str = "select i.*, m.star, m.hide from items i left join marks m on m.item = i.id and m.person = ?1 ";
/// The words on an item, and how long each may be.
const WORDS: [(&str, usize); 3] = [("name", 80), ("note", 400), ("collection", 120)];

fn hold<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> f64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0.0, |d| d.as_secs_f64())
}

// ---- the file

/// Whose things a query is about.
#[derive(Clone, Copy)]
enum Who<'a> {
    /// a sign-in id
    One(&'a str),
    /// for what goes across people. Stands only where the rule is checked beside it
    Everyone,
}
use Who::{Everyone, One};

/// The library files this program has opened. Held while one is open.
static OPEN: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);
/// Held by changes that read first and write after.
static CHANGE: Mutex<()> = Mutex::new(());

fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(format!("the library: {e}"))
}

/// Does something in one transaction: all of it happens, or none.
fn with<T>(ctx: &Ctx, who: Who, f: impl FnOnce(&Db) -> Res<T>) -> Res<T> {
    if matches!(who, One("")) {
        return Err(sign_in());
    }
    let path = ctx.config.join("library.db");
    let mut ready = hold(&OPEN);
    let fresh = !ready.contains(&path) || !path.exists();
    if fresh {
        std::fs::create_dir_all(&ctx.config).map_err(broken)?;
        let mut how = OpenOptions::new();
        how.create(true).truncate(false).write(true).mode(0o600);
        how.open(&path).map_err(broken)?;
    }
    let c = Connection::open(&path)?;
    c.busy_timeout(Duration::from_secs(20))?;
    if fresh {
        let made: i64 = c.query_row("pragma user_version", [], |r| r.get(0))?;
        if made > VERSION {
            return no("the library was made by a newer version of this app. Update the app to open it");
        }
        c.execute_batch(&format!("{SCHEMA} pragma user_version = {VERSION};"))?;
        ready.insert(path);
    }
    if let One(who) = who {
        let me = who.to_string();
        let how = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
        c.create_scalar_function("me", 0, how, move |_| Ok(me.clone()))?;
        c.execute_batch(GUARD)?;
    }
    c.execute_batch("begin")?;
    let db = Db::from(c);
    let out = f(&db)?; // closing without a commit undoes it
    db.run("commit", &[])?;
    Ok(out)
}

fn sign_in() -> Fail {
    Fail::Denied("sign in first".into())
}

// ---- looking

fn tidy(k: &str, v: &Value) -> String {
    let most = WORDS.iter().find(|(w, _)| *w == k).map_or(0, |(_, n)| *n);
    let v = or_text(v);
    let space = |c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c);
    let words: Vec<&str> = v.split(space).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(most).collect()
}

fn item(mut d: Obj, who: &str) -> Res<Value> {
    let about: Value = serde_json::from_str(&text(at(&d, "about"))).map_err(|e| Fail::Value(e.to_string()))?;
    let (mine, star, hide) = (at(&d, "owner") == who, truthy(at(&d, "star")), truthy(at(&d, "hide")));
    for (k, v) in [
        ("about", about),
        ("mine", mine.into()),
        ("star", star.into()),
        ("hide", hide.into()),
    ] {
        d.insert(k.into(), v);
    }
    Ok(d.into())
}

/// Everything this person may see, newest first.
pub fn listing(ctx: &Ctx, who: &str) -> Res {
    let q =
        format!("{SELECT} where not i.gone and (i.owner = ?1 or i.visibility = 'shared') order by i.made desc, i.id");
    let rows = with(ctx, One(who), |db| db.rows(&q, &[who.into()]))?;
    rows.into_iter().map(|r| item(r, who)).collect()
}

/// One item. Somebody else's private one doesn't exist, as far as anyone can tell.
pub fn get(ctx: &Ctx, who: &str, id: &str, change: bool) -> Res {
    let q = format!("{SELECT} where i.id = ?2 and not i.gone and (i.owner = ?1 or i.visibility = 'shared')");
    let row = match is_id(id) {
        true => with(ctx, One(who), |db| db.row(&q, &[who.into(), id.into()]))?,
        false => None,
    };
    let row = row.ok_or_else(|| Fail::NoFile("that isn't in the library any more".into()))?;
    if change && at(&row, "owner") != who {
        return denied("only the person who made this can change it. Save a copy to make it your own");
    }
    item(row, who)
}

fn denied<T>(why: &str) -> Res<T> {
    Err(Fail::Denied(why.into()))
}

/// Where an item's files are. A shared template that was deleted still answers, for the prints made with it.
pub fn folder(ctx: &Ctx, who: &str, id: &str, version: &Value) -> Res<Option<PathBuf>> {
    if !is_id(id) {
        return Ok(None);
    }
    let r = with(ctx, Everyone, |db| {
        db.row(
            "select owner, visibility, version, was_shared from items where id = ?",
            &[id.into()],
        )
    })?;
    let asked = truthy(version);
    let may =
        |r: &Obj| at(r, "owner") == who || at(r, "visibility") == "shared" || truthy(at(r, "was_shared")) && asked;
    let Some(r) = r.filter(may) else {
        return Ok(None);
    };
    let version = if asked { version } else { at(&r, "version") };
    let Some(version) = py::int(version) else {
        return Ok(None);
    };
    Ok(Some(files::version(ctx, id, version)).filter(|d| d.is_dir()))
}

pub fn path(ctx: &Ctx, who: &str, id: &str) -> Res<PathBuf> {
    let (d, dir) = (get(ctx, who, id, false)?, folder(ctx, who, id, &Value::Null)?);
    let file = d["file"].as_str().filter(|f| !f.is_empty());
    let p = dir.zip(file).map(|(dir, file)| dir.join(file));
    p.filter(|p| p.is_file())
        .ok_or_else(|| Fail::NoFile("the file of that model is missing".into()))
}

/// The item of theirs that already holds this very file, or null.
pub fn same(ctx: &Ctx, who: &str, sha: &Value) -> Res {
    with(ctx, One(who), |db| {
        let q = "select id from items where owner = ? and sha = ? and sha != '' and not gone order by made, id";
        let r = db.row(q, &[who.into(), sha.clone()])?;
        Ok(r.map_or(Value::Null, |r| at(&r, "id").clone()))
    })
}

pub fn is_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 12 && matches!(b[0], b'm' | b't') && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

pub fn new_id(kind: &str) -> String {
    const LETTERS: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";
    let r = uuid::Uuid::new_v4().into_bytes(); // bytes 6 and 8 hold its kind, so they aren't random
    let r = r[..6].iter().chain(&r[9..14]);
    let first = kind.chars().next().unwrap_or('m');
    std::iter::once(first)
        .chain(r.map(|b| char::from(LETTERS[usize::from(*b) % LETTERS.len()])))
        .collect()
}

// ---- changing

/// Takes a folder of finished files in as a new item. Gives back its id.
pub fn add(ctx: &Ctx, who: &str, a: &Obj) -> Res {
    let get = |k| at(a, k);
    if who.is_empty() {
        return Err(sign_in());
    }
    let kind = text(get("kind"));
    if !["model", "template"].contains(&&*kind) {
        return no("a library item is a model or a template");
    }
    let id = get("iid").as_str().filter(|i| !i.is_empty());
    let id = id.map_or_else(|| new_id(&kind), String::from);
    let (draft, now) = (PathBuf::from(text(get("draft"))), now());
    let size = files::size(&draft).map_err(broken)?;
    files::place(ctx, &draft, &id, 1)?;
    let shared = truthy(get("shared"));
    let name = match tidy("name", get("name")) {
        n if n.is_empty() => "Untitled".into(),
        n => n,
    };
    let creator: String = or_text(get("creator")).chars().take(80).collect();
    let about = if truthy(get("about")) {
        get("about").to_string()
    } else {
        "{}".into()
    };
    let made = if truthy(get("made")) {
        get("made").clone()
    } else {
        json!(now)
    };
    let row = [
        json!(id),
        json!(kind),
        json!(who),
        json!(who),
        json!(creator),
        json!(seen(shared)),
        json!(name),
        json!(tidy("note", get("note"))),
        json!(tidy("collection", get("collection"))),
        get("file").clone(),
        get("sha").clone(),
        json!(size),
        json!(about),
        get("copy_of").clone(),
        get("was").clone(),
        json!(i64::from(shared)),
        made,
        json!(now),
    ];
    let done = with(ctx, One(who), |db| {
        db.run(
            "insert into main.items (id, kind, owner, maker, creator, visibility, name, note, collection, file, sha, size, about, copy_of, was, was_shared, made, changed)
             values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            &row,
        )
    });
    if let Err(e) = done {
        files::remove(ctx, &id);
        return Err(e);
    }
    Ok(id.into())
}

fn seen(shared: bool) -> &'static str {
    if shared { "shared" } else { "private" }
}

fn merged(old: &Value, new: &Value) -> String {
    let mut all = old.as_object().cloned().unwrap_or_default();
    all.extend(new.as_object().cloned().unwrap_or_default());
    Value::from(all).to_string()
}

/// A new version of an item of theirs. The older ones stay for what was made with them.
pub fn renew(ctx: &Ctx, who: &str, id: &str, a: &Obj) -> Res {
    let _one = hold(&CHANGE);
    let d = get(ctx, who, id, true)?;
    let n = py::int(&d["version"]).unwrap_or(0) + 1;
    std::fs::remove_dir_all(files::version(ctx, id, n)).ok(); // left by a save that never finished
    files::place(ctx, &PathBuf::from(text(at(a, "draft"))), id, n)?;
    let name = if truthy(at(a, "name")) {
        at(a, "name")
    } else {
        &d["name"]
    };
    let row = [
        json!(n),
        json!(tidy("name", name)),
        json!(merged(&d["about"], at(a, "about"))),
        json!(now()),
        json!(id),
    ];
    with(ctx, One(who), |db| {
        db.run(
            "update main.items set version = ?, name = ?, about = ?, changed = ? where id = ?",
            &row,
        )
    })?;
    Ok(n.into())
}

pub fn edit(ctx: &Ctx, who: &str, id: &str, new: &Value) -> Res {
    {
        let _one = hold(&CHANGE);
        let d = get(ctx, who, id, true)?;
        let [name, note, collection] = WORDS.map(|(k, _)| {
            if new[k].is_null() {
                text(&d[k])
            } else {
                tidy(k, &new[k])
            }
        });
        if name.is_empty() {
            return no("give it a name");
        }
        let row = [
            json!(name),
            json!(note),
            json!(collection),
            json!(merged(&d["about"], &new["about"])),
            json!(now()),
            json!(id),
        ];
        with(ctx, One(who), |db| {
            db.run(
                "update main.items set name = ?, note = ?, collection = ?, about = ?, changed = ? where id = ?",
                &row,
            )
        })?;
    }
    get(ctx, who, id, false)
}

/// Lets everyone here use it, or stops that. An admin can stop anyone's sharing, and share only what is theirs.
pub fn share(ctx: &Ctx, who: &str, id: &str, on: bool, admin: bool) -> Res {
    let mut d = get(ctx, who, id, false)?;
    let mine = d["mine"] == true;
    if !mine && (on || !admin) {
        return denied("only the person who made this can share it");
    }
    if on && d["about"]["licence"]["share"] == false {
        return no("its license doesn't allow sharing the file");
    }
    if on && truthy(&d["about"]["script"]) {
        return no("this was made from a chat script, which can't be shared");
    }
    let row = [json!(seen(on)), json!(i64::from(on)), json!(now()), json!(id)];
    with(ctx, if mine { One(who) } else { Everyone }, |db| {
        db.run(
            "update main.items set visibility = ?, was_shared = max(was_shared, ?), changed = ? where id = ?",
            &row,
        )
    })?;
    d["visibility"] = seen(on).into();
    Ok(d)
}

pub fn delete(ctx: &Ctx, who: &str, id: &str, admin: bool) -> Res<()> {
    let d = get(ctx, who, id, false)?;
    if d["mine"] != true && !admin {
        return denied("only the person who made this can delete it; hide it instead");
    }
    remove(ctx, &[d.as_object().cloned().unwrap_or_default()])
}

/// A template that others could use keeps its small files, so that what they made with it still opens. Everyone's stars on it go too.
fn remove(ctx: &Ctx, items: &[Obj]) -> Res<()> {
    let stays = |d: &Obj| at(d, "kind") == "template" && truthy(at(d, "was_shared"));
    with(ctx, Everyone, |db| {
        for d in items {
            let id = [at(d, "id").clone()];
            db.run("delete from main.marks where item = ?", &id)?;
            db.run(
                if stays(d) {
                    "update main.items set gone = 1, visibility = 'private' where id = ?"
                } else {
                    "delete from main.items where id = ?"
                },
                &id,
            )?;
        }
        Ok(())
    })?;
    for d in items.iter().filter(|d| !stays(d)) {
        files::remove(ctx, &text(at(d, "id")));
    }
    Ok(())
}

// ---- each person's own marks

/// A person's own star or hidden mark, also on Bambuly's templates, whose ids are not in the store.
pub fn mark(ctx: &Ctx, who: &str, id: &Value, star: &Value, hide: &Value) -> Res<()> {
    with(ctx, One(who), |db| {
        db.run(
            "insert or ignore into main.marks (person, item) values (?, ?)",
            &[who.into(), id.clone()],
        )?;
        for (q, on) in [
            ("update main.marks set star = ? where person = ? and item = ?", star),
            ("update main.marks set hide = ? where person = ? and item = ?", hide),
        ] {
            if !on.is_null() {
                db.run(q, &[json!(i64::from(truthy(on))), who.into(), id.clone()])?;
            }
        }
        db.run(
            "delete from main.marks where person = ? and not star and not hide",
            &[who.into()],
        )
    })
}

pub fn marks(ctx: &Ctx, who: &str) -> Res {
    let rows = with(ctx, One(who), |db| {
        db.rows(
            "select item, star, hide from marks where person = ? order by item",
            &[who.into()],
        )
    })?;
    let of = |k: &str| -> Vec<&Value> {
        rows.iter()
            .filter(|r| truthy(at(r, k)))
            .map(|r| at(r, "item"))
            .collect()
    };
    Ok(json!({"star": of("star"), "hide": of("hide")}))
}

// ---- across people

/// The id now of a template that was saved under a name, before there were ids.
pub fn was(ctx: &Ctx, who: &str, old: &Value) -> Res {
    let r = with(ctx, Everyone, |db| {
        db.row(
            "select id from items where was = ?1 and (owner = ?2 or was_shared) order by owner = ?2 desc, made, id limit 1",
            &[old.clone(), who.into()],
        )
    })?;
    Ok(r.map_or(Value::Null, |r| at(&r, "id").clone()))
}

/// Someone's account is removed: what they shared passes to the heir under the maker's name, the rest goes.
fn leave(ctx: &Ctx, who: &str, heir: &str) -> Res<()> {
    if who.is_empty() || heir.is_empty() || who == heir {
        return no("say who takes over");
    }
    let both = [heir.into(), who.into()];
    let mine = with(ctx, Everyone, |db| {
        let mine = db.rows(
            "select id, kind, visibility, was_shared from items where owner = ? and visibility != 'shared' order by id",
            &both[1..],
        )?;
        db.run(
            "update main.items set owner = ? where owner = ? and visibility = 'shared'",
            &both,
        )?;
        db.run("delete from main.marks where person = ?", &both[1..])?;
        Ok(mine)
    })?;
    remove(ctx, &mine)?;
    // the remains of deleted shared templates
    with(ctx, Everyone, |db| {
        db.run("update main.items set owner = ? where owner = ?", &both)
    })
}

/// A small thing the library must remember about itself. With a value, it is set.
pub fn fact(ctx: &Ctx, what: &Value, value: &Value) -> Res {
    let r = with(ctx, Everyone, |db| {
        if !value.is_null() {
            db.run(
                "insert into facts (what, value) values (?, ?) on conflict (what) do update set value = excluded.value",
                &[what.clone(), value.clone()],
            )?;
        }
        db.row("select value from facts where what = ?", std::slice::from_ref(what))
    })?;
    Ok(r.map_or(Value::Null, |r| at(&r, "value").clone()))
}

/// The same person under a new account.
pub fn rename(ctx: &Ctx, old: &str, new: &str) -> Res<()> {
    let both = [new.into(), old.into()];
    with(ctx, Everyone, |db| {
        db.run("update main.items set owner = ? where owner = ?", &both)?;
        db.run("update main.items set maker = ? where maker = ?", &both)?;
        db.run(
            "insert or replace into main.marks (person, item, star, hide) select ?, item, star, hide from marks where person = ?",
            &both,
        )?;
        db.run("delete from main.marks where person = ?", &both[1..])
    })
}

/// Runs one function by its name. None when it is not one of these.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let name = name.strip_prefix("shelf.")?;
    let get_ = |k| at(a, k);
    let yes = |k| truthy(get_(k));
    let (who, id) = (or_text(get_("who")), get_("iid").as_str().unwrap_or(""));
    let done = |r: Res<()>| r.map(|()| Value::Null);
    Some(match name {
        "listing" => listing(ctx, &who),
        "get" => get(ctx, &who, id, yes("change")),
        "folder" => folder(ctx, &who, id, get_("version")).map(|d| json!(d)),
        "path" => path(ctx, &who, id).map(|p| json!(p)),
        "same" => same(ctx, &who, get_("sha")),
        "versions" => Ok(json!(if is_id(id) { files::versions(ctx, id) } else { vec![] })),
        "add" => add(ctx, &who, a),
        "renew" => renew(ctx, &who, id, a),
        "edit" => edit(ctx, &who, id, get_("new")),
        "share" => share(ctx, &who, id, yes("on"), yes("admin")),
        "delete" => done(delete(ctx, &who, id, yes("admin"))),
        "mark" => done(mark(ctx, &who, get_("iid"), get_("star"), get_("hide"))),
        "marks" => marks(ctx, &who),
        "was" => was(ctx, &who, get_("old")),
        "leave" => done(leave(ctx, &who, &or_text(get_("heir")))),
        "fact" => fact(ctx, get_("what"), get_("value")),
        "rename" => done(rename(ctx, &text(get_("old")), &text(get_("new")))),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever a query says, it sees and changes one person's things.
    #[test]
    fn people_are_kept_apart() {
        let config = std::env::temp_dir().join(format!("shelf-{}", uuid::Uuid::new_v4()));
        let ctx = Ctx {
            db: config.join("spools.db"),
            config: config.clone(),
            data: config.clone(),
            bambu: None,
        };
        let put = "insert into main.items (id, kind, owner, maker, name, made, changed, visibility) values (?, 'model', ?, ?, 'x', 1, 1, ?)";
        for (id, who, seen) in [("a", "ann", "private"), ("b", "ben", "private"), ("c", "ben", "shared")] {
            with(&ctx, One(who), |db| {
                db.run(put, &[id.into(), who.into(), who.into(), seen.into()])
            })
            .unwrap();
        }
        mark(&ctx, "ben", &"c".into(), &true.into(), &Value::Null).unwrap();
        let ids = with(&ctx, One("ann"), |db| db.rows("select id from items order by id", &[])).unwrap();
        assert_eq!(ids.iter().map(|r| text(at(r, "id"))).collect::<Vec<_>>(), ["a", "c"]);
        assert!(
            with(&ctx, One("ann"), |db| db.rows("select * from marks", &[]))
                .unwrap()
                .is_empty()
        );
        for sql in [
            "update main.items set name = 'x'",
            "delete from main.items where id = 'c'",
            "update main.items set owner = 'ben' where id = 'a'",
            "delete from main.marks",
            "insert into main.marks (person, item) values ('ben', 'x')",
        ] {
            let e = with(&ctx, One("ann"), |db| db.run(sql, &[])).unwrap_err();
            assert!(e.words().contains("someone else"), "{sql}: {e:?}");
        }
        assert_eq!(with(&ctx, One(""), |_| Ok(())), Err(sign_in()));
        std::fs::remove_dir_all(config).unwrap();
    }
}
