import { z } from "zod";
import { load } from "../../lib/api";

/** What the engine says about optimizing (rust/app/src/features/calibrate.rs). Steps, words and answers all come from there. */
const Option = z.object({ value: z.number(), label: z.string() });
export const Step = z.object({
  id: z.string(), name: z.string(), why: z.string(), look: z.string().nullish(), done: z.string().nullish(), none: z.string().nullish(), state: z.enum(["todo", "made", "printing", "look", "failed", "done", "skipped"]), round: z.number(),
  job: z.string().nullish(), say: z.string().nullish(), options: z.array(Option).optional(), slopes: z.array(Option).optional(), bridges: z.array(Option).optional(), labels: z.record(z.string(), z.string()).optional(),
  choices: z.array(z.object({ id: z.string(), label: z.string(), about: z.string().optional() })).optional(), fields: z.array(z.object({ id: z.string(), label: z.string(), expected: z.number() })).optional(),
  todo: z.array(z.object({ id: z.string(), name: z.string(), do: z.string() })).optional(), measures: z.array(z.string()).optional(), dry: z.object({ temp_c: z.number(), hours: z.number().nullish() }).nullish(),
  slice: z.object({ print_time: z.string().nullish(), filament_g: z.number().nullish() }).nullish(),
  now: z.object({ online: z.boolean(), busy: z.boolean(), state_text: z.string(), progress_percent: z.number().nullish(), minutes_left: z.number().nullish() }).nullish(),
});
export type Step = z.infer<typeof Step>;
const Filament = z.object({ name: z.string(), material: z.string(), color: z.string().nullish(), label: z.string().nullish() }).nullish();
export const Run = z.object({ id: z.string(), kind: z.enum(["printer", "filament"]), printer: z.string(), model: z.string(), model_name: z.string().nullish(), starts: z.boolean(), filament: Filament, with: Filament, at: z.number(), over: z.boolean(), said: z.string().nullish(), steps: z.array(Step) });
export type Run = z.infer<typeof Run>;
export const run = (id: string) => ({ ...load(`/api/optimize/run?id=${encodeURIComponent(id)}`, Run),
  refetchInterval: (q: { state: { data?: Run } }) => (q.state.data && q.state.data.steps[q.state.data.at]?.state === "printing" ? 5_000 : 20_000) });

const Brief = z.object({ id: z.string(), kind: z.enum(["printer", "filament"]), printer: z.string(), filament: Filament, made: z.number(), progress: z.object({ done: z.number(), of: z.number(), over: z.boolean() }) });
export type Brief = z.infer<typeof Brief>;
const Measured = z.object({ key: z.string(), printer: z.string(), material: z.string().nullish(), filament: z.string().nullish(), undo: z.boolean(), facts: z.record(z.string(), z.unknown()).nullish(),
  settings: z.array(z.object({ name: z.string(), value: z.union([z.string(), z.number(), z.array(z.union([z.string(), z.number()]))]), unit: z.string().nullish() })) });
export type Measured = z.infer<typeof Measured>;
const Machine = z.object({ key: z.string(), name: z.string(), bed: z.array(z.number()), bed_max: z.number(), nozzle_max: z.number(), open: z.boolean(), starts: z.boolean(), slices: z.boolean() });
/** `machines` are all the printers the app knows. */
export const optimize = load("/api/optimize", z.object({ runs: z.array(Brief), measured: z.array(Measured), machines: z.array(Machine) }));

const Task = z.object({ id: z.string(), when: z.string(), name: z.string(), do: z.string(), why: z.string().optional(), days: z.number().optional(), last: z.number().nullish(), days_left: z.number().nullish() });
export type Task = z.infer<typeof Task>;
export const Care = z.object({ printers: z.array(z.object({ printer: z.string(), model: z.string(), due: z.number(), tasks: z.array(Task) })) });
export const care = load("/api/care", Care);

const Fix = z.object({ do: z.string(), why: z.string().optional(), test: z.string().optional(), printers: z.array(z.string()).optional(), helped: z.object({ yes: z.number(), no: z.number() }) });
export type Fix = z.infer<typeof Fix>;
const Problem = z.object({ id: z.string(), group: z.string(), name: z.string(), looks: z.string(), words: z.array(z.string()).default([]), steps: z.array(Fix) });
export type Problem = z.infer<typeof Problem>;
export const problems = load("/api/problems", z.object({ problems: z.array(Problem) }));

/** Steps that a printer measures as a whole. The others are about one filament. */
export const OF_PRINTER = ["own", "size", "reach", "speed", "layer"];
