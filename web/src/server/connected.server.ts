import type { DatabaseSync } from "node:sqlite";
import { z } from "zod";
import { browser } from "../lib/text";
import type { AgentRow, CheckLine, Connected, DeviceRow } from "../lib/connected";
import { accounts, endLogin, whoIs } from "./auth.server";
import { signInAt } from "./connect.server";
import { engine } from "./engine.server";
import type { Person } from "./rights";
import { mine as guarded } from "./rows.server";

/** Settings, Connections: everything that can use this app as this person. Agents are the engine's (harness/studio3d/app/auth.py), logins are Better Auth's.
 * A person sees and changes their own only. */
const Name = z.string().trim().min(1).max(40);
const Ask = z.discriminatedUnion("do", [
  z.object({ do: z.literal("name"), id: z.string().max(100), name: Name }),
  z.object({ do: z.literal("end"), id: z.string().max(100) }),
  z.object({ do: z.literal("check"), id: z.string().max(100) }),
]);

type EngineAgent = Omit<AgentRow, "until">;
const mine = async (who: Person) => (await engine<{ agents: EngineAgent[] }>("/api/account", { person: who })).agents;
const table = (db: DatabaseSync, name: string) => !!db.prepare("select 1 from sqlite_master where type='table' and name=?").get(name);
const time = (d: string | number | null | undefined) => (d == null ? null : new Date(d).getTime() / 1000);

/** Until when an agent that signed in can carry on without asking again. 0 when that is over, null for one with a key, which has no end. */
function until(db: DatabaseSync, who: Person, a: EngineAgent): number | null {
  if (!a.client) return null;
  if (!table(db, "oauthRefreshToken")) return 0;
  const r = db.prepare('select max("expiresAt") at from "oauthRefreshToken" where "clientId"=? and "userId"=? and revoked is null').get(a.client, who.id) as { at: string | null };
  const at = time(r.at) ?? 0;
  return at > Date.now() / 1000 ? at : 0;
}

function logins(db: DatabaseSync, who: Person & { session: string }): DeviceRow[] {
  db.exec("delete from logins where session not in (select id from session)");
  const rows = guarded(db, who.id, () => db.prepare(`select s.id, s."userAgent" ua, s."createdAt" made, s."updatedAt" changed, s."expiresAt" ends, s."ipAddress" ip, l.name, l.seen, exists(select 1 from devices d where d.session=s.id) told
    from session s left join logins l on l.session=s.id where s."userId"=?`).all(who.id)) as unknown as { id: string; ua: string | null; made: string; changed: string; ends: string; ip: string | null; name: string | null; seen: number | null; told: number }[];
  return rows.filter((r) => time(r.ends)! > Date.now() / 1000).map((r) => ({ id: r.id, name: r.name ?? browser(r.ua), what: browser(r.ua), made: time(r.made)!, seen: r.id === who.session ? Date.now() / 1000 : r.seen ?? time(r.changed)!, until: time(r.ends)!, ip: r.ip || null, here: r.id === who.session, told: !!r.told }));
}

const own = (u: URL) => ["localhost", "127.0.0.1", "[::1]"].includes(u.hostname);
/** Does the address agents use lead here? Asked without a key, so the right answer is a refusal, in our words. */
async function address(): Promise<CheckLine | null> {
  const at = signInAt();
  if (!at || own(new URL(at))) return null;
  const host = new URL(at).host;
  try {
    const r = await fetch(at, { method: "POST", body: "{}", redirect: "manual", signal: AbortSignal.timeout(8000) });
    const ours = r.status === 401 && (await r.text()).includes("agent key");
    return ours ? { is: "good", says: `${host} leads to this app` } : { is: "bad", says: `${host} answers, but something in front of this app stops it (${r.status}). Look at the proxy's settings.` };
  } catch { return { is: "unsure", says: `${host} couldn't be tried from here. Some home networks don't allow that.` }; }
}

const day = (s: number) => new Date(s * 1000).toLocaleDateString("en-US", { month: "long", day: "numeric" });
async function check(db: DatabaseSync, who: Person, id: string): Promise<CheckLine[]> {
  const a = (await mine(who)).find((x) => x.id === id);
  if (!a) throw new Error("That agent was already removed.");
  const ends = until(db, who, a);
  const [way, got] = await Promise.all([address(), engine<{ tools: number; all: number }>("/api/account/agent/check", { person: who, body: { id } }).catch((e: Error) => e)]);
  const lines: (CheckLine | null)[] = [way,
    ends === null ? { is: "good", says: "Its key is valid" } : ends ? { is: "good", says: `Signed in until ${day(ends)}, longer each time it is used` } : { is: "bad", says: "Its sign-in has ended. Connect it again in that app." },
    got instanceof Error ? { is: "bad", says: got.message } : { is: "good", says: `${got.tools} tools ready, and ${got.all - got.tools} more it can look up` },
    !a.seen ? { is: "unsure", says: "It has never connected. Check that its address and key were pasted whole." } : !a.used ? { is: "unsure", says: "It has connected, but never used a tool" }
      : a.last && !a.last.ok ? { is: "unsure", says: `Its last call, ${a.last.tool}, was refused or failed` } : { is: "good", says: `Its last call${a.last ? `, ${a.last.tool},` : ""} worked` }];
  return lines.filter((l) => l !== null);
}

export async function connected({ request }: { request: Request }) {
  if (request.method !== "GET" && request.headers.get("x-app") !== "1") return Response.json({ error: "not allowed" }, { status: 403 });
  const who = await whoIs(request.headers);
  if (!who) return Response.json({ error: "sign in first" }, { status: 401 });
  const db = await accounts();
  try {
    if (request.method === "GET") return Response.json({ agents: (await mine(who)).map((a) => ({ ...a, until: until(db, who, a) })), devices: logins(db, who) } satisfies Connected);
    const asked = Ask.safeParse(await request.json().catch(() => null));
    if (!asked.success) return Response.json({ error: "bad request" }, { status: 400 });
    const d = asked.data;
    if (d.do === "check") return Response.json({ lines: await check(db, who, d.id) });
    const row = db.prepare('select id, token from session where id=? and "userId"=?').get(d.id, who.id) as { id: string; token: string } | undefined;
    if (!row) return Response.json({ error: "That one is already signed out." }, { status: 400 });
    if (d.do === "name") db.prepare("insert into logins(session, name) values(?,?) on conflict(session) do update set name=excluded.name").run(row.id, d.name);
    else await endLogin(request.headers, row.token);
    return Response.json({ ok: true });
  } catch (e) { return Response.json({ error: (e as Error).message }, { status: 400 }); }
}
