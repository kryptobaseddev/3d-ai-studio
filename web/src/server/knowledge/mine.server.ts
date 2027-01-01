import { timingSafeEqual } from "node:crypto";
import type { Akb } from "@cleocode/akb-core";
import { z } from "zod";
import { own } from "../ai/store.server";
import { whoHas } from "../auth.server";
import { engine } from "../engine.server";
import { engineSecret } from "../env.server";
import type { Person } from "../rights";
import { APP } from "./pack";
import { actor, every, knowledge, type Rule, space, writeOwn } from "./store.server";

/** What one person and their agents keep: short memories, longer notes, and print settings of their own. They can read, correct and delete all of it in Settings. */
export interface Memory { id: number; text: string; at: number }
export interface Note { id: number; title: string; text: string; at: number }
export interface Setting { id: number; name: string; says: string; why: string; at: number }
export interface Mine { memories: Memory[]; notes: Note[]; settings: Setting[] }

const MOST = { memory: 60, note: 100, print_rule: 40 }, KEY = { memory: "memory", note: "note", print_rule: "setting" } as const;
type Kind = keyof typeof KEY;
const SECRET = /sk-ant-|\bmsy_|\bbearer\s|password|access code/i;
export type By = { by: "human" } | { by: "agent"; from: string };

export const Text = z.string().trim().min(3).max(240);
export const NoteIn = z.object({ title: z.string().trim().min(2).max(80), text: z.string().trim().min(3).max(4000) });
const Values = z.record(z.string(), z.union([z.string(), z.number(), z.boolean()]));
export const SettingIn = z.object({
  name: z.string().trim().min(2).max(80).describe("a few words to know it by, such as: SUNLU PETG, cooler"),
  when: z.object({
    filament: z.string().trim().min(2).max(60).optional().describe("words in the filament's name, such as SUNLU PETG"),
    material: z.array(z.string()).optional().describe("such as PETG"), printer: z.array(z.string()).optional().describe("such as H3C"),
    goal: z.array(z.enum(["everyday", "strong", "pretty", "fast"])).optional(),
  }).describe("when to use it. Everything given must fit"),
  set: z.object({ process: Values.optional(), filament: Values.optional() }).describe("Bambu Studio's names and values, such as {\"filament\": {\"nozzle_temperature\": 235}}"),
  why: z.string().trim().min(3).max(240).describe("what showed that it works for them"),
});

// ---- the memories table of older versions (chats.db)
//
// It stays as a second copy, so that a version from before AKB still knows the person after going back. What such a version changed or deleted
// is taken over here once in each run. It also gives every entry its number: one series for all three kinds, and none is used twice.

const number = (person: string) => own(person, (db) => {
  const id = Number(db.prepare("insert into main.memories(person, text, at) values(?, '', 0)").run(person).lastInsertRowid);
  db.prepare("delete from main.memories where person=? and id=?").run(person, id);
  return id;
});
const copy = (person: string, id: number, text: string) => own(person, (db) => void db.prepare("insert into main.memories(id, person, text, at) values(?,?,?,?) on conflict(id) do update set text=excluded.text, at=excluded.at").run(id, person, text, Date.now()));
const uncopy = (person: string, id: number) => own(person, (db) => void db.prepare("delete from main.memories where person=? and id=?").run(person, id));

const same = new Map<string, Promise<void>>();
function caughtUp(kb: Akb, who: Person) {
  let p = same.get(who.id);
  if (!p) same.set(who.id, p = catchUp(kb, who).catch((e) => { same.delete(who.id); throw e; }));
  return p;
}
async function catchUp(kb: Akb, who: Person) {
  const old = own(who.id, (db) => db.prepare("select id, text from memories order by id").all()) as unknown as { id: number; text: string }[];
  const now = await every<{ text: string }>(kb, who.id, "memory");
  for (const o of old) {
    const n = now.find((x) => x.id === o.id);
    if (n?.data.text !== o.text) await submit(kb, who.id, "memory", o.id, "Memory", { text: o.text }, n?.rev, { by: "agent", from: "an earlier version" });
  }
  for (const n of now) if (!old.some((o) => o.id === n.id)) await erase(kb, who.id, "memory", n.id);
  if (old.length || now.length) await writeOwn(kb, who.id, who.home);
}

