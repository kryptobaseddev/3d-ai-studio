import { createFileRoute } from "@tanstack/react-router";
import { engine } from "../server/engine.server";
import { keepKnowledge } from "../server/knowledge/updates.server";
import { keepNotifying } from "../server/notify.server";

let last = { at: 0, engine: true, updating: false };
let asking: Promise<void> | undefined;
/** The engine is asked at most every two seconds, however many pages look. */
async function look() {
  if (Date.now() - last.at < 2000) return last;
  await (asking ??= engine<{ updating: boolean }>("/api/alive", { for: "nobody", signal: AbortSignal.timeout(3000) })
    .then((r) => { last = { at: Date.now(), engine: true, updating: r.updating }; }, () => { last = { at: Date.now(), engine: false, updating: false }; })
    .finally(() => { asking = undefined; }));
  return last;
}

/** Open to anyone, so it says nothing about people or prints. `build` tells a page that it is older than the app. */
export const Route = createFileRoute("/health")({ server: { handlers: { GET: async () => {
  keepNotifying();               // the app asks this about itself from its start on, so notices go out even when nobody has it open
  keepKnowledge();
  const { engine: up, updating } = await look();
  return Response.json({ ok: true, build: __BUILD__, engine: up, updating });
} } } });
