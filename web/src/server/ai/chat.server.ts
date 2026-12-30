import {
  chat, chatParamsFromRequest, maxIterations, memoryStream, modelMessagesToUIMessages, resumeServerSentEventsResponse, RUN_CANCEL_REASON,
  toServerSentEventsResponse, type ChatMiddleware, type ContentPart, type ModelMessage, type StreamChunk,
} from "@tanstack/ai";
import { createAnthropicChat } from "@tanstack/ai-anthropic";
import { whoIs } from "../auth.server";
import { engine, engineRaw } from "../engine.server";
import { addCost, listChats, loadChat, saveChat, startChat } from "./store.server";
import { toolbox } from "./tools.server";

const MODEL = "claude-opus-5-6";
const EFFORT = "medium";
/** Dollars per million tokens: read, written to the cache, read from the cache, answered. */
const PRICE = { input: 4, write: 5, cached: 0.2, output: 20 };
const ROUNDS = 40;

const running = new Map<string, { runId: string; abort: AbortController }>();
const no = (error: string, status: number) => Response.json({ error }, { status });

async function person(request: Request) {
  if (request.method !== "GET" && request.headers.get("x-app") !== "1") throw no("not allowed", 403);     // see proxy.server.ts
  const s = await whoIs(request.headers);
  if (!s) throw no("sign in first", 401);
  return s.user.id;
}
const answer = (fn: (request: Request, who: string) => Promise<Response>) => async ({ request }: { request: Request }) => {
  try { return await fn(request, await person(request)); } catch (e) {
    if (e instanceof Response) return e;
    return no(e instanceof Error ? e.message : "Something went wrong.", 400);
  }
};

const CHAT = /^[a-z0-9][a-z0-9-]{0,47}$/;
const FILE = /^\/api\/maker\/file\?attachment=([0-9a-f]{12})$/;

/** The person's newest message, rebuilt from what a message may hold. The rest of what the browser sends is not trusted. */
function newest(messages: readonly unknown[]) {
  const m = messages.at(-1) as { role?: string; content?: unknown; parts?: unknown } | undefined;
  if (m?.role !== "user") throw new Error("say what you want to make");
  const given = (Array.isArray(m.parts) ? m.parts : Array.isArray(m.content) ? m.content : [{ type: "text", content: m.content }]) as { type: string; content?: unknown; source?: { value?: unknown } }[];
  const text = given.filter((p) => p.type === "text" && typeof p.content === "string").map((p) => p.content).join("\n").trim().slice(0, 20_000);
  const files = given.filter((p) => p.type === "image" || p.type === "document").flatMap((p) => {
    const id = FILE.exec(String(p.source?.value))?.[1];
    return id ? [{ id, photo: p.type === "image" }] : [];
  }).slice(0, 8);
  if (!text && !files.length) throw new Error("say what you want to make");
  return { text, files };
}

/** Pictures are kept as links. Claude gets the picture itself, the same bytes every time so its cache stays good. */
const seen = new Map<string, Promise<ContentPart>>();
function picture(url: string) {
  let p = seen.get(url);
  if (!p) {
    p = engineRaw(url).then(async (r): Promise<ContentPart> => ({ type: "image", source: { type: "data", mimeType: r.headers.get("content-type") as "image/png", value: Buffer.from(await r.arrayBuffer()).toString("base64") } }));
    p.catch(() => seen.delete(url));
    seen.set(url, p);
    if (seen.size > 60) seen.delete(seen.keys().next().value!);
  }
  return p;
}
const withPictures = (messages: ModelMessage[]) => Promise.all(messages.map(async (m) => {
  if (!Array.isArray(m.content)) return m;
  const parts = await Promise.all(m.content.map((p) => (p.type === "image" && p.source.type === "url" ? picture(p.source.value) : p)));
  return { ...m, content: parts.filter((p) => p.type !== "document") };      // a 3D file is named by its id in the text
}));

function claude(key: string) {
  const adapter = createAnthropicChat(MODEL, key);
  const send = adapter.chatStream.bind(adapter);
  adapter.chatStream = async function* (o) { yield* send({ ...o, messages: await withPictures(o.messages) }); };
  return adapter;
}

function keep(id: string): ChatMiddleware {
  return {
    name: "keep",
    onConfig(ctx, c) { if (ctx.phase === "beforeModel") saveChat(id, c.messages); },
    onUsage(ctx, u) {
      const d = u.promptTokensDetails, cached = d?.cachedTokens ?? 0, write = d?.cacheWriteTokens ?? 0;
      const usd = ((u.promptTokens - cached - write) * PRICE.input + write * PRICE.write + cached * PRICE.cached + u.completionTokens * PRICE.output) / 1e6;
      addCost(id, usd);
      ctx.emitCustomEvent("cost", { usd });
    },
    onFinish(ctx, f) {
      if (f.finishReason !== "content_filter") saveChat(id, ctx.messages);
    },
  };
}