// ---- reading and changing

async function store(who: Person) {
  const kb = await knowledge();
  await caughtUp(kb, who);
  return kb;
}

/** AKB takes nothing that looks like a version in a title. The words themselves are in the entry. */
const plain = (s: string) => s.replace(/(\d)\.(?=\d)/g, "$1 ").replace(/\bv(?=\d)/gi, "") || "Note";
const submit = (kb: Akb, person: string, kind: Kind, id: number, title: string, data: object, rev: number | undefined, how: By) => {
  const at = { space: space(person), key: `${KEY[kind]}.${id}` };
  return kb.submit(actor(person, how.by), {
    reason: how.by === "human" ? "said so in Settings" : "learned", evidence: [how.by === "human" ? { type: "human", ref: "settings" } : { type: "conversation", ref: how.from }],
    ops: [(rev === undefined ? { op: "create", ...at, kind, title, data } : { op: "update", ...at, base: rev, set: { title, data } }) as never],
  });
};
/** Gone for good, with its history. */
const erase = (kb: Akb, person: string, kind: Kind, id: number) => kb.forget({ ...APP, spaces: [space(person)] }, space(person), `${KEY[kind]}.${id}`);

async function save(who: Person, kind: Kind, title: string, data: Record<string, unknown>, how: By, instead?: number): Promise<number> {
  if (SECRET.test(JSON.stringify(data))) throw new Error("Keys, passwords and access codes are never remembered.");
  const kb = await store(who), all = await every<Record<string, unknown>>(kb, who.id, kind), was = all.find((x) => x.id === instead);
  if (instead !== undefined && !was) throw new Error(`There is no ${KEY[kind]} ${instead}.`);
  const twin = kind === "memory" && all.find((x) => x.id !== instead && String(x.data.text).toLowerCase() === String(data.text).toLowerCase());
  if (twin) return twin.id;
  if (!was && all.length >= MOST[kind]) throw new Error(`There is no room for another ${KEY[kind]}. Replace or forget an older one first.`);
  const id = was?.id ?? number(who.id);
  // the copy first: what isn't in it counts as deleted at the next start
  if (kind === "memory") copy(who.id, id, String(data.text));
  await submit(kb, who.id, kind, id, plain(title), data, was?.rev, how).catch((e) => { if (kind === "memory") { if (was) copy(who.id, id, String(was.data.text)); else uncopy(who.id, id); } throw e; });
  await writeOwn(kb, who.id, who.home);
  return id;
}

export const remember = (who: Person, text: string, how: By, instead?: number) => save(who, "memory", "Memory", { text }, how, instead);
export const keepNote = (who: Person, n: z.infer<typeof NoteIn>, how: By, instead?: number) => save(who, "note", n.title, { name: n.title, body: n.text }, how, instead);
/** A print setting of their own. The engine says whether it is allowed everywhere it would apply. */
export async function keepSetting(who: Person, s: z.infer<typeof SettingIn>, how: By, instead?: number) {
  const up = (x?: string[]) => (x?.length ? x.map((v) => v.toUpperCase()) : undefined), w = s.when;
  const when = Object.fromEntries(Object.entries({ material: up(w.material), printer: up(w.printer), goal: w.goal?.length ? w.goal : undefined, brand: w.filament && { has: w.filament.toLowerCase() } }).filter(([, v]) => v !== undefined));
  if (!Object.keys(when).length) throw new Error("Say when to use it: for which filament, material, printer or goal.");
  const { says, material } = await engine<{ says: string[]; material: string[] | null }>("/private/knowledge/rule", { for: who, body: { when, set: s.set } });
  const rule: Rule = { when: { ...when, ...(material && { material }) }, set: s.set, leave: Object.values(s.set).flatMap((d) => Object.keys(d)), name: s.name, say: `${says.join(", ")}.`, why: s.why };
  return { id: await save(who, "print_rule", s.name, rule as unknown as Record<string, unknown>, how, instead), says };
}

