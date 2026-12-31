import type { ContentPart } from "@tanstack/ai";
import { fetchServerSentEvents, useChat as useTanStackChat, type UIMessage } from "@tanstack/ai-react";
import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { z } from "zod";
import { api, ApiError, brand } from "../../lib/api";
import { draft, samePerson, saveDraft } from "../../lib/draft";
import { look, reach, useBack } from "../../lib/reach";
import type { Licence } from "../find/types";
import type { Param as Setting } from "../tools/catalog";
import { Show } from "./show";

/** Older chats have only numbers, without a type. */
export type Param = Partial<Setting> & { name: string; label: string; value?: unknown };
export interface Model { version: number; name?: string; preview?: string; stl?: string; glb?: string; color_3mf?: string | null; size_mm?: number[]; params?: Param[]; checks?: string[]; upload?: string | null; adjustable?: { yes: boolean; why: string | null }; by_hand?: number | null }
export interface Attachment { id: string; photo: boolean; name: string }
/** Models on other sites, and the sites a person has to look on themselves. */
export interface Found { words: string; results: { site: string; id: string; title: string; creator?: string | null; page: string; picture?: string | null; makes?: number | null; licence?: Licence | null; can_import: boolean }[]; sites: { name: string; url: string; tip: string }[] }
type Body =
  | { type: "user"; text: string; attachments: { name: string; url?: string | null }[] }
  | { type: "text"; text: string }
  | { type: "model"; model: Model }
  | { type: "ask"; ask: string; text: string; cost?: string | null; picture?: string; answer?: boolean }
  | { type: "picture"; url: string; text: string }
  | { type: "job"; job: string }
  | { type: "found"; found: Found }
  | { type: "plate"; plate: string; name: string; url: string }
  | { type: "print"; job: string; ticket: string }
  | { type: "show"; show: Show }
  | { type: "learned"; text: string }
  | { type: "error"; text: string };
export type Item = Body & { key: string };
/** What a tool did, from the engine: see harness/studio3d/maker/room.py. `call` is the tool call it belongs to. */
type News = { type: string; at: number; call: string | null } & Record<string, any>;

/** A model carries its name after the #, for the card in the talk. */
export const link = (f: Attachment) => `/api/maker/file?attachment=${f.id}${f.photo ? "" : `#${encodeURIComponent(f.name.slice(0, 80))}`}`;
const named = (u: string) => { try { return decodeURIComponent(u.split("#")[1] ?? "") || "3D file"; } catch { return "3D file"; } };

/** A chat's line to the server. `lost`: it broke, so the chat has to be opened again. `cut`: a restart cut the last answer off, and it won't
 * carry on by itself. An answer that was cut off a moment ago does, here, before the page shows the chat. */
function line(lost: () => void, cut: (yes: boolean) => void) {
  const get = async (url: RequestInfo | URL, init?: RequestInit) => {
    let r: Response;
    try { r = await fetch(url, init); } catch (e) { if (!init?.signal?.aborted) lost(); throw e; }
    if ([410, 502, 503, 504].includes(r.status)) lost();
    const chat = new URL(String(url), location.href).searchParams.get("threadId");
    if (!chat || !r.ok) return r;
    let d = await r.json();
    if (d.cutOff?.again) {
      const runId = await carryOn(chat).catch(() => undefined);
      if (runId) d = { ...d, activeRun: { runId }, cutOff: null };
      else if (runId === null) d = await fetch(url, init).then((x) => x.json());         // it had just finished
    }
    cut(!!d.cutOff);
    return Response.json(d);
  };
  const base = fetchServerSentEvents("/api/chat", { headers: { "X-App": "1" }, fetchClient: get as typeof fetch });
  const heard = async function* <T,>(from: AsyncIterable<T>, signal?: AbortSignal) { try { yield* from; } catch (e) { if (!signal?.aborted && !("status" in (e as object))) lost(); throw e; } };
  return { ...base, connect: (...a: Parameters<typeof base.connect>) => heard(base.connect(...a), a[2]), joinRun: (...a: Parameters<typeof base.joinRun>) => heard(base.joinRun(...a), a[1]) };
}
const carryOn = (chat: string) => api<{ runId: string | null }>("/api/chat/continue", { chat }).then((r) => r.runId);

/** One tool's news as cards. An answered question stays one card. */
function cards(news: News[]): Item[] {
  return news.flatMap((e, i): Item[] => {
    const key = `${e.call}-${e.at}-${i}`;
    switch (e.type) {
      case "model": if (e.by_hand && news.some((x, k) => k > i && x.type === "model" && x.by_hand === e.by_hand)) return [];      // one card while a setting is moved
        return [{ key, type: "model", model: e as unknown as Model }];
      case "ask": return [{ key, type: "ask", ask: e.ask, text: e.text, cost: e.cost, picture: e.picture, answer: news.find((x) => x.type === "answered" && x.ask === e.ask)?.yes }];
      case "picture": return [{ key, type: "picture", url: e.url, text: e.text }];
      case "plate": return [{ key, type: "plate", plate: e.plate, name: e.name, url: e.picture }];
      case "found": return [{ key, type: "found", found: e as unknown as Found }];
      case "job": return [{ key, type: "job", job: e.job }];
      case "print": return [{ key, type: "print", job: e.job, ticket: e.ticket }];
      default: return [];
    }
  });
}

