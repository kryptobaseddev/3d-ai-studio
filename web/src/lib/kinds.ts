/** What people can hear about, for the server and the screen alike. The engine notices most of it (rust/printers/src/notices.rs). */
export const KINDS = {
  finished: { group: "prints", needs: "prints" }, stopped: { group: "prints", needs: "prints" }, paused: { group: "prints", needs: "prints" },
  started: { group: "prints", needs: "prints" }, layer: { group: "prints", needs: "prints" }, percent: { group: "prints", needs: "prints" }, minutes: { group: "prints", needs: "prints" },
  lost: { group: "printer", needs: "prints" }, problem: { group: "printer", needs: "prints" }, low: { group: "printer", needs: "prints" },
  humidity: { group: "printer", needs: "prints" }, dried: { group: "printer", needs: "prints" },
  ready: { group: "own", needs: null }, yes: { group: "own", needs: null },
  signin: { group: "app", needs: null }, backup: { group: "app", needs: "admin" }, update: { group: "app", needs: "admin" },
} as const;
export type Kind = keyof typeof KINDS;
export const ALL = Object.keys(KINDS) as [Kind, ...Kind[]];

/** These are on when a limit is chosen: the engine tells when any of them is passed, and each person hears of their own. 0 is off. */
export const LIMITS = { percent: [25, 50, 75, 90], minutes: [60, 30, 10], humidity: [40, 50, 60] } as const;
export type Limit = keyof typeof LIMITS;
export const isLimit = (k: Kind): k is Limit => k in LIMITS;
/** Sent in quiet hours too, unless the person turned that off. */
export const URGENT: readonly Kind[] = ["paused", "stopped", "lost"];

export interface Choices {
  on: Kind[]; percent: number; minutes: number; humidity: number;
  quiet: { on: boolean; from: string; to: string; urgent: boolean }; zone: string;
  /** Printers they don't want to hear about, so a new one is heard. */
  without: string[];
}
export const has = (c: Choices, k: Kind) => (isLimit(k) ? c[k] > 0 : c.on.includes(k));
