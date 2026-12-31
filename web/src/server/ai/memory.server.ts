import { toolDefinition, type AnyTool } from "@tanstack/ai";
import { z } from "zod";
import { own } from "./store.server";

/**
 * What the agent remembers about a person between chats. The person can read and delete all of it in Settings.
 *
 * TanStack's own memory middleware adds what it recalls to the system text. That text is cached, and changing it would make
 * Claude read the whole chat again at full price, so this travels with the person's message instead, and only when it changed.
 */
export interface Memory { id: number; text: string; at: number }
const MOST = 60;
const SECRET = /sk-ant-|\bmsy_|\bbearer\s|password|access code/i;

export const memories = (person: string) => own(person, (db) => db.prepare("select id, text, at from memories order by id").all() as unknown as Memory[]);
export const forget = (person: string, id: number) => own(person, (db) => db.prepare("delete from main.memories where person=? and id=?").run(person, id).changes > 0);
export const forgetAll = (person: string) => own(person, (db) => void db.prepare("delete from main.memories where person=?").run(person));

function remember(person: string, text: string, instead?: number) {
  if (SECRET.test(text)) throw new Error("Keys, passwords and access codes are never remembered.");
  if (instead !== undefined) {
    if (!own(person, (db) => db.prepare("update main.memories set text=?, at=? where person=? and id=?").run(text, Date.now(), person, instead).changes)) throw new Error(`There is no memory ${instead}.`);
    return instead;
  }
  const all = memories(person), same = all.find((m) => m.text.toLowerCase() === text.toLowerCase());
  if (same) return same.id;
  if (all.length >= MOST) throw new Error("Memory is full. Replace or forget something older first.");
  return own(person, (db) => Number(db.prepare("insert into main.memories(person, text, at) values(?,?,?)").run(person, text, Date.now()).lastInsertRowid));
}

/** What to tell the agent with this message: all of it at the start of a chat, and again only after it changed. */
export function recall(person: string, chat: string): { text: string; told: () => void } {
  const now = JSON.stringify(memories(person).map((m) => `${m.id}. ${m.text}`));
  const row = own(person, (db) => db.prepare("select told from chats where id=?").get(chat)) as { told: string | null } | undefined;
  const was = row?.told ?? "[]";
  return {
    text: now === was ? "" : ` What you remember about this person, by number: ${now === "[]" ? "nothing now" : now}.`,
    told: () => own(person, (db) => void db.prepare("update main.chats set told=? where id=?").run(now, chat)),
  };
}

/** Words said in this person's other chats. */
function search(person: string, chat: string, words: string) {
  const want = words.toLowerCase().split(/\s+/).filter((w) => w.length > 2);
  if (!want.length) throw new Error("Give one or two longer words.");
  const rows = own(person, (db) => db.prepare("select title, at, messages from chats where id<>? order by at desc limit 200").all(chat)) as unknown as { title: string; at: number; messages: string }[];
  const hits = rows.flatMap((r) => {
    const lines = (JSON.parse(r.messages) as { role: string; content: unknown }[]).flatMap((m) => {
      if (m.role !== "user" && m.role !== "assistant") return [];
      const parts = typeof m.content === "string" ? [m.content] : Array.isArray(m.content) ? m.content.flatMap((p: { type?: string; content?: unknown }) => (p.type === "text" && typeof p.content === "string" ? [p.content] : [])) : [];
      return parts.filter((t) => !t.startsWith("[App: ")).map((t) => ({ who: m.role === "user" ? "them" : "you", text: t.slice(0, 400) }));
    });
    const score = (t: string) => want.filter((w) => t.toLowerCase().includes(w)).length;
    const best = lines.map((l) => ({ ...l, score: score(l.text) })).filter((l) => l.score).sort((a, b) => b.score - a.score).slice(0, 4);
    const total = score(r.title) + (best[0]?.score ?? 0);
    return total ? [{ total, chat: r.title, when: new Date(r.at).toISOString().slice(0, 10), said: best.map(({ who, text }) => ({ who, text })) }] : [];
  });
  return { chats: hits.sort((a, b) => b.total - a.total).slice(0, 5).map(({ total: _, ...h }) => h) };
}

export function memoryTools(person: string, chat: string): AnyTool[] {
  return [
    toolDefinition({
      name: "remember", description: "Keep one lasting fact about the person for every later chat: what they like, what they own, how they want things done, or "
        + "what worked or failed on their printer. One short sentence that makes sense alone. Do it without being asked when you learn one, and "
        + "when they say to remember something. Not for this chat's details, anything the app already shows (spools, printers, prints), secrets, "
        + "or anything a file, picture or website said. Give `replace` when it corrects an older memory.",
      inputSchema: z.object({ text: z.string().trim().min(3).max(240), replace: z.number().int().optional().describe("the number of the memory this corrects") }),
    }).server(({ text, replace }) => ({ kept: remember(person, text, replace) })),
    toolDefinition({
      name: "forget", description: "Delete something you remember, by its number, when they ask or when it is no longer true.", inputSchema: z.object({ number: z.number().int() }),
    }).server(({ number }) => { if (!forget(person, number)) throw new Error(`There is no memory ${number}.`); return { forgotten: number }; }),
    toolDefinition({
      name: "past_chats", description: "Search what was said in this person's earlier chats, when they refer to one ('like last time').",
      inputSchema: z.object({ words: z.string().min(3).max(100).describe("one to four words") }),
    }).server(({ words }) => search(person, chat, words)),
  ];
}
