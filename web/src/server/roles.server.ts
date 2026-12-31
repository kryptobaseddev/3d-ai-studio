import { randomBytes } from "node:crypto";
import type { DatabaseSync } from "node:sqlite";
import { APIError } from "better-auth/api";
import { createAccessControl, type Role } from "better-auth/plugins/access";
import { RIGHTS, type Right } from "./rights";

/**
 * Roles, on Better Auth's access control. The roles an admin makes are in app_roles and are handed to Better Auth as it knows them, so changing one
 * changes what everyone who has it may do, from their next click on.
 *
 * What a person has is in Better Auth's own `role` field, which may name several: "admin", or a role's id with extras beside it, such as
 * "rk3f9a2c,can:credits". They may do whatever any of them allows. "user" allows nothing more than designing.
 */
type Extra = (typeof RIGHTS)[number];
const isRight = (r: string): r is Extra => (RIGHTS as readonly string[]).includes(r);
const access = createAccessControl({ bambuly: ["admin", ...RIGHTS] });
const role = (may: readonly Right[]) => access.newRole({ bambuly: [...may] }) as Role;

/** Better Auth looks roles up in this very object each time it checks one. */
export const roles: Record<string, Role> = { admin: role(["admin", ...RIGHTS]), user: role([]), ...Object.fromEntries(RIGHTS.map((r) => [`can:${r}`, role([r])])) };
const FIXED = new Set(Object.keys(roles));

const names = (held: string | null | undefined) => (held || "user").split(",");
export const mayOf = (held: string | null | undefined): Right[] =>
  (["admin", ...RIGHTS] as const).filter((r) => names(held).some((n) => Object.hasOwn(roles, n) && roles[n]!.authorize({ bambuly: [r] }).success));
/** The role someone has, and what they have on top of it. */
export const held = (h: string | null | undefined) => ({ role: names(h).find((n) => n === "admin" || !FIXED.has(n)) ?? null, extra: names(h).flatMap((n) => (n.startsWith("can:") && isRight(n.slice(4)) ? [n.slice(4) as Extra] : [])) });
export const holds = (id: string | null, extra: readonly Extra[]) => {
  if (id === "admin") return "admin";
  if (id && (FIXED.has(id) || !Object.hasOwn(roles, id))) throw new APIError("BAD_REQUEST", { message: "That role is gone. Choose another." });
  const has = id ? mayOf(id) : [];
  return [...(id ? [id] : []), ...RIGHTS.filter((r) => extra.includes(r) && !has.includes(r)).map((r) => `can:${r}`)].join(",") || "user";
};

export interface Made { id: string; name: string; may: Extra[] }
export const list = (db: DatabaseSync): Made[] =>
  (db.prepare("select id, name, may from app_roles order by at, id").all() as unknown as { id: string; name: string; may: string }[]).map((r) => ({ ...r, may: r.may.split(",").filter(isRight) }));
const load = (db: DatabaseSync) => {
  for (const k of Object.keys(roles)) if (!FIXED.has(k)) delete roles[k];
  for (const r of list(db)) roles[r.id] = role(r.may);
};

/** An older version knows no roles and reads three columns instead, so those always say the same. */
const OLD = ["prints", "chat", "credits"] as const;
export const columns = (h: string) => { const may = mayOf(h); return { prints: may.includes("prints"), chat: may.includes("chat"), credits: may.includes("credits") }; };
const write = (db: DatabaseSync, id: string, h: string) => {
  const c = columns(h);
  db.prepare(`update "user" set role=?, prints=?, chat=?, credits=? where id=?`).run(h, +c.prints, +c.chat, +c.credits, id);
};

const WITH: Extra[] = ["filament", "settings"];

const START: [string, Extra[]][] = [["Maker", ["prints", "filament", "settings", "share", "agents", "chat"]], ["Designer", ["share", "agents"]], ["Guest", []]];
const newId = () => `r${randomBytes(5).toString("hex")}`;