export async function mine(who: Person): Promise<Mine> {
  const kb = await store(who);
  const [m, n, s] = await Promise.all([every<{ text: string }>(kb, who.id, "memory"), every<{ name: string; body: string }>(kb, who.id, "note"), every<Rule>(kb, who.id, "print_rule")]);
  return { memories: m.map((x) => ({ id: x.id, text: x.data.text, at: x.at })), notes: n.map((x) => ({ id: x.id, title: x.data.name, text: x.data.body, at: x.at })),
    settings: s.map((x) => ({ id: x.id, name: x.data.name, says: x.data.say ?? "", why: x.data.why ?? "", at: x.at })) };
}

export async function forget(who: Person, id: number): Promise<boolean> {
  const kb = await store(who);
  for (const kind of Object.keys(KEY) as Kind[]) if ((await every(kb, who.id, kind)).some((x) => x.id === id)) {
    if (kind === "memory") uncopy(who.id, id);
    await erase(kb, who.id, kind, id);
    await writeOwn(kb, who.id, who.home);
    return true;
  }
  return false;
}
export async function forgetAll(who: Person) {
  const kb = await store(who);
  await kb.forget({ ...APP, spaces: [space(who.id)] }, space(who.id));
  own(who.id, (db) => void db.prepare("delete from main.memories where person=?").run(who.id));
  await writeOwn(kb, who.id, who.home);
}

/** Their own knowledge that fits a question, best first. */
export async function search(who: Person, question: string, limit = 5): Promise<object[]> {
  const kb = await store(who), a = actor(who.id, "agent"), here = { spaces: [space(who.id)] };
  const hits = await kb.search(a, question.slice(0, 500), { ...here, limit });
  const got = await Promise.all(hits.map(async (h) => ({ id: Number(h.key.split(".")[1]), kind: KEY[h.kind as Kind], d: (await kb.get(a, h.key, here))?.data as Record<string, unknown> | undefined })));
  return got.flatMap(({ id, kind, d }) => (d ? [{ id, kind, ...(kind === "memory" ? { text: d.text } : kind === "note" ? { title: d.name, text: d.body } : { name: d.name, when: d.when, set: d.set, why: d.why }) }] : []));
}

// ---- for agents outside the app, whose tools run in the engine (rust/app/src/features/knowledge.rs)

const Ask = z.discriminatedUnion("do", [
  z.object({ do: z.literal("list"), question: z.string().optional() }),
  z.object({ do: z.literal("remember"), text: Text, replace: z.number().int().optional() }),
  z.object({ do: z.literal("note"), ...NoteIn.shape, replace: z.number().int().optional() }),
  z.object({ do: z.literal("setting"), ...SettingIn.shape, replace: z.number().int().optional() }),
  z.object({ do: z.literal("forget"), number: z.number().int() }),
]);
const right = (given: string) => { const a = Buffer.from(given), b = Buffer.from(engineSecret()); return b.length > 0 && a.length === b.length && timingSafeEqual(a, b); };

/** Only the engine can call this. It has checked the agent's key and says whose it is. */
export async function forEngine({ request }: { request: Request }): Promise<Response> {
  if (!right(request.headers.get("x-engine-secret") ?? "")) return Response.json({ error: "not allowed" }, { status: 403 });
  try {
    const { user, agent, ...rest } = (await request.json()) as { user: string; agent: string };
    const who = await whoHas(user);
    if (!who) throw new Error("that person has no account");
    const a = Ask.parse(rest), how: By = { by: "agent", from: agent.slice(0, 60) || "an agent" };
    if (a.do === "list") return Response.json(a.question ? { found: await search(who, a.question) } : await mine(who));
    if (a.do === "remember") return Response.json({ kept: await remember(who, a.text, how, a.replace) });
    if (a.do === "note") return Response.json({ kept: await keepNote(who, a, how, a.replace) });
    if (a.do === "setting") { const { id, says } = await keepSetting(who, a, how, a.replace); return Response.json({ kept: id, sets: says }); }
    if (!(await forget(who, a.number))) throw new Error(`There is nothing with the number ${a.number}.`);
    return Response.json({ forgotten: a.number });
  } catch (e) { return Response.json({ error: e instanceof z.ZodError ? z.prettifyError(e) : (e as Error).message }, { status: 400 }); }
}
