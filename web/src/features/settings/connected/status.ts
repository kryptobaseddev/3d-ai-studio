import type { AgentRow, DeviceRow } from "../../../lib/connected";
import { ago } from "../../../lib/text";

export type Row = { kind: "agent"; it: AgentRow } | { kind: "device"; it: DeviceRow };
export type State = "active" | "quiet" | "never" | "trouble";
const WEEK = 7 * 86400;
const past = (at: number) => Date.now() / 1000 - at;

/** Whether something is really used, and the words for it. An agent's app also calls just to see what there is; only using a tool counts. */
export function status(r: Row): { is: State; now: boolean; says: string } {
  if (r.kind === "device") return { is: past(r.it.seen) < WEEK ? "active" : "quiet", now: r.it.here || past(r.it.seen) < 300, says: r.it.here ? "This one" : past(r.it.seen) < 300 ? "In use now" : `Used ${ago(r.it.seen)}` };
  const a = r.it;
  if (a.until === 0) return { is: "trouble", now: false, says: "Sign-in ended" };
  if (!a.seen) return { is: "never", now: false, says: "Never connected" };
  if (!a.used) return { is: "never", now: false, says: "Connected, never used" };
  if (past(a.used) < 300) return { is: "active", now: true, says: "In use now" };
  return { is: past(a.used) < WEEK ? "active" : "quiet", now: false, says: `Used ${ago(a.used)}` };
}

/** Short enough to read out loud, and enough to tell two of the same name apart. */
export const short = (id: string) => id.replace(/[^a-z0-9]/gi, "").slice(0, 6).toUpperCase();
export const program = (a: AgentRow) => (a.app ? `${a.app}${a.version ? ` ${a.version}` : ""}` : a.site ?? "Key");
export const lastUse = (r: Row) => (r.kind === "device" ? r.it.seen : r.it.used ?? 0);
