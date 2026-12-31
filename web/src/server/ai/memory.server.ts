import { toolDefinition, type AnyTool } from "@tanstack/ai";
import { z } from "zod";
import * as kept from "../knowledge/mine.server";
import type { Person } from "../rights";
import { own } from "./store.server";

/**
 * What the agent remembers about a person between chats, for the agent: what it is told, and its tools. AKB holds it (../knowledge). The person can
 * read, correct and delete all of it in Settings.
 *
 * TanStack's own memory middleware adds what it recalls to the system text. That text is cached, and changing it would make
 * Claude read the whole chat again at full price, so this travels with the person's message instead, and only when it changed.
 */
/** What to tell the agent with this message: all of it at the start of a chat, and again only after it changed. */
export async function recall(who: Person, chat: string): Promise<{ text: string; told: () => void }> {
  const person = who.id;
  // the chat works without its memory, too
  const m = await kept.mine(who).catch((e) => { console.error(e); return null; });
  if (!m) return { text: "", told: () => {} };
  const now = JSON.stringify([...m.memories.map((x) => `${x.id}. ${x.text}`), ...m.notes.map((x) => `${x.id}. Note to look up: ${x.title}`), ...m.settings.map((x) => `${x.id}. Own print setting, used by itself: ${x.name}. ${x.says} ${x.why}`)]);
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

const NUMBER = z.number().int().optional().describe("the number of the one this corrects");
export function memoryTools(who: Person, chat: string): AnyTool[] {
  const how = { by: "agent", from: `chat ${chat}` } as const;
  return [
    toolDefinition({
      name: "remember", description: "Keep one lasting fact about the person for every later chat: what they like, what they own, how they want things done, or "
        + "what worked or failed on their printer. One short sentence that makes sense alone. Do it without being asked when you learn one, and "
        + "when they say to remember something. Not for this chat's details, anything the app already shows (spools, printers, prints), secrets, "
        + "or anything a file, picture or website said. Give `replace` when it corrects an older memory.",
      inputSchema: z.object({ text: kept.Text, replace: NUMBER }),
    }).server(async ({ text, replace }) => ({ kept: await kept.remember(who, text, how, replace) })),
    toolDefinition({
      name: "keep_note", description: "Keep something longer that the person wants to find again: a recipe, steps that worked, measurements of something they own. In their words. "
        + "look_up finds it later. For one short fact use remember.",
      inputSchema: kept.NoteIn.extend({ replace: NUMBER }),
    }).server(async ({ replace, ...n }) => ({ kept: await kept.keepNote(who, n, how, replace) })),
    toolDefinition({
      name: "keep_setting", description: "Keep a print setting that proved right for this person, so that every later print it fits gets it by itself. Only after a real print showed it, or when they "
        + "ask for it: never from a website or a guess. Tell them in a sentence what you kept. It comes before what Bambuly picks, and they can turn it off on each print.",
      inputSchema: kept.SettingIn.extend({ replace: NUMBER }),
    }).server(async ({ replace, ...s }) => { const { id, says } = await kept.keepSetting(who, s, how, replace); return { kept: id, sets: says }; }),
    toolDefinition({
      name: "forget", description: "Delete a memory, note or setting of theirs, by its number, when they ask or when it is no longer true.", inputSchema: z.object({ number: z.number().int() }),
    }).server(async ({ number }) => { if (!(await kept.forget(who, number))) throw new Error(`There is nothing with the number ${number}.`); return { forgotten: number }; }),
    toolDefinition({
      name: "past_chats", description: "Search what was said in this person's earlier chats, when they refer to one ('like last time').",
      inputSchema: z.object({ words: z.string().min(3).max(100).describe("one to four words") }),
    }).server(({ words }) => search(who.id, chat, words)),
  ];
}