/** Turn what went wrong into a sentence for the person. */
function plain(message: string, code?: string | number) {
  const m = `${code ?? ""} ${message}`;
  if (/credit balance/i.test(m)) return "The Claude account has run out of credit. Top it up at platform.claude.com.";
  if (/authentication|permission_error|invalid x-api-key|\b40[13]\b/i.test(m)) return "Claude didn't accept the key. Check it in Settings.";
  if (/rate_limit|overloaded|\b(429|529)\b/i.test(m)) return "Claude is busy right now. Wait a minute, then try again.";
  if (/max_tokens|context/i.test(m)) return "That got too long to finish. Try a simpler request, or start a new design.";
  if (/connection|fetch failed|ENOTFOUND|ECONN/i.test(m)) return "Couldn't reach Claude. Check the internet connection.";
  return `Claude couldn't answer. ${message}`.slice(0, 400);
}

const note = (text: string) => ({ type: "CUSTOM", name: "note", value: { text }, timestamp: Date.now() }) as StreamChunk;

async function* told(stream: AsyncIterable<StreamChunk>, stopped: AbortSignal, done: () => void): AsyncGenerator<StreamChunk> {
  let why: string | undefined;                         // each call to Claude ends with its own RUN_FINISHED
  try {
    for await (const c of stream) {
      if (c.type === "RUN_ERROR") { why = undefined; yield { ...c, message: plain(c.message, c.code), error: undefined, rawEvent: undefined } as StreamChunk; continue; }
      if (c.type === "RUN_FINISHED") {
        why = (c.metadata as { tanstack?: { finishReason?: string } } | undefined)?.tanstack?.finishReason;
        if (why === "content_filter") yield note("Claude can't help with that one. Try asking for something different.");
      }
      yield c;
    }
    if (why === "tool_calls" && !stopped.aborted) yield note("That took too many tries, so I stopped. Tell me what to change and I'll carry on.");
  } finally { done(); }
}

/** A new message. The answer keeps going if the phone locks or the page closes; opening the chat again picks it up. */
export const send = answer(async (request, who) => {
  const p = await chatParamsFromRequest(request);
  const id = p.threadId;
  if (!CHAT.test(id)) throw new Error("unknown chat");
  const { text, files } = newest(p.messages);
  if (running.has(id)) return no("still working on the last message; wait or press stop", 409);
  const abort = new AbortController();
  running.set(id, { runId: p.runId, abort });
  const done = () => { if (running.get(id)?.abort === abort) running.delete(id); };
  try {
    const old = loadChat(id, who);
    const [{ key }, box, facts] = await Promise.all([
      engine<{ key: string | null }>("/api/maker/claude-key"), toolbox(id),
      engine<{ text: string }>("/api/maker/facts", { body: { chat: id, attachments: files.map((f) => f.id) } })]);
    if (!key) throw new Error("Claude isn't connected yet. Add a Claude API key in Settings.");
    startChat(id, who, text || "From a photo");
    const message: ModelMessage = { role: "user", content: [
      ...files.map(({ id: a, photo }): ContentPart => ({ type: photo ? "image" : "document", source: { type: "url", value: `/api/maker/file?attachment=${a}` } } as ContentPart)),
      { type: "text", content: `[App: ${facts.text}]` },
      ...(text ? [{ type: "text", content: text } as ContentPart] : [])] };
    const stream = chat({
      adapter: claude(key), messages: [...old.messages, message], threadId: id, runId: p.runId, abortController: abort,
      systemPrompts: [box.system], tools: box.tools, reasoning: { level: EFFORT, summary: false },
      // the adapter sends `fallbacks` for this model but its types do not list it yet
      modelOptions: { max_tokens: 64_000, ...({ fallbacks: "default" } as object) }, promptCache: "short",
      agentLoopStrategy: maxIterations(ROUNDS), middleware: [keep(id)],
    });
    return toServerSentEventsResponse(told(stream as AsyncIterable<StreamChunk>, abort.signal, done), { abortController: abort, durability: { adapter: memoryStream(request) } });
  } catch (e) { done(); throw e; }
});

/** Opening a chat: what was said so far, and the answer still being written, if any. Or, with ?runId, that answer itself. */
export const open = answer(async (request, who) => {
  const q = new URL(request.url).searchParams;
  if (q.has("runId") || request.headers.has("x-run-id")) {
    const run = q.get("runId") ?? request.headers.get("x-run-id");
    const id = [...running].find(([, r]) => r.runId === run)?.[0];
    if (id) loadChat(id, who);
    return resumeServerSentEventsResponse({ adapter: memoryStream(request) });
  }
  const id = q.get("threadId") ?? "";
  const { messages, known, usd } = loadChat(id, who);
  const run = running.get(id);
  return Response.json({ messages: modelMessagesToUIMessages(messages), activeRun: run ? { runId: run.runId } : null, interrupts: null, known, usd });
});

export const stop = answer(async (request, who) => {
  const { chat: id } = (await request.json()) as { chat: string };
  loadChat(id, who);
  running.get(id)?.abort.abort(RUN_CANCEL_REASON);
  await engine("/api/maker/stop", { body: { chat: id } });
  return Response.json({ stopped: true });
});

export const list = answer(async (_request, who) => {
  const { previews } = await engine<{ previews: Record<string, string> }>("/api/maker/previews", { person: who });
  return Response.json({ chats: listChats(who).map((c) => ({ ...c, at: c.at / 1000, busy: running.has(c.chat), preview: previews[c.chat] ?? null })) });
});
