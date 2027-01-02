import {
  chat, chatParamsFromRequest, combineStrategies, maxIterations, memoryStream, modelMessagesToUIMessages, resumeServerSentEventsResponse, RUN_CANCEL_REASON,
  toServerSentEventsResponse, type ChatMiddleware, type ContentPart, type ModelMessage, type StreamChunk,
} from "@tanstack/ai";
import { createAnthropicChat } from "@tanstack/ai-anthropic";
import { accounts, whoIs } from "../auth.server";
import { engine, EngineAway, engineBack, engineRaw, report } from "../engine.server";
import { answered } from "../notices.server";
import { spent, usedBy } from "../costs.server";
import { refusal, type Person } from "../rights";
import { doing, listChats, loadChat, nameChat, saveChat, setDoing, startChat } from "./store.server";
import { memoryTools, recall } from "./memory.server";
import { forget, forgetAll, keepNote, mine, NoteIn, remember, Text } from "../knowledge/mine.server";
import { endedWithShow, open as unanswered, settled, showTool, toolbox } from "./tools.server";
import { siteSearchTool } from "../find.server";

/** The engine names the newest Opus for each message. This one shapes the request, and steps in if a new one refuses it. */
const KNOWN = { id: "claude-opus-5-6", name: "Claude Opus 5.6" } as const;
const EFFORT = "medium";
const ROUNDS = 40;

const running = new Map<string, { runId: string; abort: AbortController }>();
/** Answers begun since this server started, so a page whose connection dropped can pick one up. */
const begun = new Map<string, string>();
const no = (error: string, status: number) => Response.json({ error }, { status });

async function person(request: Request) {
  if (request.method !== "GET" && request.headers.get("x-app") !== "1") throw no("not allowed", 403);     // see proxy.server.ts
  const s = await whoIs(request.headers);
  if (!s) throw no("sign in first", 401);
  return s;
}
const answer = (fn: (request: Request, who: Person) => Promise<Response>) => async ({ request }: { request: Request }) => {
  try { return await fn(request, await person(request)); } catch (e) {
    if (e instanceof Response) return e;
    return no(e instanceof Error ? e.message : "Something went wrong.", 400);
  }
};

