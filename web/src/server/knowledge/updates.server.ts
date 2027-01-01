import { Akb, bundleDigest, sqlite } from "@cleocode/akb-core";
import { whoIs } from "../auth.server";
import { engine, report } from "../engine.server";
import { refusal } from "../rights";
import { install, PACKAGE, schema, shared, toFiles } from "./pack";
import { knowledge, newer, type Pack, place, put, read, readable, system, take } from "./store.server";

/**
 * New knowledge without a new version of the app. docs/knowledge/pack.json on the main branch is what is published; no image is built for it.
 * It is data and never run. Before any of it counts it is tried in an empty store and the engine checks every rule and temperature; then it goes in
 * as a whole or not at all. Prints that are ready keep their settings. docs/UPDATES.md
 */
const FROM = () => process.env.STUDIO3D_KNOWLEDGE_URL ?? __BRAND__.knowledge;
const EVERY = 6 * 3600_000, MOST = 4 << 20;

interface State { auto: boolean; checked: number | null; problem: string | null; refused?: string }
const state = (): State => ({ auto: true, checked: null, problem: null, ...read<State>(place("state.json")) });
const set = (s: Partial<State>) => put(place("state.json"), { ...state(), ...s });

async function fetched(): Promise<Pack> {
  const r = await fetch(FROM(), { headers: { "user-agent": "update-check", accept: "application/json" }, signal: AbortSignal.timeout(20_000), cache: "no-store" });
  if (!r.ok || !r.body) throw new Error(`answer ${r.status}`);
  const parts: Uint8Array[] = [];
  let size = 0;
  for await (const b of r.body as unknown as AsyncIterable<Uint8Array>) { if ((size += b.length) > MOST) throw new Error("too big"); parts.push(b); }
  return JSON.parse(Buffer.concat(parts).toString("utf8")) as Pack;
}

/** Throws when anything in it isn't right. Nothing is kept. */
async function tried(p: Pack) {
  const { bambuly: _, ...bundle } = p;
  if (bundle.package?.name !== PACKAGE || !bundle.digest || bundle.digest !== bundleDigest(bundle)) throw new Error("it was changed on the way");
  const kb = await Akb.open(sqlite(":memory:"), { schema });
  try {
    await install(kb, bundle);
    const files = toFiles(await shared(kb, p.package.version));
    if (!files.materials.materials.length || !files.materials.uses.length || !files.guide.length || !files.lines.length) throw new Error("parts of it are missing");
    await engine("/private/knowledge/check", { for: "nobody", body: files, signal: AbortSignal.timeout(120_000) });
  } finally { await kb.close(); }
}

let busy: Promise<void> | undefined;
export const check = () => busy ??= look().finally(() => { busy = undefined; });
async function look() {
  const kb = await knowledge();
  let p: Pack;
  try { p = await fetched(); } catch (e) {
    set({ problem: "Couldn't look for new print knowledge. What is here still works." });
    return report("knowledge.unread", { error: (e as Error).name });
  }
  const v = String(p.package?.version ?? "");
  set({ checked: Date.now(), problem: null });
  // one that a later app will understand is left alone, and comes with that app
  if (!/^\d{4}(\.\d{1,3}){2,3}$/.test(v) || !readable(p) || !newer(v, system()?.version)) return;
  try {
    await tried(p);
    await take(kb, p);
    set({ refused: undefined });
    report("knowledge.updated", { version: v });
  } catch (e) {
    console.error(`print knowledge ${v} was left out:`, (e as Error).message);
    if (state().refused !== v) report("knowledge.refused", { version: v });
    set({ refused: v, problem: "The newest print knowledge didn't pass its check, so the one before stays." });
  }
}

let going = false;
/** From the app's start on: opens the store, brings the engine's files up to date, and looks for news every few hours. */
export function keepKnowledge() {
  if (going) return;
  going = true;
  const round = async () => { try { await knowledge(); if (state().auto && FROM()) await check(); } catch (e) { console.error(e); } };
  const again = (ms: number) => setTimeout(() => void round().finally(() => again(EVERY)), ms).unref();
  void knowledge().catch((e) => console.error(e));
  again(Number(process.env.STUDIO3D_KNOWLEDGE_WAIT ?? 60_000));
}

/** Settings, for admins: which knowledge is in use, look for newer, and whether to look by itself. */
export async function updates({ request }: { request: Request }): Promise<Response> {
  const who = await whoIs(request.headers);
  if (!who) return Response.json({ error: "sign in first" }, { status: 401 });
  if (!who.may.includes("admin")) return refusal("admin");
  if (request.method !== "GET") {
    if (request.headers.get("x-app") !== "1") return Response.json({ error: "not allowed" }, { status: 403 });
    const d = (await request.json().catch(() => ({}))) as { auto?: unknown; check?: unknown };
    if (typeof d.auto === "boolean") set({ auto: d.auto });
    if (d.check === true) await check();
  }
  await knowledge().catch(() => {});
  const s = system(), { auto, checked, problem } = state();
  return Response.json({ version: s?.version ?? null, at: s?.at ?? null, say: s?.say ?? null, auto, checked, problem });
}
