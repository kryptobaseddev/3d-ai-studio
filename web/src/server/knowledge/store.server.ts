import { chmodSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { type Actor, Akb, type Bundle, sqlite } from "@cleocode/akb-core";
import { accounts } from "../auth.server";
import { configDir } from "../env.server";
import { APP, FORMAT, install, schema, shared, toFiles } from "./pack";

/**
 * All of Bambuly's knowledge and memory, in one AKB store (knowledge.db): what ships, in `main` and locked, and what each person and
 * their agent keep, in `user:<their id>`. The second is read first and wins. Nothing of a person's ever goes in `main`: AKB would refuse
 * the next version if the two clashed there. docs/KNOW.md
 *
 * The print engine never opens the store. What it needs is written down for it as JSON: knowledge/system.json, and
 * knowledge/people/<home>.json for each person's own print settings.
 */
export const space = (person: string) => `user:${person}`;
/** Acts for one person: it can't see anyone else's. */
export const actor = (person: string, by: "human" | "agent" | "system"): Actor => {
  if (!person) throw new Error("say whose knowledge");
  return { id: by === "human" ? person : by === "agent" ? "agent" : APP.id, kind: by, audience: "internal", spaces: [space(person), "main"] };
};

let open: Promise<Akb> | undefined;
export const knowledge = () => open ??= start().catch((e) => { open = undefined; throw e; });

export const place = (...p: string[]) => join(configDir(), "knowledge", ...p);
/** Whole or not at all, as the engine may read it at any moment. */
export function put(path: string, d: unknown) {
  writeFileSync(`${path}.new`, JSON.stringify(d), { mode: 0o600 });
  renameSync(`${path}.new`, path);
}
export const read = <T,>(path: string): T | null => { try { return JSON.parse(readFileSync(path, "utf8")) as T; } catch { return null; } };

export type Pack = Bundle & { bambuly?: { format?: number } };
export interface System { version: string; at: number; say: string | null }
export const system = () => read<System>(place("system.json"));
export const readable = (p: Pack) => p.bambuly?.format === FORMAT;
export const newer = (a: string, b: string | undefined) => {
  const [x, y] = [a, b ?? "0"].map((v) => v.split(".").map(Number)) as [number[], number[]];
  for (let i = 0; i < 4; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
};

/** The knowledge this version of the app came with. */
const shipped = () => read<Pack>(process.env.STUDIO3D_KNOWLEDGE_PACK ?? join(process.cwd(), "..", "docs", "knowledge", "pack.json"));

async function start() {
  mkdirSync(place("people"), { recursive: true, mode: 0o700 });
  const file = join(configDir(), "knowledge.db"), kb = await Akb.open(sqlite(file), { schema, migrate: true });
  chmodSync(file, 0o600);
  const has = await version(kb), ours = shipped();
  // a newer app brings newer knowledge along; one that was put in from outside is never put back
  if (ours && readable(ours) && newer(ours.package.version, has)) await take(kb, ours);
  else if (has && system()?.version !== has) await write(kb, has, null);
  await tidy(kb);
  return kb;
}

const version = async (kb: Akb) => ((await kb.get(APP, "about.version"))?.data as { version?: string } | undefined)?.version;

export async function take(kb: Akb, p: Pack) {
  const { bambuly: _, ...bundle } = p;
  await install(kb, bundle);
  await write(kb, p.package.version, p.package.description ?? null);
}
const write = async (kb: Akb, v: string, say: string | null) => put(place("system.json"), { version: v, at: Date.now(), say, files: toFiles(await shared(kb, v)) });

/** People who are gone, also those an older version of the app removed, leave nothing behind. */
async function tidy(kb: Akb) {
  const there = (await accounts()).prepare('select id, home from "user"').all() as { id: string; home: string }[];
  if (!there.length) return;
  for (const f of readdirSync(place("people")).filter((n) => n.endsWith(".json"))) {
    const person = read<{ person: string }>(place("people", f))?.person, u = there.find((x) => x.id === person);
    if (person && !u) await erase(kb, person, f.slice(0, -5));
  }
  for (const u of there) await writeOwn(kb, u.id, u.home);
}
async function erase(kb: Akb, person: string, home: string) {
  await kb.forget({ ...APP, spaces: [space(person)] }, space(person));
  rmSync(place("people", `${home}.json`), { force: true });
}

export interface Rule { when: Record<string, unknown>; set: Record<string, Record<string, unknown>>; name: string; say?: string; why?: string; leave?: string[] }
export async function every<T>(kb: Akb, person: string, kind: string) {
  const who = actor(person, "system"), mine = { spaces: [space(person)] };
  const rows = await kb.list(who, { ...mine, kind, limit: 200 });
  const got = await Promise.all(rows.map((r) => kb.get(who, r.key, mine)));
  return got.flatMap((e) => (e ? [{ id: Number(e.key.split(".")[1]), at: Date.parse(e.verified_at), rev: e.rev, title: e.title, data: e.data as unknown as T }] : [])).sort((a, z) => a.id - z.id);
}
/** A person's own print settings, for the engine. The newest comes first, and the first about a setting wins. The file also says who has anything here. */
export async function writeOwn(kb: Akb, person: string, home: string) {
  const file = place("people", `${home}.json`);
  if (!(await kb.list(actor(person, "system"), { spaces: [space(person)], limit: 1 })).length) return rmSync(file, { force: true });
  const rules = (await every<Rule>(kb, person, "print_rule")).reverse().map((r) => ({ id: `own-${r.id}`, sure: "high", say: "", why: "", ...r.data, sources: [] }));
  put(file, { person, rules });
}

/** Everything about a person who was removed. */
export const forgetKnowledge = async (person: string, home: string) => erase(await knowledge(), person, home);
