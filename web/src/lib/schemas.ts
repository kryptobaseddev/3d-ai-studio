import { z } from "zod";
import { load } from "./api";

// What the server sends, checked on arrival. Unknown extra fields are ignored.

export const Slot = z.object({
  unit: z.number(), slot: z.number(), kind: z.number().nullish(), label: z.string(), loaded: z.boolean(), active: z.boolean().nullish(),
  material: z.string().nullish(), name: z.string().nullish(), color: z.string().nullish(), filament: z.string().nullish(), remaining_percent: z.number().nullish(),
});
export type Slot = z.infer<typeof Slot>;

export const Live = z.object({
  online: z.boolean().nullish(), state: z.string(), state_text: z.string(), busy: z.boolean(), job: z.string().nullable(),
  progress_percent: z.number().nullable(), minutes_left: z.number().nullable(), layer: z.number().nullable(), layers: z.number().nullable(),
  temps: z.record(z.string(), z.tuple([z.number(), z.number().nullable()])), speed: z.string().nullable(), light: z.string().nullable(),
  developer_mode: z.boolean().nullable(), plate_check: z.boolean().nullish(), storage_help: z.string().nullish(), filaments: z.array(Slot),
  problems: z.array(z.object({ code: z.string(), help: z.string() })),
  filament_units: z.array(z.object({ unit: z.number(), kind: z.number().nullish(), zones: z.array(z.object({ slots: z.array(z.number()).nullable(), humidity_percent: z.number().nullable(), drying_minutes_left: z.number().nullable() })) })),
});
export type Live = z.infer<typeof Live>;

export const Saved = z.object({ name: z.string(), model: z.string(), called: z.string().nullish(), starts: z.boolean().default(true), allow_start: z.boolean() });
export type Saved = z.infer<typeof Saved>;
export const printers = load("/api/printers", z.object({ printers: z.array(Saved), materials: z.array(z.string()) }));

/** Every printer at a glance, from one light request. */
export const Glance = z.object({ name: z.string(), online: z.boolean(), busy: z.boolean(), state: z.string(), state_text: z.string(), job: z.string().nullable(), progress_percent: z.number().nullable(), minutes_left: z.number().nullable(), problems: z.number() });
export type Glance = z.infer<typeof Glance>;
export const now = { ...load("/api/printers/now", z.object({ printers: z.array(Glance) })),
  refetchInterval: (q: { state: { data?: { printers: Glance[] } } }) => (q.state.data?.printers.some((p) => p.busy || !p.online) ? 5_000 : 12_000) };

export const Found = z.object({ printers: z.array(z.object({ saved: z.boolean(), name: z.string(), serial: z.string(), host: z.string(), model: z.string().nullable() })) });
export type Found = z.infer<typeof Found>["printers"][number];

const Ask = z.object({ ticket: z.string(), printer: z.string(), warning: z.string().nullish(), filament: z.object({ label: z.string().nullish(), material: z.string().nullish(), color: z.string().nullish() }).nullish(),
  filaments: z.array(z.object({ filament: z.number(), wants: z.string(), slot: z.array(z.number()), label: z.string(), color: z.string().nullish(), near: z.boolean() })).optional() });
export type Ask = z.infer<typeof Ask>;
/** Settings a person changed, on top of the usual ones. */
export const Changes = z.object({ process: z.record(z.string(), z.string()).default({}), filament: z.record(z.string(), z.string()).default({}), fins: z.record(z.string(), z.string()).default({}) });
export type Changes = z.infer<typeof Changes>;
const Advice = z.object({ id: z.string(), name: z.string(), say: z.string(), why: z.string(), sources: z.array(z.object({ name: z.string(), url: z.string().nullable() })) });
/** A setting that was picked for the shape of a model, or an idea for it. */
export type Advice = z.infer<typeof Advice>;
export const Job = z.object({
  advice: z.object({ used: z.array(Advice), off: z.array(Advice), ideas: z.array(Advice) }).nullish(),
  adjustable: z.boolean().default(false),
  ready_sliced: z.boolean().default(false),         // came here sliced: printed as it is, with no model to change
  job: z.string(), name: z.string(), note: z.string(), source: z.string(), printer: z.string(), material: z.string(), goal: z.string(), made: z.number(), size_mm: z.array(z.number()),
  slice: z.object({ sliced: z.boolean(), reason: z.string().nullish(), print_time: z.string().nullish(), filament_g: z.number().nullish(),
    slicer: z.string().nullish(), time_parts: z.array(z.object({ what: z.string(), seconds: z.number() })).optional() }),
  files: z.object({ preview: z.string().nullish() }), settings: z.object({ process: z.string(), filament: z.string() }),
  asked: z.object({ brand: z.string().nullish(), slicer: z.string().optional(), fins: z.boolean(), pull: z.array(z.number()).nullish(), own_fins: z.array(z.array(z.array(z.number()))).optional() }).nullish(), fins: z.object({ fins: z.number(), braces: z.number().nullish(), own: z.number().optional(), file: z.boolean().optional() }).nullish(), tuned_for: z.string().nullish(),
  colors: z.array(z.object({ filament: z.number(), color: z.string(), material: z.string(), tuned_for: z.string().nullish(), grams: z.number().nullish() })).optional(),
  color_cost: z.object({ changes: z.number(), minutes: z.number().optional(), grams: z.number().optional() }).nullish(),
  changes: Changes.optional(), issues: z.array(z.string()), warnings: z.array(z.string()).default([]), waiting: Ask.nullish(), hidden: z.boolean(),
});
export type Job = z.infer<typeof Job>;
export const jobs = load("/api/jobs", z.object({ jobs: z.array(Job) }));

/** The two slicers. The app sets up OrcaSlicer itself, and uses it only for the printers it works with. */
const Slicer = z.object({ ready: z.boolean(), version: z.string().nullish(),
  orcaslicer: z.object({ ready: z.boolean(), possible: z.boolean(), ours: z.boolean(), version: z.string().nullish(), printers: z.array(z.string()), state: z.string(), text: z.string() }) });
export type Slicer = z.infer<typeof Slicer>;
export const slicer = load("/api/slicer", Slicer);
export const home = load("/api/home", z.object({
  goals: z.record(z.string(), z.object({ label: z.string(), about: z.string() })), materials: z.array(z.string()), brands: z.array(z.string()), models: z.array(z.string()),
  printers: z.array(Saved), downloads: z.array(z.object({ name: z.string() })), can_open_studio: z.boolean(), can_open_connect: z.boolean(), slicer: Slicer,
}));

export const PrintSearch = z.object({
  upload: z.string().optional(), download: z.string().optional(), printer: z.string().optional(), material: z.string().optional(), goal: z.string().optional(),
  job: z.string().optional(),           // a print to make again with other choices
});
export const Uploaded = z.object({ upload: z.string(), sliced: z.boolean().default(false) });