const inputs = (p: { input?: unknown; arguments: string }): unknown => { if (p.input !== undefined) return p.input; try { return JSON.parse(p.arguments); } catch { return undefined; } };

const Pages = z.object({ results: z.array(z.object({ site: z.string(), title: z.string(), creator: z.string().nullable(), page: z.string().startsWith("https://") })) });
/** What a site search answered. It is kept as text, sometimes inside a part. */
function pages(content: unknown): z.infer<typeof Pages>["results"] {
  try {
    const text = typeof content === "string" ? content : Array.isArray(content) ? content.map((c: { content?: string }) => c.content ?? "").join("") : content;
    const r = Pages.safeParse(typeof text === "string" ? JSON.parse(text) : text);
    return r.success ? r.data.results : [];
  } catch { return []; }
}

/** The words and the cards, in the order they happened. */
export function lines(messages: readonly UIMessage[], news: News[]): Item[] {
  const calls = new Set(messages.flatMap((m) => m.parts.flatMap((p) => (p.type === "tool-call" ? [p.id] : []))));
  const after = new Map<string | null, News[]>();       // slider changes and stopped work follow whatever came before them
  let at: string | null = null;
  for (const e of news) {
    if (e.call && calls.has(e.call)) at = e.call;
    after.set(at, [...(after.get(at) ?? []), e]);
  }
  const said = new Map(messages.flatMap((m) => m.parts.flatMap((p) => (p.type === "tool-result" ? [[p.toolCallId, JSON.stringify(p.content)] as const] : []))));
  const sites = new Map(messages.flatMap((m) => m.parts.flatMap((p) => (p.type === "tool-result" ? [[p.toolCallId, p.content] as const] : []))));
  const out = messages.flatMap((m): Item[] => {
    if (m.role === "user") {
      const text = m.parts.flatMap((p) => (p.type === "text" && !p.content.startsWith("[App: ") ? [p.content] : [])).join("\n");
      const attachments = m.parts.flatMap((p) => (p.type === "image" ? [{ name: "photo", url: "value" in p.source ? p.source.value : null }] : p.type === "document" ? [{ name: "value" in p.source ? named(p.source.value) : "3D file" }] : []));
      return text || attachments.length ? [{ key: m.id, type: "user", text, attachments }] : [];
    }
    return m.parts.flatMap((p, i): Item[] => {
      if (p.type === "text" && p.content.trim()) return [{ key: `${m.id}-${i}`, type: "text", text: p.content }];
      if (p.type !== "tool-call") return [];
      if (p.name === "show") { const show = Show.safeParse(inputs(p)); return show.success ? [{ key: p.id, type: "show", show: show.data }] : []; }
      if (p.name === "search_model_sites") {              // these sites only let people download, except Thingiverse
        const results = pages(sites.get(p.id)).map((r) => ({ ...r, id: r.page, can_import: r.site === "thingiverse" }));
        return results.length ? [{ key: p.id, type: "found", found: { words: String((inputs(p) as { words?: unknown })?.words ?? ""), results, sites: [] } }] : [];
      }
      if (p.name === "remember") return said.get(p.id)?.includes("kept") ? [{ key: p.id, type: "learned", text: String((inputs(p) as { text?: unknown })?.text ?? "") }] : [];
      return cards(after.get(p.id) ?? []);
    });
  });
  return [...out, ...cards(after.get(null) ?? [])];
}

/** What was sent last, until the server is known to have it. If it never arrived it goes back into the box. */
const sentKey = (id: string) => `sent-${id}`;
type Sent = { text: string; files: Attachment[] };

/** One conversation. The server keeps it, so it can be opened on any device, even while Claude is still working. `again` opens it anew.
 * `at` is what the person has on screen, when that is more than the chat. */