const CHAT = /^[a-z0-9][a-z0-9-]{0,47}$/;
const FILE = /^\/api\/maker\/file\?attachment=([0-9a-f]{12})(#[\w%.!~*'()-]{1,400})?$/;

/** The person's newest message, rebuilt from what a message may hold. The rest of what the browser sends is not trusted. */
function newest(messages: readonly unknown[]) {
  const m = messages.at(-1) as { role?: string; content?: unknown; parts?: unknown } | undefined;
  if (m?.role !== "user") throw new Error("say what you want to make");
  const given = (Array.isArray(m.parts) ? m.parts : Array.isArray(m.content) ? m.content : [{ type: "text", content: m.content }]) as { type: string; content?: unknown; source?: { value?: unknown } }[];
  const text = given.filter((p) => p.type === "text" && typeof p.content === "string").map((p) => p.content).join("\n").trim().slice(0, 20_000);
  const files = given.filter((p) => p.type === "image" || p.type === "document").flatMap((p) => {
    const [, id, name = ""] = FILE.exec(String(p.source?.value)) ?? [];
    return id ? [{ id, name, photo: p.type === "image" }] : [];
  }).slice(0, 8);
  if (!text && !files.length) throw new Error("say what you want to make");
  return { text, files };
}

/** Pictures are kept as links. Claude gets the picture itself, the same bytes every time so its cache stays good. */
const seen = new Map<string, Promise<ContentPart>>();
function picture(url: string, who: Person) {
  const at = `${who.id} ${url}`;
  let p = seen.get(at);
  if (!p) {
    const get = (): Promise<Response> => engineRaw(url, { for: who }).catch(async (e) => { if (e instanceof EngineAway && await engineBack()) return engineRaw(url, { for: who }); throw e; });
    p = get().then(async (r): Promise<ContentPart> => ({ type: "image", source: { type: "data", mimeType: r.headers.get("content-type") as "image/png", value: Buffer.from(await r.arrayBuffer()).toString("base64") } }));
    p.catch(() => seen.delete(at));
    seen.set(at, p);
    if (seen.size > 60) seen.delete(seen.keys().next().value!);
  }
  return p;
}
const withPictures = (messages: ModelMessage[], who: Person) => Promise.all(messages.map(async (m) => {
  if (!Array.isArray(m.content)) return m;
  const parts = await Promise.all(m.content.map((p) => (p.type === "image" && p.source.type === "url" ? picture(p.source.value, who) : p)));
  return { ...m, content: parts.filter((p) => p.type !== "document") };      // a 3D file is named by its id in the text
}));

interface Use { id: string; name: string }

/** `use` is changed when the newest model turns the request down, so the rest of the answer stays on one model. */
function claude(key: string, use: Use, who: Person) {
  const adapter = createAnthropicChat(KNOWN.id, key);
  const send = adapter.chatStream.bind(adapter);
  adapter.chatStream = async function* (o) { 
    const messages = await withPictures(o.messages, who);
    const go = () => send({ ...o, model: use.id as typeof KNOWN.id, messages });
    let first = true;
    for await (const c of go()) {
      // a model newer than this app may not take the request as it is written
      if (first && use.id !== KNOWN.id && c.type === "RUN_ERROR" && /^40[04]\b/.test(c.message)) {
        const was = use.name;
        Object.assign(use, KNOWN);
        yield note(`${was} didn't accept that, so ${KNOWN.name} is answering.`);
        yield* go();
        return;
      }
      first = false;
      yield c;
    }
  };
  return adapter;
}

function keep(id: string, who: Person, use: Use, runId: string, about: string | undefined, told: () => void): ChatMiddleware {
  const person = who.id;
  let whole: readonly ModelMessage[] | undefined;
  const back = () => { if (whole) saveChat(id, person, whole); };
  return {
    name: "keep",
    onConfig(ctx, c) { if (ctx.phase === "beforeModel") saveChat(id, person, whole = [...c.messages]); },
    // what it asked for is written down before it happens, so after a restart nothing is done twice
    onBeforeToolCall(ctx) { if (unanswered(ctx.messages).length) saveChat(id, person, ctx.messages); },
    onAbort: back, onError: back,
    onUsage(_ctx, u) {
      spent(who, { what: "chat", chat: id, about, ref: `run:${id}:${runId}`, used: usedBy(use.id, u) });
    },
    onFinish(ctx, f) {
      if (f.finishReason === "content_filter") return;
      saveChat(id, person, ctx.messages);
      told();
    },
  };
}

/** Turn what went wrong into a sentence for the person, and a word for the activity log. */
function plain(message: string, code?: string | number): [why: string, sentence: string] {
  const m = `${code ?? ""} ${message}`;
  if (/credit balance/i.test(m)) return ["no credit", "The Claude account has run out of credit. Top it up at platform.claude.com."];
  if (/authentication|permission_error|invalid x-api-key|\b40[13]\b/i.test(m)) return ["key refused", "Claude didn't accept the key. Check it in Settings."];
  if (/rate_limit|overloaded|\b(429|529)\b/i.test(m)) return ["busy", "Claude is busy right now. Wait a minute, then try again."];
  if (/max_tokens|context/i.test(m)) return ["too long", "That got too long to finish. Try a simpler request, or start a new design."];
  if (/connection|fetch failed|ENOTFOUND|ECONN/i.test(m)) return ["no connection", "Couldn't reach Claude. Check the internet connection."];
  return ["other", `Claude couldn't answer. ${message}`.slice(0, 400)];
}

const note = (text: string) => ({ type: "CUSTOM", name: "note", value: { text }, timestamp: Date.now() }) as StreamChunk;

async function* told(who: Person, stream: AsyncIterable<StreamChunk>, ended: () => boolean, done: (failed: boolean) => void): AsyncGenerator<StreamChunk> {
  let why: string | undefined, failed = false;         // each call to Claude ends with its own RUN_FINISHED
  try {
    for await (const c of stream) {
      if (c.type === "RUN_ERROR") {
        why = undefined;
        const [word, message] = plain(c.message, c.code);
        if (!ended()) { failed = true; report("chat.failed", { why: word }, who); }
        yield { ...c, message, error: undefined, rawEvent: undefined } as StreamChunk;
        continue;
      }
      if (c.type === "RUN_FINISHED") {
        why = (c.metadata as { tanstack?: { finishReason?: string } } | undefined)?.tanstack?.finishReason;
        if (why === "content_filter") yield note("Claude can't help with that one. Try asking for something different.");
      }
      yield c;
    }
    if (why === "tool_calls" && !ended()) yield note("That took too many tries, so I stopped. Tell me what to change and I'll carry on.");
  } finally { done(failed); }
}

type Settings = { key: string; model: Use | null };
const settings = async () => {
  const s = await engine<Settings & { key: string | null }>("/api/maker/claude-key", { for: "nobody" });
  if (!s.key) throw new Error("Claude isn't connected yet. Add a Claude API key in Settings.");
  return s as Settings;
};

/** Let Claude answer. It keeps going if the phone locks or the page closes; opening the chat again picks it up. */
async function reply(id: string, who: Person, runId: string, abort: AbortController, done: () => void, messages: ModelMessage[], s: Settings, box: Awaited<ReturnType<typeof toolbox>>, tries: number, told_: () => void, about?: string) {
  const use = { ...(s.model ?? KNOWN) };
  let shown = false;
  const stream = chat({
    adapter: claude(s.key, use, who), messages, threadId: id, runId, abortController: abort,
    systemPrompts: [box.system], tools: [...box.tools, showTool, ...memoryTools(who, id), siteSearchTool(who, id)], reasoning: { level: EFFORT, summary: false },
    // the adapter sends `fallbacks` for this model but its types do not list it yet
    modelOptions: { max_tokens: 64_000, ...({ fallbacks: "default" } as object) }, promptCache: "short",
    agentLoopStrategy: combineStrategies([maxIterations(ROUNDS), ({ messages }) => !(shown = endedWithShow(messages))]), middleware: [keep(id, who, use, runId, about, told_)],
  });
  setDoing(id, who.id, { at: Date.now(), tries });
  return toServerSentEventsResponse(told(who, stream as AsyncIterable<StreamChunk>, () => abort.signal.aborted || shown, (failed) => {
    setDoing(id, who.id, null); done();
    if (!abort.signal.aborted) void engine<{ asking: boolean }>("/private/notices/asking", { for: who, body: { chat: id }, signal: AbortSignal.timeout(5000) }).then((r) => r.asking, () => false)
      .then(async (asking) => answered(await accounts(), who.id, id, failed, asking)).catch((e) => console.error(`an answer was not noted: ${(e as Error).name}`));
  }),
    { abortController: abort, durability: { adapter: memoryStream({ runId }) } });
}

/** One answer at a time in each chat. */
function begin(id: string, person: string, runId: string) {
  const abort = new AbortController();
  running.set(id, { runId, abort });
  begun.set(runId, person);
  if (begun.size > 300) begun.delete(begun.keys().next().value!);
  return { abort, done: () => { if (running.get(id)?.abort === abort) running.delete(id); } };
}

/** A new message. */
export const send = answer(async (request, who) => {
  if (!who.may.includes("chat")) return refusal("chat");
  // After a dropped connection the page sends the same message again, with the last thing it heard. That is never a new message.
  if (request.headers.has("last-event-id")) {
    const run = request.headers.get("x-run-id") ?? "";
    return begun.get(run) === who.id ? resumeServerSentEventsResponse({ adapter: memoryStream(request) }) : no("that answer was cut off", 410);
  }
  const p = await chatParamsFromRequest(request);
  const id = p.threadId;
  if (!CHAT.test(id)) throw new Error("unknown chat");
  const { text, files } = newest(p.messages);
  if (running.has(id)) return no("still working on the last message; wait or press stop", 409);
  const { abort, done } = begin(id, who.id, p.runId);
  try {
    const old = await settled(loadChat(id, who.id).messages, id, who, abort.signal);       // the last answer may have been cut off by a restart
    const [s, box, facts] = await Promise.all([settings(), toolbox(id, who),
      engine<{ text: string }>("/api/maker/facts", { for: who, body: { chat: id, attachments: files.map((f) => f.id), at: p.forwardedProps?.at } })]);
    const about = text || (files[0]?.name ? decodeURIComponent(files[0].name.slice(1)) : "From a photo");
    startChat(id, who.id, about);
    const known = await recall(who, id);
    const message: ModelMessage = { role: "user", content: [
      ...files.map(({ id: a, photo, name }): ContentPart => ({ type: photo ? "image" : "document", source: { type: "url", value: `/api/maker/file?attachment=${a}${photo ? "" : name}` } } as ContentPart)),
      { type: "text", content: `[App: ${facts.text}${known.text}]` },
      ...(text ? [{ type: "text", content: text } as ContentPart] : [])] };
    return await reply(id, who, p.runId, abort, done, [...old, message], s, box, 0, known.told, about);
  } catch (e) { done(); throw e; }
});

const SOON = 60 * 60_000, MOST = 2;
/** Was an answer cut off by a restart? `again` means it may carry on without asking: not long ago, and not over and over. */
function cutOff(id: string, person: string) {
  const d = running.has(id) ? null : doing(id, person);
  return d && { again: d.tries < MOST && Date.now() - d.at < SOON };
}

/** Carry on with an answer a restart cut off. Two pages may ask at once: both get the same run. */
export const carryOn = answer(async (request, who) => {
  if (!who.may.includes("chat")) return refusal("chat");
  const { chat: id } = (await request.json()) as { chat: string };
  const { messages } = loadChat(id, who.id), now = running.get(id), was = doing(id, who.id);
  if (now) return Response.json({ runId: now.runId });
  if (!was) return Response.json({ runId: null });
  const runId = `again-${crypto.randomUUID()}`, { abort, done } = begin(id, who.id, runId);
  try {
    // counted before it starts, so one that stops the app each time is not tried forever
    setDoing(id, who.id, { at: was.at, tries: was.tries + 1 });
    const old = await settled(messages, id, who, abort.signal);
    if (old.at(-1)?.role === "assistant" || endedWithShow(old)) { setDoing(id, who.id, null); done(); return Response.json({ runId: null }); }      // it had just finished
    const [s, box] = await Promise.all([settings(), toolbox(id, who)]);
    const r = await reply(id, who, runId, abort, done, old, s, box, was.tries + 1, () => {});
    void (async () => { for await (const _ of r.body as unknown as AsyncIterable<Uint8Array>); })().catch(() => {});         // the page joins it by its id
    return Response.json({ runId });
  } catch (e) { done(); throw e; }
});

/** Opening a chat: what was said so far, and the answer still being written, if any. Or, with ?runId, that answer itself. */
export const open = answer(async (request, who) => {
  const q = new URL(request.url).searchParams;
  if (q.has("runId") || request.headers.has("x-run-id")) {
    const run = q.get("runId") ?? request.headers.get("x-run-id");
    const id = [...running].find(([, r]) => r.runId === run)?.[0];
    if (id) loadChat(id, who.id);
    if ((begun.get(run ?? "") ?? who.id) !== who.id) throw new Error("unknown chat");          // it has ended, and was somebody else's
    return resumeServerSentEventsResponse({ adapter: memoryStream(request) });
  }
  const id = q.get("threadId") ?? "";
  const { messages, known } = loadChat(id, who.id);
  const run = running.get(id);
  return Response.json({ messages: modelMessagesToUIMessages(messages), activeRun: run ? { runId: run.runId } : null, interrupts: null, known, cutOff: cutOff(id, who.id) });
});

export const stop = answer(async (request, who) => {
  const { chat: id } = (await request.json()) as { chat: string };
  loadChat(id, who.id);
  const run = running.get(id);
  if (run) run.abort.abort(RUN_CANCEL_REASON); else setDoing(id, who.id, null);
  await engine("/api/maker/stop", { for: who, body: { chat: id } });
  return Response.json({ stopped: true });
});

interface Made { name: string; preview: string; at: number; agent: boolean }
/** Every chat of theirs, newest first, under its model's name. `said` is how it began. A model made here without a word, or whose words are
 * gone, is listed too, so whatever was made can be found again. */
export const list = answer(async (_request, who) => {
  const made = await engine<{ models: Record<string, Made> }>("/api/maker/models", { person: who }).then((r) => r.models, (): Record<string, Made> => ({}));       // the words show without their pictures
  const said = listChats(who.id).map((c) => { const m = made[c.chat]; return { chat: c.chat, title: m?.name || c.title, said: m ? c.title : null, at: Math.max(c.at / 1000, m?.at ?? 0), preview: m?.preview ?? null }; });
  const known = new Set(said.map((c) => c.chat));
  const rest = Object.entries(made).flatMap(([chat, m]) => (known.has(chat) || m.agent ? [] : [{ chat, title: m.name || "A model", said: null, at: m.at, preview: m.preview }]));
  return Response.json({ chats: [...said, ...rest].sort((a, b) => b.at - a.at).map((c) => ({ ...c, busy: running.has(c.chat) })) });
});

/** Another name for a chat, which is its model's name once it has one. */
export const rename = answer(async (request, who) => {
  const d = (await request.json()) as { chat?: unknown; name?: unknown };
  const id = String(d.chat), name = typeof d.name === "string" ? d.name.replace(/\s+/g, " ").trim().slice(0, 60) : "";
  if (!CHAT.test(id)) throw new Error("unknown chat");
  if (!name) throw new Error("give it a name");
  const { models } = await engine<{ models: Record<string, Made> }>("/api/maker/models", { person: who });
  if (models[id]) await engine("/api/maker/name", { person: who, body: { chat: id, name } });
  else if (!nameChat(id, who.id, name)) throw new Error("unknown chat");
  return Response.json({ name });
});

/** What is kept about the person: read it, correct it, or delete one or all of it. */
export const memory = answer(async (request, who) => {
  if (request.method === "GET") return Response.json(await mine(who));
  const d = (await request.json()) as { forget?: unknown; id?: unknown; text?: unknown; title?: unknown };
  const you = { by: "human" } as const, id = typeof d.id === "number" ? d.id : undefined;
  if (d.forget === "all") await forgetAll(who);
  else if (d.forget !== undefined) { if (typeof d.forget !== "number" || !(await forget(who, d.forget))) throw new Error("that is already gone"); }
  else if (d.title !== undefined) await keepNote(who, NoteIn.parse(d), you, id);
  else await remember(who, Text.parse(d.text), you, id);
  return Response.json(await mine(who));
});
