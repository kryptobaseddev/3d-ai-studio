import { z } from "zod";
import { load } from "../../lib/api";

const Sums = z.object({ usd: z.number().nullable(), credits: z.number().nullable(), usd_sure: z.number().nullable(), credits_sure: z.number().nullable(), times: z.number() });
export type Sums = z.infer<typeof Sums>;
const Summary = z.object({
  total: Sums, first: z.number().nullable(), what: z.array(Sums.extend({ what: z.string() })),
  times: z.array(z.object({ at: z.number(), usd: z.number(), credits: z.number() })),
  chats: z.array(Sums.extend({ chat: z.string(), title: z.string().nullable(), agent: z.string().nullable(), about: z.string().nullable() })).optional(),
  people: z.array(Sums.extend({ home: z.string() })).optional(),
});
export type Summary = z.infer<typeof Summary>;
const Entry = z.object({
  id: z.number(), at: z.number(), home: z.string(), service: z.enum(["claude", "meshy"]), what: z.string(), chat: z.string().nullable(), about: z.string().nullable(), agent: z.string().nullable(),
  model: z.string().nullable(), usd: z.number(), credits: z.number(), sure: z.number(), fresh: z.number(), written: z.number(), cached: z.number(), answered: z.number(), searches: z.number(), calls: z.number(),
});
export type Entry = z.infer<typeof Entry>;
export const Entries = z.object({ entries: z.array(Entry), more: z.boolean() });

export interface Asked { from?: number; to?: number; chat?: string; all?: boolean }
export const query = ({ from, to, chat, all }: Asked) => new URLSearchParams(Object.entries({ from, to, chat, who: all ? "all" : undefined }).flatMap(([k, v]) => (v === undefined ? [] : [[k, String(v)]]))).toString();
export const summary = (q: Asked) => load(`/api/costs?${query(q)}`, Summary);
export const left = { ...load("/api/costs/left", z.object({ claude: z.boolean(), meshy: z.boolean(), left: z.number().nullable() })), staleTime: 60_000 };

/** A month as its first moment and the next one's, in this device's time. `said` is like 2027-01. */
export function month(said?: string) {
  const [y, m] = said?.split("-").map(Number) ?? [], now = new Date();
  const start = new Date(y ?? now.getFullYear(), m ? m - 1 : now.getMonth(), 1), end = new Date(start.getFullYear(), start.getMonth() + 1, 1);
  return { start, end, from: start.getTime() / 1000, to: end.getTime() / 1000 };
}
export const monthKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;

/** Less than a cent is still something. */
export const dollars = (n: number | null) => (n && n < 0.01 ? "under $0.01" : new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" }).format(n ?? 0));
export const number = (n: number | null) => new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 }).format(n ?? 0);
export const credits = (n: number | null, sure: number | null = 1) => `${sure ? "" : "about "}${number(n)} credit${n === 1 ? "" : "s"}`;
/** Both, as far as there is any. */
export const both = (s: Pick<Sums, "usd" | "credits" | "credits_sure">) => [...(s.usd || !s.credits ? [dollars(s.usd)] : []), ...(s.credits ? [credits(s.credits, s.credits_sure)] : [])].join(" + ");

const WHAT: Record<string, string> = { chat: "Chat", before: "Chat, earlier", search: "Model search", camera: "Plate check", shape: "3D shape", picture: "Picture" };
export const named = (what: string) => WHAT[what] ?? what[0]!.toUpperCase() + what.slice(1).replaceAll("_", " ").replace(/\b(to) 3d\b/, "$1 3D");
