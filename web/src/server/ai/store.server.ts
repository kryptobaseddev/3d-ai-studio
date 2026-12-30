import { chmodSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { ModelMessage } from "@tanstack/ai";
import { configDir } from "../env.server";

/**
 * What was said in each chat. Only whole rounds are saved (Claude's turn with every tool answer), and nothing already
 * saved is edited: Claude refuses its own earlier thinking if the words before it changed. Models, pictures and cards
 * live in the Python engine.
 */
let db: DatabaseSync | undefined;
function open() {
  if (db) return db;
  const path = join(configDir(), "chats.db");
  db = new DatabaseSync(path);
  chmodSync(path, 0o600);
  db.exec(`create table if not exists chats(id text primary key, person text not null, title text not null, at integer not null,
    usd real not null default 0, messages text not null default '[]');
    create table if not exists memories(id integer primary key autoincrement, person text not null, text text not null, at integer not null)`);
  if (!(db.prepare("select 1 from pragma_table_info('chats') where name='told'").get())) db.exec("alter table chats add column told text");      // what it was last told it remembers
  if (!(db.prepare("select 1 from pragma_table_info('chats') where name='doing'").get())) db.exec("alter table chats add column doing text");      // the answer being written
  return db;
}
export const chatsDb = open;

export interface ChatRow { chat: string; title: string; at: number; usd: number }

export const loadChat = (id: string, person: string) => {
  const r = open().prepare("select messages, person, usd from chats where id=?").get(id) as { messages: string; person: string; usd: number } | undefined;
  if (r && r.person !== person) throw new Error("unknown chat");
  return { known: !!r, usd: r?.usd ?? 0, messages: r ? (JSON.parse(r.messages) as ModelMessage[]) : [] };
};
export const startChat = (id: string, person: string, title: string) =>
  void open().prepare("insert into chats(id, person, title, at) values(?,?,?,?) on conflict(id) do nothing").run(id, person, title.slice(0, 60) || "New design", Date.now());
export const saveChat = (id: string, messages: readonly ModelMessage[]) =>
  void open().prepare("update chats set messages=?, at=? where id=?").run(JSON.stringify(messages), Date.now(), id);
/** An answer that is being written. It is only still there after the app stopped in the middle of one. */
export interface Doing { at: number; tries: number }
export const setDoing = (id: string, d: Doing | null) => void open().prepare("update chats set doing=? where id=?").run(d && JSON.stringify(d), id);
export const doing = (id: string): Doing | null => {
  const r = open().prepare("select doing from chats where id=?").get(id) as { doing: string | null } | undefined;
  return r?.doing ? (JSON.parse(r.doing) as Doing) : null;
};
export const addCost = (id: string, usd: number) => void open().prepare("update chats set usd=usd+? where id=?").run(usd, id);
/** Everything a removed person said, and what was remembered about them. */
export const forgetPerson = (person: string) => { for (const t of ["chats", "memories"]) open().prepare(`delete from ${t} where person=?`).run(person); };
export const listChats = (person: string) =>
  open().prepare("select id as chat, title, at, usd from chats where person=? order by at desc limit 60").all(person) as unknown as ChatRow[];
