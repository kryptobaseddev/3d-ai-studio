import { toolDefinition, type AnyTool, type ContentPart, type JSONSchema, type ModelMessage } from "@tanstack/ai";
import { Show } from "../../features/chat/show";
import { engine, EngineAway, engineBack, engineRaw } from "../engine.server";
import { search } from "../knowledge/mine.server";
import type { Person } from "../rights";

interface Toolbox { system: string; tools: { name: string; description: string; input_schema: JSONSchema }[] }
type Answer = { type: "result"; error: boolean; content: ({ type: "text"; text: string } | { type: "image"; url: string })[] };
type News = { type: string; call: string } | Answer;

/**
 * Claude's tools, as the Python engine lists them. They run there too. A tool that costs money, or that stops or heats a
 * printer, waits inside the engine until a signed-in person has said yes, so nothing in this file or in the browser's
 * copy of the chat can skip that.
 */
export async function toolbox(chat: string, who: Person): Promise<{ system: string; tools: AnyTool[] }> {
  const box = await engine<Toolbox>("/api/maker/tools", { for: "nobody" });
  return {
    system: box.system,
    tools: box.tools.map((t) => toolDefinition({ name: t.name, description: t.description, inputSchema: t.input_schema }).server(async (inputs, ctx) => {
      const { parts, error } = await ask(who, { chat, call: ctx?.toolCallId, tool: t.name, inputs }, ctx?.abortSignal, (e) => ctx?.emitCustomEvent(e.type, e));
      if (error) throw new Error(parts.map((p) => (p.type === "text" ? p.content : "")).join("\n"));
      // what they and their agent found out themselves stands beside what Bambuly knows, and counts for more
      if (t.name === "look_up") {
        const own = await search(who, String((inputs as { question?: unknown }).question ?? "")).catch(() => []);
        if (own.length) parts.unshift({ type: "text", content: `Their own knowledge, which wins over the rest: ${JSON.stringify(own)}` });
      }
      return parts;
    })),
  };
}

const UNCLEAR = "The connection to the engine was lost while this was running, so it is unclear if it finished. Look first at what is there now. Repeat it only if it "
  + "clearly didn't happen. If it cost money or told a printer to do something, ask the person before you repeat it.";

/** Runs a tool once. When the engine goes away in the middle, the tool may have done its work, so this never calls it failed: it waits for the
 * engine and asks how that call ended. If this server stops too, the call stays open in the chat and `settled` asks after the restart. */
async function ask(who: Person, body: { chat: string; call?: string; [more: string]: unknown }, signal?: AbortSignal, on?: (e: News) => void): Promise<{ parts: ContentPart[]; error: boolean }> {
  for (let b: object = body, n = 0; n < 5; n++) {
    try { return await once(who, b, signal, on); } catch (e) { if (!(e instanceof EngineAway)) throw e; }
    if (!(await engineBack(signal))) break;
    b = { chat: body.chat, call: body.call, again: true };
  }
  return { error: true, parts: [{ type: "text", content: UNCLEAR }] };
}

async function once(who: Person, body: object, signal?: AbortSignal, on?: (e: News) => void): Promise<{ parts: ContentPart[]; error: boolean }> {
  const r = await engineRaw("/api/maker/tool", { for: who, body, signal });
  for await (const e of lines<News>(r, signal)) {
    if (e.type !== "result") { if (e.type !== "waiting") on?.(e); continue; }
    const { content, error } = e as Answer;
    return { error, parts: content.map((c): ContentPart => (c.type === "text" ? { type: "text", content: c.text } : { type: "image", source: { type: "url", value: c.url } })) };
  }
  throw new EngineAway("The engine stopped before this finished.");
}

/** The tool calls at the end of a chat that have no answer, because the app stopped while they ran. */
export function open(messages: readonly ModelMessage[]) {
  const at = messages.findLastIndex((m) => m.role === "assistant");
  const said = new Set(messages.slice(at + 1).map((m) => m.toolCallId));
  return at < 0 ? [] : (messages[at]!.toolCalls ?? []).filter((c) => !said.has(c.id));
}
/** The same chat with each of those answered: what the tool made if it had finished, or else that nobody can be sure. Nothing is run again. */
export async function settled(messages: readonly ModelMessage[], chat: string, who: Person, signal?: AbortSignal): Promise<ModelMessage[]> {
  const answers: ModelMessage[] = [];
  for (const c of open(messages)) answers.push({ role: "tool", toolCallId: c.id, content: (await ask(who, { chat, call: c.id, again: true }, signal)).parts });
  return [...messages, ...answers];
}

/** The last thing in an answer: it puts controls in the chat, and what they pick arrives as their next message. */
export const SHOW = "show";
const SHOWN = "Shown. Their pick comes as their next message.";
export const showTool: AnyTool = toolDefinition({
  name: SHOW, inputSchema: Show,
  description: "Put controls you design in the chat: buttons, settings to pick (colors, sizes, words, choices, switches), a few facts, a before-and-after, "
    + "or a printer, live. Say what you have to say first, then call this last and by itself: your turn ends here. A press sends you the words of the "
    + "button with everything they picked. Use it whenever there is a next step or a choice, so nobody has to type.",
}).server(() => SHOWN);
/** True when the newest round ended by showing controls, so there is nothing left for Claude to add. */
export function endedWithShow(messages: readonly ModelMessage[]) {
  const answers: ModelMessage[] = [];
  for (let i = messages.length - 1; i >= 0 && messages[i]!.role === "tool"; i--) answers.push(messages[i]!);
  return answers.length > 0 && JSON.stringify(answers[0]!.content).includes(SHOWN);
}

async function* lines<T>(r: Response, signal?: AbortSignal): AsyncGenerator<T> {
  let rest = "";
  const text = new TextDecoder();
  const chunks = (r.body as unknown as AsyncIterable<Uint8Array>)[Symbol.asyncIterator]();
  for (;;) {
    const { done, value: chunk } = await chunks.next().catch((e) => { throw signal?.aborted ? e : new EngineAway("The engine stopped before this finished."); });
    if (done) return;
    const parts = (rest + text.decode(chunk, { stream: true })).split("\n");
    rest = parts.pop()!;
    for (const p of parts) if (p) yield JSON.parse(p) as T;
  }
}
