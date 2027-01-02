import type { DatabaseSync } from "node:sqlite";
import type { TokenUsage } from "@tanstack/ai";
import { costsMoved, costsToMove } from "./ai/store.server";
import { engine } from "./engine.server";
import type { Person } from "./rights";

/** What one model read and wrote, in tokens. `hour`: written to the cache for an hour instead of five minutes. */
interface Used { model: string; in: number; write: number; hour?: number; cached: number; out: number }
interface Spent { what: "chat" | "search"; used: Used[]; searches?: number; chat?: string; about?: string; ref?: string }

/** Write down what a call to Claude used. The engine knows the prices and keeps the list (rust/maker/src/costs.rs). Nobody waits for it. */
export function spent(who: Person, s: Spent) {
  void engine("/private/costs", { for: who, body: s, signal: AbortSignal.timeout(10_000) }).catch((e) => console.error(`a cost was not kept: ${(e as Error).name}`));
}

/** A model that steps in for another is paid at its own price, and says so in the list of tries. */
export function usedBy(model: string, u: TokenUsage): Used[] {
  const d = u.promptTokensDetails, cached = d?.cachedTokens ?? 0, write = d?.cacheWriteTokens ?? 0, hour = d?.cacheWrite1hTokens ?? 0;
  const tries = (u.providerUsageDetails as { iterations?: { model?: string; inputTokens: number; outputTokens: number; cacheCreationInputTokens: number; cacheReadInputTokens: number }[] } | undefined)?.iterations;
  if (tries?.some((t) => t.model)) return tries.map((t) => ({ model: t.model ?? model, in: t.inputTokens, write: t.cacheCreationInputTokens, cached: t.cacheReadInputTokens, out: t.outputTokens }));
  return [{ model, in: u.promptTokens - cached - write, write: write - hour, hour, cached, out: u.completionTokens }];
}

/** Versions before this list kept one sum for each chat. Those sums are its first lines. */
export function moveOld(accounts: DatabaseSync) {
  const old = costsToMove();
  if (!old) return;
  const home = new Map((accounts.prepare('select id, home from "user"').all() as { id: string; home: string | null }[]).map((u) => [u.id, u.home || u.id]));
  const chats = old.flatMap((c) => (home.has(c.person) ? [{ chat: c.id, about: c.title, home: home.get(c.person), at: c.at / 1000, usd: c.usd }] : []));
  void engine("/private/costs/before", { for: "nobody", body: { chats }, signal: AbortSignal.timeout(30_000) }).then(costsMoved, (e) => console.error(`old costs wait for the next start: ${(e as Error).name}`));
}
