export interface Spool {
  id: number; key: string; material: string; color: string; more_colors: string[]; clear: boolean;
  brand: string | null; name: string | null; net_g: number; empty_g: number; empty_guessed: boolean; left_g: number; low: boolean;
  location: string | null; dried_at: number | null; bambu_tag: boolean; archived: boolean;
  in_printer: { printer: string; slot: string; sure: number } | null;
}
export interface Slot {
  slot: string; label: string; present: boolean; material: string | null; color: string | null; more_colors: string[]; name: string | null;
  uuid: string | null; humidity: number | null; can_dry: boolean | null; spool: number | null; maybe: number[];
}
export interface PrinterView { name: string; seen: number; slots: Slot[] }
export interface Question { print: number; printer: string; title: string; at: number; done: number; spools: number[] }
export interface Data { spools: Spool[]; printers: PrinterView[]; low: number[]; questions: Question[]; address: string | null }

export const titleOf = (s: Spool) => {
  const name = s.name?.toUpperCase().includes(s.material) ? s.name : [s.material, s.name].filter(Boolean).join(" ");
  return `${s.brand ?? "Unknown brand"} ${name}`;
};
export const grams = (g: number) => (g >= 1000 ? `${+(g / 1000).toFixed(2)} kg` : `${Math.round(g)} g`);
export const ago = (t: number) => {
  const m = Math.round((Date.now() / 1000 - t) / 60);
  return m < 2 ? "just now" : m < 90 ? `${m} minutes ago` : m < 2880 ? `${Math.round(m / 60)} hours ago` : `${Math.round(m / 1440)} days ago`;
};
export const isIn = (s: Spool) => (s.in_printer?.sure ? s.in_printer : null);
export const placeOf = (s: Spool, d: Data) => {
  const w = isIn(s);
  if (!w) return s.location ?? "Not in a printer";
  return `${w.printer}, ${(d.printers.find((p) => p.name === w.printer)?.slots.find((x) => x.slot === w.slot)?.label ?? w.slot).toLowerCase()}`;
};
