import { chmodSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { ModelMessage } from "@tanstack/ai";
import { configDir } from "../env.server";
import { everyones, guard, mine } from "../rows.server";

/**
 * What was said in each chat. Only whole rounds are saved (Claude's turn with every tool answer), and nothing already
 * saved is edited: Claude refuses its own earlier thinking if the words before it changed. Models, pictures and cards
 * live in the engine.
 */
let db: DatabaseSync | undefined;
function open() {
  if (db) return db;
  const path = join(configDir(), "chats.db");
  db = new DatabaseSync(path);
  chmodSync(path, 0o600);
  db.exec("pragma secure_delete=on");       // what someone deletes is gone from the file, too
  db.exec(`create table if not exists chats(id text primary key, person text not null, title text not null, at integer not null,
    usd real not null default 0, messages text not null default '[]');
    create table if not exists memories(id integer primary key autoincrement, person text not null, text text not null, at integer not null)`);
  if (!(db.prepare("select 1 from pragma_table_info('chats') where name='told'").get())) db.exec("alter table chats add column told text");      // what it was last told it remembers
  if (!(db.prepare("select 1 from pragma_table_info('chats') where name='doing'").get())) db.exec("alter table chats add column doing text");      // the answer being written
  guard(db, { chats: "person", memories: "person" });
  return db;
}
/** Everything here is one person's. Nothing reads or changes chats and memories without saying whose. */
export const own = <T,>(person: string, work: (db: DatabaseSync) => T): T => mine(open(), person, () => work(open()));

export interface ChatRow { chat: string; title: string; at: number }

export const loadChat = (id: string, person: string) => own(person, (db) => {
  const r = db.prepare("select messages from chats where id=?").get(id) as { messages: string } | undefined;
  if (!r && everyones(db, () => db.prepare("select 1 from chats where id=?").get(id))) throw new Error("unknown chat");      // somebody else's
  return { known: !!r, messages: r ? (JSON.parse(r.messages) as ModelMessage[]) : [] };
});
/** Makes it when it is new. Somebody else's stays theirs, and counts as unknown. */
export const startChat = (id: string, person: string, title: string) => own(person, (db) => {
  db.prepare("insert into main.chats(id, person, title, at) values(?,?,?,?) on conflict(id) do nothing").run(id, person, title.slice(0, 60) || "New design", Date.now());
  if (!db.prepare("select 1 from chats where id=?").get(id)) throw new Error("unknown chat");
});
export const saveChat = (id: string, person: string, messages: readonly ModelMessage[]) =>
  own(person, (db) => void db.prepare("update main.chats set messages=?, at=? where id=?").run(JSON.stringify(messages), Date.now(), id));
/** An answer that is being written. It is only still there after the app stopped in the middle of one. */
export interface Doing { at: number; tries: number }
export const setDoing = (id: string, person: string, d: Doing | null) => own(person, (db) => void db.prepare("update main.chats set doing=? where id=?").run(d && JSON.stringify(d), id));
export const doing = (id: string, person: string): Doing | null => own(person, (db) => {
  const r = db.prepare("select doing from chats where id=?").get(id) as { doing: string | null } | undefined;
  return r?.doing ? (JSON.parse(r.doing) as Doing) : null;
});
/** `usd` is what older versions added up. It moves to the engine's list of costs once (costs.server.ts), and nothing adds to it now. */
export function costsToMove() {
  const db = open();
  if ((db.prepare("pragma user_version").get() as { user_version: number }).user_version > 0) return null;
  return everyones(db, () => db.prepare("select id, person, title, at, usd from chats where usd>0").all()) as unknown as { id: string; person: string; title: string; at: number; usd: number }[];
}
export const costsMoved = () => open().exec("pragma user_version=1");
/** Everything a removed person said, and what was remembered about them. */
export const forgetPerson = (person: string) => own(person, (db) => { for (const t of ["chats", "memories"]) db.prepare(`delete from main.${t} where person=?`).run(person); });
/** Another title. False when it isn't theirs, or nothing was said in it yet. */
export const nameChat = (id: string, person: string, title: string) =>
  own(person, (db) => !!db.prepare("select 1 from chats where id=?").get(id) && !!db.prepare("update main.chats set title=? where id=?").run(title, id).changes);
/** Newest first. Chats are never cleaned up by themselves, and this must not hide any: the page searches them. */
export const listChats = (person: string) =>
  own(person, (db) => db.prepare("select id as chat, title, at from chats order by at desc limit 1000").all() as unknown as ChatRow[]);
