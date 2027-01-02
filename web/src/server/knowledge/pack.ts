import { type Actor, Akb, type Bundle, defineSchema, exportBundle, importBundle, type SchemaFile } from "@cleocode/akb-core";

/**
 * What Bambuly's knowledge is made of, and how the files in docs/knowledge become entries and back. The build script
 * (web/knowledge.ts) and the running server share this, so what was checked when it was made is what is installed.
 */

/** Installed servers read docs/knowledge/pack.json and refuse a format they don't know. Raise it only for a change old versions can't read: they then stay with what they have until they are updated. 2: problems, care and printers. */
export const FORMAT = 2;
export const PACKAGE = "bambuly-print-knowledge";

const text = { type: "string", minLength: 1, maxLength: 2000 }, list = { type: "array", items: { type: "string" } }, yes = { type: "boolean" };
const order = { type: "integer", minimum: 0, description: "Its place in the list" };
const sources = { "x-akb-relation": "link", description: "Where it comes from" };
const span = (minimum: number, maximum: number) => ({ type: ["array", "null"], items: { type: "number", minimum, maximum }, minItems: 2, maxItems: 2 });
/** {"process": {...}, "filament": {...}}: Bambu Studio's own names and values. The engine checks them against its list. */
const values = { type: "object", additionalProperties: { type: "object", additionalProperties: { type: ["string", "number", "boolean", "array"], items: { type: ["string", "number", "boolean"] } } } };

/** The tests in rust/calibrate. */
const TESTS = ["own", "layer", "size", "reach", "speed", "dry", "heat", "dynamics", "flow", "melt", "strings"];

export const schema: SchemaFile = defineSchema({
  name: "bambuly", version: "1.1.0", extends: "akb-core",
  names: { dates: "allow" },
  kinds: {
    print_rule: {
      description: "Settings to pick when a print fits the conditions", spaces: ["main", "user"], required: ["when", "set", "name"],
      fields: { order, when: { type: "object", additionalProperties: true }, leave: list, set: values, apply: yes, sure: { enum: ["high", "fair"] }, name: text, say: text, why: text, sources },
    },
    filament: {
      description: "What one kind of filament is for and what to watch", spaces: ["main", "user"], required: ["good_for"],
      fields: { order, good_for: text, watch_out: text, softens_c: { type: ["number", "null"] }, traits: { type: "object", additionalProperties: { type: "integer", minimum: 0, maximum: 3 } },
        ams: yes, hard_nozzle: yes, closed: yes, door: { type: ["string", "null"] }, sources },
    },
    filament_look: { description: "What is special about filaments such as silk", required: ["match", "say"], fields: { order, match: text, say: text } },
    filament_use: { description: "Something people print, and what it asks of a filament", required: ["label"], fields: { order, label: text, needs: { type: "object", additionalProperties: true }, likes: { type: "object", additionalProperties: true }, goal: text } },
    filament_trait: { description: "Something a filament is scored on", required: ["label"], fields: { order, label: text } },
    filament_pair: {
      description: "What happens where two filaments touch", required: ["a", "b", "say"], identity: ["a", "b"],
      fields: { order, a: text, b: text, stick: text, say: text, join: text, support: yes, how: text, measured: text, sources },
    },
    filament_line: {
      description: "What a maker says about printing one of its filaments", required: ["brand", "line", "material", "nozzle"], identity: ["brand", "line"],
      fields: {
        order, brand: text, line: text, material: text, bed_c: span(0, 130), source: text,
        nozzle: { type: "array", minItems: 1, items: { type: "object", required: ["c"], additionalProperties: false, properties: { speed: span(1, 1000), c: { ...span(150, 350), type: "array" } } } },
        dry: { type: ["object", "null"], additionalProperties: false, properties: { temp_c: { type: ["number", "null"], minimum: 30, maximum: 130 }, hours: { type: ["number", "null"], minimum: 0, maximum: 48 } } },
      },
    },
    print_setting: {
      description: "What a setting or habit does, and whether it is worth it", required: ["name", "do"],
      fields: { order, group: text, name: text, keys: list, do: text, why: text, verdict: { enum: ["yes", "depends", "no"] }, sources },
    },
    print_problem: {
      description: "Something that goes wrong, and what to try, likeliest first", required: ["name", "looks", "steps"],
      fields: {
        order, group: text, name: text, looks: text, words: list, sources,
        steps: { type: "array", minItems: 1, items: { type: "object", required: ["do"], additionalProperties: false, properties: { do: text, why: text, test: { enum: TESTS }, set: values, printers: list } } },
      },
    },
    printer_care: {
      description: "Something to do to look after a printer, and when", required: ["name", "do", "when"],
      fields: { order, when: { enum: ["new", "moved", "print", "week", "month", "quarter", "worn", "update"] }, name: text, do: text, why: text, days: { type: "integer", minimum: 1, maximum: 1000 }, printers: list, sources },
    },
    printer: {
      description: "A Bambu Lab printer in words", required: ["about"],
      fields: { order, about: text, good_for: text, watch_out: text, nozzle: text, screen: text, feeds: list, moves: text, sources },
    },
    printer_part: { description: "What a word for a part of a printer means", required: ["name", "say"], fields: { order, name: text, say: text, sources } },
    knowledge_source: { description: "Where something comes from", required: ["name"], fields: { order, name: text, kind: text, url: { type: ["string", "null"] } } },
    knowledge_version: { description: "Which version of the shipped knowledge this is", required: ["version"], fields: { version: text } },
    memory: { description: "Something to remember about a person", spaces: ["user"], required: ["text"], fields: { text: { type: "string", minLength: 3, maxLength: 240 } } },
    note: { description: "Something a person wants kept, in their own words", spaces: ["user"], required: ["body"], fields: { name: text, body: { type: "string", minLength: 3, maxLength: 4000 } } },
  },
});

