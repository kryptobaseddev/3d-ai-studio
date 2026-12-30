import { engineSecret, engineUrl } from "./env.server";

interface Call {
  /** The signed-in person this is for. Needed for everything a person can do. */
  person?: string;
  method?: string; body?: unknown; signal?: AbortSignal;
}

const headers = (c: Call) => ({ "X-Engine-Secret": engineSecret(), ...(c.person ? { "X-Person": c.person } : { "X-Private": "1" }) });

/**
 * Ask the Python engine for something. With `person`, it acts for them and can use every normal route.
 * Without, only the engine's private routes answer: the chat's tools and saved keys. Those can never approve
 * a print or spend money, so never pass `person` from code that a model steers.
 */
export async function engine<T>(path: string, c: Call = {}): Promise<T> {
  const r = await ask(path, c);
  const d = (await r.json().catch(() => ({}))) as T & { error?: string };
  if (!r.ok) throw new Error(d.error ?? "The engine did not answer.");
  return d;
}

/** The same, with the answer as it comes: a picture, or a tool's news line by line. */
export async function engineRaw(path: string, c: Call = {}): Promise<Response> {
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
export async function forward(request: Request, person: string): Promise<Response> {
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

/** Agents outside the app. Their key opens this one address and the engine checks it. */
export async function agents(request: Request): Promise<Response> {
  const body = request.method === "POST" ? await request.arrayBuffer() : undefined;
  if (body && body.byteLength > 8 * 1024 * 1024) return Response.json({ error: "too big" }, { status: 413 });
  const r = await fetch(`${engineUrl()}/mcp`, { method: request.method, body, headers: { "X-Engine-Secret": engineSecret(), Authorization: request.headers.get("authorization") ?? "" } });
  return new Response(r.body, { status: r.status, headers: { "content-type": "application/json", ...(r.status === 401 && { "www-authenticate": "Bearer" }) } });
}