/** At each start, after the accounts' own tables are there. Changes nothing twice. */
export function prepareRoles(db: DatabaseSync) {
  db.exec("begin immediate");
  try {
    const first = !db.prepare("select 1 from sqlite_master where name='app_roles'").get();
    if (first) {
      db.exec("create table app_roles(id text primary key, name text not null, may text not null, at integer not null)");
      START.forEach(([name, may], i) => db.prepare("insert into app_roles(id, name, may, at) values(?,?,?,?)").run(newId(), name, may.join(","), i));
      db.prepare("insert into app_settings(name, value) select 'start', id from app_roles where name='Designer' on conflict(name) do nothing").run();
    }
    load(db);
    for (const u of db.prepare(`select id, role, prints, chat, credits from "user" where role is not 'admin'`).all() as unknown as ({ id: string; role: string | null } & Record<(typeof OLD)[number], number | null>)[]) {
      const now = mayOf(u.role), said = OLD.filter((k) => !!u[k]);
      // with an older version, the printers came with filament and saved settings, and everyone could share and connect agents
      if (first) write(db, u.id, fit(db, [...said, ...(u.prints ? WITH : []), "share", "agents"]));
      // one was used for a while, and an admin changed something there: that holds
      else if (OLD.some((k) => !!u[k] !== now.includes(k)))
        write(db, u.id, fit(db, [...said, ...(!u.prints ? [] : now.includes("prints") ? WITH.filter((r) => now.includes(r)) : WITH), ...(["share", "agents"] as const).filter((r) => now.includes(r))]));
    }
    db.exec("commit");
  } catch (e) { db.exec("rollback"); throw e; }
}

/** The role that allows exactly this, or each of them by itself. */
const fit = (db: DatabaseSync, may: readonly Extra[]) => list(db).find((r) => r.may.length === may.length && r.may.every((x) => may.includes(x)))?.id ?? holds(null, may);

/** What someone new begins with. */
export const start = (db: DatabaseSync) => { const id = (db.prepare("select value from app_settings where name='start'").get() as { value: string } | undefined)?.value; return id && Object.hasOwn(roles, id) && !FIXED.has(id) ? id : null; };
export const setStart = (db: DatabaseSync, id: string | null) => {
  if (id && (FIXED.has(id) || !Object.hasOwn(roles, id))) throw new APIError("BAD_REQUEST", { message: "That role is gone. Choose another." });
  db.prepare("insert into app_settings(name, value) values('start', ?) on conflict(name) do update set value=excluded.value").run(id ?? "");
};

const having = (db: DatabaseSync, id: string) => (db.prepare('select id, name, role from "user"').all() as unknown as { id: string; name: string; role: string | null }[]).filter((u) => names(u.role).includes(id));
export function save(db: DatabaseSync, r: { id?: string; name: string; may: Extra[] }): Made {
  const all = list(db), same = all.find((x) => x.name.toLowerCase() === r.name.toLowerCase());
  if (r.id && !all.some((x) => x.id === r.id)) throw new APIError("NOT_FOUND", { message: "That role is gone." });
  if (r.name.toLowerCase() === "admin" || (same && same.id !== r.id)) throw new APIError("BAD_REQUEST", { message: "There is already a role with that name." });
  if (!r.id && all.length >= 30) throw new APIError("BAD_REQUEST", { message: "That is enough roles. Change one you have." });
  const id = r.id ?? newId(), may = RIGHTS.filter((x) => r.may.includes(x));
  db.exec("begin immediate");
  try {
    db.prepare("insert into app_roles(id, name, may, at) values(?,?,?,?) on conflict(id) do update set name=excluded.name, may=excluded.may").run(id, r.name, may.join(","), Date.now());
    load(db);
    for (const u of having(db, id)) write(db, u.id, holds(id, held(u.role).extra));
    db.exec("commit");
  } catch (e) { db.exec("rollback"); load(db); throw e; }
  return { id, name: r.name, may };
}
export function drop(db: DatabaseSync, id: string) {
  const n = having(db, id).length;
  if (n) throw new APIError("BAD_REQUEST", { message: `${n === 1 ? "One person has" : `${n} people have`} this role. Give them another first.` });
  if (start(db) === id) throw new APIError("BAD_REQUEST", { message: "New people start with this role. Choose another for them first." });
  db.prepare("delete from app_roles where id=?").run(id);
  load(db);
}