/** The app itself. Only this may change what ships with Bambuly. */
export const APP: Actor = { id: "bambuly", kind: "system", audience: "restricted", spaces: ["main"] };

type Row = Record<string, unknown>;
export interface Files {
  rules: Row[]; pairs: Row[]; guide: Row[]; lines: Row[]; sources: Record<string, Row>;
  problems: Row[]; care: Row[]; printers: Row[]; parts: Row[];
  materials: { traits: Record<string, string>; materials: Row[]; kinds: Row[]; uses: Row[] };
}
export const NAMES = ["rules", "materials", "pairs", "guide", "sources", "lines", "problems", "care", "printers", "parts"] as const;

/** Readable names: AKB searches their words. */
const slug = (...s: unknown[]) => s.map((x) => String(x).toLowerCase().replace(/\+/g, " plus ").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "")).join(".");
const SOURCE = "source.", SOURCED = new Set(["print_rule", "filament", "filament_pair", "print_setting", "print_problem", "printer_care", "printer", "printer_part"]);
/** AKB takes no version in a title, and "SUNLU PETG 2.0" reads like one. The entry itself has the name in full. */
const plain = (title: unknown) => String(title).replace(/(\d)\.(\d)/g, "$1 $2");

export function toBundle(f: Files, version: string, say: string): Bundle {
  const entries: Bundle["entries"] = [];
  const add = (kind: string, key: string, title: unknown, order: number, row: Row) => {
    const { id: _, ...data } = row;
    if (Array.isArray(data.sources)) data.sources = data.sources.map((s) => SOURCE + String(s));
    entries.push({ key, kind, title: plain(title), audience: "public", data: { ...data, order } as Bundle["entries"][number]["data"] });
  };
  Object.entries(f.sources).forEach(([id, r], i) => add("knowledge_source", SOURCE + id, r.name, i, r));
  Object.entries(f.materials.traits).forEach(([id, label], i) => add("filament_trait", `trait.${id}`, label, i, { label }));
  f.materials.uses.forEach((r, i) => add("filament_use", `use.${String(r.id)}`, r.label, i, r));
  f.materials.materials.forEach((r, i) => add("filament", `filament.${slug(r.id)}`, r.id, i, r));
  f.materials.kinds.forEach((r, i) => add("filament_look", `look.${slug(r.match)}`, r.match, i, r));
  f.pairs.forEach((r, i) => add("filament_pair", `pair.${slug(r.a)}-${slug(r.b)}`, `${String(r.a)} with ${String(r.b)}`, i, r));
  f.guide.forEach((r, i) => add("print_setting", `setting.${String(r.id)}`, r.name, i, r));
  f.rules.forEach((r, i) => add("print_rule", `rule.${String(r.id)}`, r.name, i, r));
  f.lines.forEach((r, i) => add("filament_line", `line.${slug(r.brand, r.line)}`, `${String(r.brand)} ${String(r.line)}`, i, r));
  f.problems.forEach((r, i) => add("print_problem", `problem.${String(r.id)}`, r.name, i, r));
  f.care.forEach((r, i) => add("printer_care", `care.${String(r.id)}`, r.name, i, r));
  f.printers.forEach((r, i) => add("printer", `printer.${String(r.id)}`, `Bambu Lab ${String(r.id).toUpperCase()}`, i, r));
  f.parts.forEach((r, i) => add("printer_part", `part.${String(r.id)}`, r.name, i, r));
  entries.push({ key: "about.version", kind: "knowledge_version", title: "Version", audience: "public", data: { version } });
  return { akb: "1.0", package: { name: PACKAGE, version, description: say, locked: true }, entries } as Bundle;
}

