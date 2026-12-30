import { z } from "zod";

export const Spool = z.object({
  id: z.number(), key: z.string(), material: z.string(), color: z.string(), more_colors: z.array(z.string()), clear: z.boolean(),
  brand: z.string().nullable(), name: z.string().nullable(), net_g: z.number(), empty_g: z.number(), empty_guessed: z.boolean(), left_g: z.number(), low: z.boolean(),
  location: z.string().nullable(), dried_at: z.number().nullable(), bambu_tag: z.boolean(), archived: z.boolean(),
  in_printer: z.object({ printer: z.string(), slot: z.string(), sure: z.number() }).nullable(),
});
export type Spool = z.infer<typeof Spool>;
export const Slot = z.object({
  slot: z.string(), label: z.string(), present: z.boolean(), material: z.string().nullable(), color: z.string().nullable(), more_colors: z.array(z.string()), name: z.string().nullable(),
  uuid: z.string().nullable(), humidity: z.number().nullable(), can_dry: z.boolean().nullable(), spool: z.number().nullable(), maybe: z.array(z.number()),
});
export type Slot = z.infer<typeof Slot>;
export const PrinterView = z.object({ name: z.string(), seen: z.number(), slots: z.array(Slot) });
export type PrinterView = z.infer<typeof PrinterView>;
export const Question = z.object({ print: z.number(), printer: z.string(), title: z.string(), at: z.number(), done: z.number(), spools: z.array(z.number()) });
export type Question = z.infer<typeof Question>;
export const Data = z.object({ spools: z.array(Spool), printers: z.array(PrinterView), low: z.array(z.number()), questions: z.array(Question), address: z.string().nullable() });
export type Data = z.infer<typeof Data>;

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