export function useChat(id: string, again: () => void, box: string, at?: string) {
  const [news, setNews] = useState<News[]>([]);
  const [working, setWorking] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [gone, setGone] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [cut, setCut] = useState(false);
  const queries = useQueryClient();
  const [same] = useState(samePerson);         // an answer may end after someone else signed in
  const keep: typeof saveDraft = (key, value) => { if (same()) saveDraft(key, value); };
  const broken = useRef(false), left = useRef(false);
  // the server was away, or the line broke while it was up. A moment's rest, so a line that keeps breaking doesn't spin
  const mend = useCallback(async () => {
    while (!left.current && broken.current && !(await look())) {
      if (reach().away) return;                   // told again when it is back
      await new Promise((r) => setTimeout(r, 1200));
    }
    setTimeout(() => { if (!left.current && broken.current) again(); }, 1500);
  }, [again]);
  useBack(() => void mend());
  useEffect(() => { left.current = false; return () => { left.current = true; }; }, []);
  const [connection] = useState(() => line(() => { broken.current = true; void mend(); }, setCut));

  const reload = useCallback(() => api<{ events: News[] }>(`/api/maker/made?chat=${encodeURIComponent(id)}`)
    .then((r) => setNews(r.events), (e) => { if (e instanceof ApiError && [400, 404].includes(e.status)) setGone(true); else setError((e as Error).message); }), [id]);

  const chat = useTanStackChat({
    connection, threadId: id, persistence: true, queue: "drop",
    onCustomEvent: (type, data) => {
      const e = data as News;
      if (type === "working") setWorking(e.text);
      else if (type === "note") setNote(e.text);
      else if (["model", "ask", "answered", "picture", "plate", "found", "job", "print"].includes(type)) {
        setNews((o) => (o.some((x) => x.at === e.at && x.type === e.type && x.call === e.call) ? o : [...o, e]));      // a rejoined answer starts over
        if (type === "print" || type === "job") void queries.invalidateQueries({ queryKey: ["/api/jobs"] });
      }
    },
  });
  const busy = chat.isLoading || chat.sessionGenerating;
  const was = useRef(false);
  useEffect(() => {
    if (!busy) { setWorking(null); void reload(); }
    if (was.current && !busy) void queries.invalidateQueries();            // the page behind the chat may show something it changed
    was.current = busy;
  }, [busy, reload]);

  const items = useMemo(() => [...lines(chat.messages, news), ...(note ? [{ key: "note", type: "error" as const, text: note }] : [])], [chat.messages, news, note]);
  const send = async (text: string, files: Attachment[], on = at) => {
    if (reach().away) throw new ApiError(`Can't reach ${brand.name} right now. What you wrote is kept.`, 0);
    setNote(null); setError(null); setCut(false);
    keep(sentKey(id), { text, files } satisfies Sent);
    const content: ContentPart[] = [...files.map((f) => ({ type: f.photo ? "image" : "document", source: { type: "url", value: link(f) } }) as ContentPart), ...(text ? [{ type: "text", content: text } as ContentPart] : [])];
    void chat.sendMessage({ content }, on ? { body: { at: on } } : undefined);
  };

  // did the last message arrive? Only the server's own copy of the chat can tell
  useEffect(() => {
    if (chat.isHydrating || chat.isLoading || chat.error || !same()) return;
    const sent = draft<Sent | null>(sentKey(id), null);
    if (!sent) return;
    keep(sentKey(id), "");
    const last = chat.messages.findLast((m) => m.role === "user");
    const there = last?.parts.some((p) => p.type === "text" && p.content === sent.text) || (!sent.text && !!last);
    if (!there && !draft(box, "")) { keep(box, sent.text); keep(`${box}-files`, sent.files); }
  }, [id, box, chat.isHydrating, chat.isLoading, chat.error, chat.messages]);

  const opened = useRef(false);
  useEffect(() => {
    const first = waiting.get(id);
    if (!first || opened.current || chat.isHydrating) return;
    opened.current = true;
    waiting.delete(id);
    void send(first.text, first.files, first.at);
  });

  return {
    id, items, busy, cut: cut && !busy, ready: !chat.isHydrating, gone, working, error: broken.current ? null : error ?? chat.error?.message ?? null, send,
    /** Finish an answer that a restart cut off. */
    carryOn: async () => { await carryOn(id); again(); },
    stop: () => api("/api/chat/stop", { chat: id }).catch((e) => setError(e.message)),
    answer: async (ask: string, yes: boolean) => { await api("/api/maker/answer", { ask, yes }); },
    adjust: async (params: Record<string, unknown>) => { await api("/api/maker/adjust", { chat: id, params }); await reload(); },
    /** Go back to an earlier version. It becomes the newest one, so nothing is lost. */
    goBack: async (version: number) => { await api("/api/maker/open", { chat: id, from: `version:${version}` }); await reload(); },
  };
}

export type Chat = ReturnType<typeof useChat>;

/** Start a chat. Its page sends the first message as soon as it opens. */
const waiting = new Map<string, { text: string; files: Attachment[]; at?: string }>();
export const sayFirst = (chat: string, text: string) => { waiting.set(chat, { text, files: [] }); };
export async function begin(text: string, files: Attachment[], at?: string) {
  const { chat } = await api<{ chat: string }>("/api/maker/new", {});
  waiting.set(chat, { text, files, at });
  return chat;
}
