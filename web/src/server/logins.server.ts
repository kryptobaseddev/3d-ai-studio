import type { DatabaseSync } from "node:sqlite";

/** What Better Auth doesn't keep about a login: the name its person gave it, and when it was last used, to the minute. */
export const prepareLogins = (db: DatabaseSync) => db.exec("create table if not exists logins(session text primary key, name text, seen integer)");

const EVERY = 60_000;
const wrote = new Map<string, number>();
export function seen(db: DatabaseSync, session: string) {
  const now = Date.now();
  if (now - (wrote.get(session) ?? 0) < EVERY) return;
  if (wrote.size > 5000) wrote.clear();
  wrote.set(session, now);
  db.prepare("insert into logins(session, seen) values(?,?) on conflict(session) do update set seen=excluded.seen").run(session, Math.round(now / 1000));
}
