import { engineSecret, engineUrl, secure } from "./env.server";
import type { Person } from "./rights";

type Whose =
  /** The signed-in person who pressed the button. Needed for everything a person can do. */
  | { person: Person; for?: undefined }
  /** A private route working in this person's folder, for the chat. It gives none of the powers above. */
  | { for: Person; person?: undefined }
  /** A private route that touches nobody's things. */
  | { for: "nobody"; person?: undefined };
type Call = Whose & { method?: string; body?: unknown; signal?: AbortSignal };

/** Who it is for, whose folder, and what they may do. The engine refuses a call without a folder. */
const desk = (p: Person) => ({ "X-User": p.id, "X-Name": encodeURIComponent(p.name), "X-Home": p.home, "X-May": p.may.join(",") });
const headers = (c: Whose): Record<string, string> => ({ "X-Engine-Secret": engineSecret(), ...(c.person ? { "X-Person": c.person.id, ...desk(c.person) }
  : { "X-Private": "1", ...(c.for === "nobody" ? { "X-Home": "nobody" } : desk(c.for)) }) });

/**
 * Ask the Python engine for something. With `person`, it acts for them and can use every normal route.
 * With `for`, only the engine's private routes answer: the chat's tools and saved keys. Those can never approve
 * a print or spend money, so never pass `person` from code that a model steers.
 */
export async function engine<T>(path: string, c: Call): Promise<T> {
  const r = await ask(path, c);
  const d = (await r.json().catch(() => ({}))) as T & { error?: string };
  if (!r.ok) throw new Error(d.error ?? "The engine did not answer.");
  return d;
}

/** The same, with the answer as it comes: a picture, or a tool's news line by line. */
export async function engineRaw(path: string, c: Call): Promise<Response> {
  const r = await ask(path, c);
  if (!r.ok) throw new Error(((await r.json().catch(() => ({}))) as { error?: string }).error ?? "The engine did not answer.");
  return r;
}
const ask = (path: string, c: Call) => fetch(engineUrl() + path, { method: c.method ?? (c.body === undefined ? "GET" : "POST"), signal: c.signal, headers: headers(c), body: c.body === undefined ? undefined : JSON.stringify(c.body) });

/** Pass a stream on. When the browser leaves, or the engine stops, it just ends: neither may bring the server down. */
function relay(from: ReadableStream<Uint8Array>) {
  const r = from.getReader();
  return new ReadableStream<Uint8Array>({
    async pull(c) {
      try { const { done, value } = await r.read(); if (done) c.close(); else c.enqueue(value); }
      catch { try { c.close(); } catch { /* already closed */ } }
    },
    cancel: () => r.cancel().catch(() => {}),
  });
}

const PASS = ["content-type", "content-length", "content-disposition", "cache-control"];
/** Hand a browser's request to the engine and stream the answer back. */
export async function forward(request: Request, person: Person): Promise<Response> {
  const u = new URL(request.url);
  const h: Record<string, string> = { ...headers({ person }), "X-Forwarded-Host": request.headers.get("host") ?? "" };
  const name = request.headers.get("x-file-name");
  if (name) h["X-File-Name"] = name;
  const change = !["GET", "HEAD"].includes(request.method);
  // the engine reads a body by its length
  const size = request.headers.get("content-length");
  if (change && !size) return Response.json({ error: "bad request" }, { status: 411 });
  if (size) h["Content-Length"] = size;
  let r: Response;
  try {
    r = await fetch(engineUrl() + u.pathname + u.search, { method: request.method, headers: h, signal: request.signal, body: change ? request.body : undefined, duplex: "half" } as RequestInit);
  } catch (e) {
    if (request.signal.aborted || (e as Error).name === "AbortError") return new Response(null, { status: 499 });
    console.error(e);
    return Response.json({ error: "The app is still starting. Try again in a moment." }, { status: 503 });
  }
  return new Response(r.body && relay(r.body), { status: r.status, headers: Object.fromEntries(PASS.flatMap((k) => { const v = r.headers.get(k); return v ? [[k, v]] : []; })) });
}

/** The address agents reached us at, for links to files. STUDIO3D_URL wins, since a proxy may hide the real one. */
const appUrl = (r: Request) => (process.env.STUDIO3D_URL || `${secure() ? "https" : "http"}://${r.headers.get("host")}`).replace(/\/+$/, "");
const FOR_MCP = ["authorization", "mcp-protocol-version", "mcp-method", "mcp-name"];

const badKey = () => Response.json({ error: "a valid agent key is needed" }, { status: 401, headers: { "www-authenticate": "Bearer" } });

/** Agents outside the app. Their key opens this one address, as the person it belongs to. */
export async function agents(request: Request, whoOwns: (home: string) => Promise<Person | null>): Promise<Response> {
  const key = /^Bearer (\S{1,200})$/.exec(request.headers.get("authorization") ?? "")?.[1];
  if (!key) return badKey();
  const { home } = await engine<{ home: string | null }>("/private/agent-owner", { for: "nobody", body: { key } });
  const owner = home && (await whoOwns(home));
  if (!owner) return badKey();
  const body = request.method === "POST" ? await request.arrayBuffer() : undefined;
  if (body && body.byteLength > 24 * 1024 * 1024) return Response.json({ error: "too big" }, { status: 413 });
  const h: Record<string, string> = { "X-Engine-Secret": engineSecret(), ...desk(owner), "X-App-Url": appUrl(request) };
  for (const k of FOR_MCP) { const v = request.headers.get(k); if (v) h[k] = v; }
  const r = await fetch(`${engineUrl()}/mcp${new URL(request.url).searchParams.get("tools") === "all" ? "?tools=all" : ""}`, { method: request.method, body, headers: h });
  return new Response(r.status === 202 ? null : r.body, { status: r.status, headers: { "content-type": "application/json", ...(r.status === 401 && { "www-authenticate": "Bearer" }) } });
}

/** One file an agent sends or fetches, at an address a tool gave it. Hard to guess, and gone within the hour. */
export async function agentFile(request: Request): Promise<Response> {
  const send = !["GET", "HEAD"].includes(request.method);
  const size = request.headers.get("content-length");
  if (send && !size) return Response.json({ error: "send the file with its length" }, { status: 411 });
  const r = await fetch(engineUrl() + new URL(request.url).pathname, { method: request.method, headers: { "X-Engine-Secret": engineSecret(), ...(size && { "Content-Length": size }) }, body: send ? request.body : undefined, duplex: "half" } as RequestInit);
  return new Response(r.body && relay(r.body), { status: r.status, headers: Object.fromEntries(PASS.flatMap((k) => { const v = r.headers.get(k); return v ? [[k, v]] : []; })) });
}