/** The files the engine reads, from what is in force in the store. */
export function toFiles(b: Pick<Bundle, "entries">): Files {
  const of = (kind: string) => b.entries.filter((e) => e.kind === kind).map((e) => {
    const { order, ...d } = e.data as Row & { order: number };
    if (SOURCED.has(kind)) d.sources = ((d.sources ?? []) as string[]).map((s) => s.slice(SOURCE.length));      // AKB drops an empty list
    return { order, id: e.key.slice(e.key.indexOf(".") + 1), title: e.title, d };
  }).sort((a, z) => a.order - z.order);
  const rows = (kind: string) => of(kind).map((x) => x.d), named = (kind: string) => of(kind).map((x) => ({ id: x.id, ...x.d }));
  return {
    rules: named("print_rule"), pairs: rows("filament_pair"), guide: named("print_setting"), lines: rows("filament_line"),
    problems: named("print_problem"), care: named("printer_care"), printers: named("printer"), parts: named("printer_part"),
    sources: Object.fromEntries(of("knowledge_source").map((x) => [x.id, x.d])),
    materials: { traits: Object.fromEntries(of("filament_trait").map((x) => [x.id, String(x.d.label)])), materials: of("filament").map((x) => ({ id: x.title, ...x.d })), kinds: rows("filament_look"), uses: named("filament_use") },
  };
}

/** Put a pack in, all of it or nothing. What it no longer has goes; people's own knowledge is in other spaces and isn't looked at. */
export async function install(kb: Akb, pack: Bundle) {
  if (pack.package?.name !== PACKAGE || !pack.package.locked || !pack.digest) throw new Error("that is not Bambuly's knowledge");
  if (pack.entries.some((e) => e.space && e.space !== "main")) throw new Error("the pack has things that aren't for everyone");
  const { plan, result } = await importBundle(kb, APP, pack, { prune: true, conflicts: "theirs", reason: `version ${pack.package.version}` });
  if (result && result.status !== "published") throw new Error("the pack could not be put in force");
  return plan;
}
export const shared = (kb: Akb, version: string) => exportBundle(kb, APP, { name: PACKAGE, version, spaces: ["main"], locked: true });
