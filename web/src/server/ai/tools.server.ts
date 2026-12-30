import { toolDefinition, type AnyTool, type ContentPart, type JSONSchema } from "@tanstack/ai";
import { engine, engineRaw } from "../engine.server";

interface Toolbox { system: string; tools: { name: string; description: string; input_schema: JSONSchema }[] }
type Answer = { type: "result"; error: boolean; content: ({ type: "text"; text: string } | { type: "image"; url: string })[] };
type News = { type: string; call: string } | Answer;

/**
 * Claude's tools, as the Python engine lists them. They run there too. A tool that costs money, or that stops or heats a
 * printer, waits inside the engine until a signed-in person has said yes, so nothing in this file or in the browser's
 * copy of the chat can skip that.
 */
export async function toolbox(chat: string): Promise<{ system: string; tools: AnyTool[] }> {
  const box = await engine<Toolbox>("/api/maker/tools");
  return {
    system: box.system,
    tools: box.tools.map((t) => toolDefinition({ name: t.name, description: t.description, inputSchema: t.input_schema }).server(async (inputs, ctx) => {
      const r = await engineRaw("/api/maker/tool", { body: { chat, call: ctx?.toolCallId, tool: t.name, inputs }, signal: ctx?.abortSignal });
      for await (const e of lines<News>(r)) {
        if (e.type !== "result") { if (e.type !== "waiting") ctx?.emitCustomEvent(e.type, e); continue; }
        const { content, error } = e as Answer;
        const parts = content.map((c): ContentPart => (c.type === "text" ? { type: "text", content: c.text } : { type: "image", source: { type: "url", value: c.url } }));
        if (error) throw new Error(parts.map((p) => (p.type === "text" ? p.content : "")).join("\n"));
        return parts;
      }
      throw new Error("The engine stopped before this finished.");
    })),
  };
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
