import { z } from "zod";

export const FINISHES = ["standard", "matte", "silk", "metallic", "sparkle", "marble", "wood", "glow", "clear", "split", "gradient"] as const;
export const Finish = z.enum(FINISHES);
export type Finish = z.infer<typeof Finish>;
export const FINISH: Record<Finish, string> = { standard: "Standard", matte: "Matte", silk: "Silk", metallic: "Metallic", sparkle: "Sparkle", marble: "Marble", wood: "Wood", glow: "Glows in the dark",
  clear: "See-through", split: "Colors side by side", gradient: "Color changes along it" };

const Span = z.tuple([z.number(), z.number()]);
/** Printing advice. From easy/brands.py for a type, or as typed off the box for a spool. */
export const Print = z.object({ nozzle: z.array(z.object({ c: Span, speed: Span.nullish() })).nullish(), bed_c: Span.nullish(), dry: z.object({ temp_c: z.number(), hours: z.number().nullish() }).nullish() });
export type Print = z.infer<typeof Print>;

const Color = z.object({ name: z.string(), hex: z.array(z.string()), finish: Finish, old: z.boolean() });
export const Catalog = z.object({ brands: z.array(z.object({ brand: z.string(), lines: z.array(z.object({
  line: z.string(), material: z.string(), finish: Finish, empty_g: z.number().nullable(), print: Print.nullable(), colors: z.array(Color) })) })) });
export type Catalog = z.infer<typeof Catalog>;
export const Found = z.object({ brand: z.string().nullable(), line: z.string().nullable(), material: z.string(), name: z.string().nullable(), color: z.string(), more_colors: z.array(z.string()), finish: Finish,
  net_g: z.number(), empty_g: z.number().nullable(), label: Print.nullish() });
export type Found = z.infer<typeof Found>;
export const Finds = z.object({ code: z.string().nullable(), found: z.array(Found), spool: z.number().nullable() });
export type Finds = z.infer<typeof Finds>;

export const Spool = z.object({
  id: z.number(), key: z.string(), material: z.string(), color: z.string(), more_colors: z.array(z.string()), finish: Finish, label: Print.nullable(), print: Print,
  brand: z.string().nullable(), line: z.string().nullable(), name: z.string().nullable(), net_g: z.number(), empty_g: z.number(), empty_guessed: z.boolean(), left_g: z.number(), low: z.boolean(),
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

export const titleOf = (s: Pick<Spool, "brand" | "line" | "material" | "name">) => {
  const kind = !s.line ? s.material : s.line.toUpperCase().includes(s.material.split("-")[0]!) ? s.line : `${s.material} ${s.line}`;
  return [s.brand ?? "Unknown brand", kind, s.name].filter(Boolean).join(" ");
};
const plain = (s: string | null | undefined) => (s ?? "").toLowerCase().replace("grey", "gray").replace(/[^a-z0-9+]/g, "");
export const same = (a: string | null | undefined, b: string | null | undefined) => plain(a) !== "" && plain(a) === plain(b);
/** How far apart two #RRGGBB colors are. */
export const near = (a: string, b: string) => [1, 3, 5].reduce((n, i) => n + (parseInt(a.slice(i, i + 2), 16) - parseInt(b.slice(i, i + 2), 16)) ** 2, 0);
type Loose = { nozzle?: { c: unknown[] | null }[] | null; bed_c?: unknown[] | null; dry?: { temp_c: unknown; hours?: unknown } | null };
export const printText = (p: Loose) => {
  const all = (p.nozzle ?? []).flatMap((n) => n.c ?? []).map(Number);
  return [all.length > 0 && `${Math.min(...all)} to ${Math.max(...all)} °C`, p.bed_c && `bed ${p.bed_c.join(" to ")} °C`, p.dry && `dry at ${p.dry.temp_c} °C${p.dry.hours ? ` for ${p.dry.hours} h` : ""}`].filter(Boolean).join(", ");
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
