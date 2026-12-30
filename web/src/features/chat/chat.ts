import { useEffect, useRef, useState } from "react";
import { z } from "zod";
import { api, ApiError, call } from "../../lib/api";

export interface Param { name: string; label: string; value: number; min: number; max: number; step?: number; unit?: string }
export interface Model { version: number; preview?: string; stl?: string; glb?: string; size_mm?: number[]; params?: Param[]; checks?: string[]; upload?: string | null }
type Body =
  | { type: "user"; text: string; attachments: { name: string; url?: string | null }[] }
  | { type: "text"; id: string; text: string }
  | { type: "model"; model: Model }
  | { type: "ask"; ask: string; text: string; cost?: string | null; answer?: boolean }
  | { type: "job"; upload: string; printer?: string; material?: string; goal?: string }
  | { type: "error"; text: string };
export type Item = Body & { key: string };
type Event = { n: number; type: string } & Record<string, any>;

/** Fold one server event into what the screen shows. */
export function fold(items: Item[], e: Event): Item[] {
  const key = String(e.n);
  switch (e.type) {
    case "user": return [...items, { key, type: "user", text: e.text ?? "", attachments: e.attachments ?? [] }];
    case "text": {
      const at = items.findIndex((i) => i.type === "text" && i.id === String(e.id));
      if (at < 0) return [...items, { key, type: "text", id: String(e.id), text: e.text }];
      return items.map((i, x) => (x === at && i.type === "text" ? { ...i, text: i.text + e.text } : i));
    }
    case "model": return [...items, { key, type: "model", model: e as unknown as Model }];
    case "ask": return [...items, { key, type: "ask", ask: e.ask, text: e.text, cost: e.cost }];
    case "answered": return items.map((i) => (i.type === "ask" && i.ask === e.ask ? { ...i, answer: !!e.yes } : i));
    case "job": return [...items, { key, type: "job", upload: e.upload, printer: e.printer, material: e.material, goal: e.goal }];
    case "error": return [...items, { key, type: "error", text: e.text }];
    default: return items;
  }
}

/** One conversation, followed live. */
export function useChat(id: string) {
  const [items, setItems] = useState<Item[]>([]);
  const [busy, setBusy] = useState(false);
  const [ready, setReady] = useState(false);
  const [gone, setGone] = useState(false);
  const [working, setWorking] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const after = useRef(0);

  useEffect(() => {
    const stop = new AbortController();
    after.current = 0; setItems([]); setReady(false); setGone(false);
    (async () => {
      let pause = 1000;
      while (!stop.signal.aborted) {
        try {
          const r = await api<{ events: Event[]; busy: boolean }>(`/api/maker/chat?chat=${encodeURIComponent(id)}&after=${after.current}&wait=${after.current ? 20 : 0}`, undefined, { signal: stop.signal });
          const fresh = r.events.filter((e) => e.n > after.current);
          if (fresh.length) {
            after.current = fresh.at(-1)!.n;
            setItems((o) => fresh.reduce(fold, o));
            const w = fresh.filter((e) => e.type === "working").at(-1);
            if (w) setWorking(w.text);
          }
          setBusy(r.busy); setError(null); setReady(true);
          if (!r.busy) setWorking(null);
          pause = 1000;
          if (!fresh.length) await new Promise((f) => setTimeout(f, 250));    // a server that ignores `wait` is not hammered
        } catch (e) {
          if (stop.signal.aborted) return;
          if (e instanceof ApiError && [400, 401, 404].includes(e.status)) {
            if (e.status !== 401) setGone(true);
            return;
          }
          setError((e as Error).message);
          await new Promise((f) => setTimeout(f, pause));
          pause = Math.min(pause * 2, 15000);
        }
      }
    })();
    return () => stop.abort();
  }, [id]);

  return {
    id, items, busy, ready, gone, working, error,
    send: async (text: string, attachments: string[]) => { await say(text, attachments, id); setBusy(true); },
    stop: () => api("/api/maker/stop", { chat: id }).catch((e) => setError(e.message)),
    answer: (ask: string, yes: boolean) => api("/api/maker/answer", { ask, yes, chat: id }),
    adjust: (params: Record<string, number>) => api("/api/maker/adjust", { chat: id, params }),
  };
}

/** Send words and pictures. Without a chat it starts one; the answer is the chat's id. */
export const say = async (text: string, attachments: string[], chat?: string) =>
  (await call(z.object({ chat: z.string() }), "/api/maker/chat", { ...(chat && { chat }), text, attachments })).chat;
