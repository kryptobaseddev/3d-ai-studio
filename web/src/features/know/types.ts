import { z } from "zod";
import { load } from "../../lib/api";

const Source = z.object({ name: z.string(), url: z.string().nullable() });
export type Source = z.infer<typeof Source>;
const Range = z.array(z.number().nullable()).nullable();
export const Material = z.object({
  id: z.string(), good_for: z.string(), watch_out: z.string(), softens_c: z.number(), traits: z.record(z.string(), z.number()), ams: z.boolean(), hard_nozzle: z.boolean(), door: z.string().nullable(), sources: z.array(Source),
  makers: z.array(z.object({ brand: z.string(), line: z.string(), nozzle_c: Range, bed_c: Range, dry: z.object({ temp_c: z.number(), hours: z.number().nullable() }).nullable() })),
});
export type Material = z.infer<typeof Material>;
export const Pair = z.object({ a: z.string(), b: z.string(), stick: z.enum(["well", "some", "no"]).nullable(), say: z.string(), join: z.string().optional(), support: z.boolean(), how: z.string().optional(), measured: z.string().optional(), sources: z.array(Source) });
export type Pair = z.infer<typeof Pair>;
const Setting = z.object({ id: z.string(), group: z.string(), name: z.string(), do: z.string(), why: z.string(), verdict: z.enum(["yes", "depends", "no"]), sources: z.array(Source) });
export type Setting = z.infer<typeof Setting>;
const Machine = z.object({ id: z.string(), name: z.string().default(""), about: z.string(), good_for: z.string(), watch_out: z.string(), nozzle: z.string(), screen: z.string(), feeds: z.array(z.string()), moves: z.string(), sources: z.array(Source),
  bed: z.array(z.number()).nullish(), bed_max: z.number().optional(), nozzle_max: z.number().optional(), open: z.boolean().optional(), measures: z.array(z.string()).default([]), flow: z.string().optional(), starts: z.boolean().optional() });
export type Machine = z.infer<typeof Machine>;
export const guide = load("/api/know", z.object({
  materials: z.array(Material), traits: z.record(z.string(), z.string()).default({}), kinds: z.array(z.object({ match: z.string(), say: z.string() })).default([]),
  uses: z.array(z.object({ id: z.string(), label: z.string() })).default([]), pairs: z.array(Pair).default([]), settings: z.array(Setting).default([]), printers: z.array(Machine).default([]), parts: z.array(z.object({ id: z.string(), name: z.string(), say: z.string() })).default([]),
}));

const Fit = z.object({ material: z.string(), suits: z.boolean(), lacks: z.array(z.string()), prints_here: z.boolean(), good_for: z.string(), watch_out: z.string() });
export const Spool = z.object({
  spool: z.number().nullable(), material: z.string(), brand: z.string().nullish(), line: z.string().nullish(), name: z.string().nullish(), color: z.string().nullish(), left_g: z.number().nullish(),
  loaded: z.boolean(), printer: z.string().nullish(), label: z.string().nullish(), location: z.string().nullish(),
});
export type Spool = z.infer<typeof Spool>;
export const Choice = z.object({ goal: z.string().nullable(), now: Fit.nullable(), fine: z.boolean(), best: z.array(Fit), spools: z.array(Spool) });

/** Several words as a person says them: heat, sun and water. */
export const and = (words: string[]) => words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`;
