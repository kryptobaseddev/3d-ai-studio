import { toolDefinition, type AnyTool, type ContentPart, type JSONSchema, type ModelMessage } from "@tanstack/ai";
import { Show } from "../../features/chat/show";
import { engine, engineRaw } from "../engine.server";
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
      return parts;
    })),
  };
}

async function ask(who: Person, body: object, signal?: AbortSignal, on?: (e: News) => void): Promise<{ parts: ContentPart[]; error: boolean }> {
  const r = await engineRaw("/api/maker/tool", { for: who, body, signal });
  for await (const e of lines<News>(r)) {
    if (e.type !== "result") { if (e.type !== "waiting") on?.(e); continue; }
    const { content, error } = e as Answer;
    return { error, parts: content.map((c): ContentPart => (c.type === "text" ? { type: "text", content: c.text } : { type: "image", source: { type: "url", value: c.url } })) };
  }
  throw new Error("The engine stopped before this finished.");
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

async function* lines<T>(r: Response): AsyncGenerator<T> {
  let rest = "";
  const text = new TextDecoder();
  for await (const chunk of r.body as unknown as AsyncIterable<Uint8Array>) {
    const parts = (rest + text.decode(chunk, { stream: true })).split("\n");
    rest = parts.pop()!;
    for (const p of parts) if (p) yield JSON.parse(p) as T;
  }
}
