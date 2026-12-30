import { z } from "zod";

/**
 * Controls the agent puts together inside an answer: facts, a before-and-after, a printer, settings to pick, and buttons.
 * The agent chooses the parts; every part is drawn by our own components, so an answer can never bring its own code.
 * Shared by the server, which offers it as a tool, and the page, which draws it.
 */
const word = z.string().trim().min(1).max(60);
const hex = z.string().regex(/^#[0-9a-fA-F]{6}$/);
const one = z.union([z.string().max(200), z.number(), z.boolean()]);

export const Field = z.object({
  name: z.string().regex(/^[A-Za-z][A-Za-z0-9_]{0,40}$/).describe("with `live`, the setting's own name on the current model"),
  label: word,
  type: z.enum(["color", "choice", "number", "text", "switch"]),
  value: one.optional().describe("what it starts at; a color is #rrggbb"),
  choices: z.array(z.object({ value: z.string().min(1).max(60), label: word })).min(1).max(12).optional()
    .describe("for choice. For color, the swatches to offer, such as the colors loaded now: value is #rrggbb"),
  min: z.number().optional(), max: z.number().optional(), unit: z.string().max(12).optional(),
});
export type Field = z.infer<typeof Field>;

export const Show = z.object({
  title: z.string().trim().max(90).optional().describe("the question or what this is, in a few words"),
  facts: z.array(z.object({ label: word, value: z.string().max(90), color: hex.optional() })).max(8).optional(),
  compare: z.array(z.number().int().positive()).length(2).optional().describe("two versions of this chat's model to show side by side, older first"),
  printer: z.string().max(60).optional().describe("a saved printer's name, to show what it is doing, live"),
  fields: z.array(Field).max(8).optional(),
  live: z.boolean().optional().describe("true when every field is a setting of the current model: it changes as they move it, without you"),
  buttons: z.array(z.object({
    label: word,
    say: z.string().max(300).optional().describe("the message it sends for them; default is the label"),
    does: z.enum(["send", "save_file"]).optional().describe("save_file downloads the current model; default send"),
  })).max(5).optional().describe("the likeliest first"),
}).refine((s) => s.buttons?.length || s.fields?.length || s.facts?.length || s.compare || s.printer, "give at least one part to show")
  .refine((s) => !s.fields?.length || s.live || s.buttons?.length, "fields that are not live need a button to send them")
  .refine((s) => (s.fields ?? []).every((f) => f.type !== "choice" || f.choices), "a choice needs choices")
  .refine((s) => (s.fields ?? []).every((f) => f.type !== "color" || (f.choices ?? []).every((c) => hex.safeParse(c.value).success)), "color swatches are #rrggbb");
export type Show = z.infer<typeof Show>;

/** What a press sends: the button's words, then what was picked. */
export function said(button: { label: string; say?: string }, fields: Field[], v: Record<string, unknown>): string {
  const picked = fields.flatMap((f) => {
    const x = v[f.name];
    if (x === undefined || x === "") return [];
    const name = f.choices?.find((c) => c.value.toLowerCase() === String(x).toLowerCase())?.label;
    const value = f.type === "switch" ? (x ? "yes" : "no") : name && name !== x ? `${name} (${x})` : `${x}${f.unit ? ` ${f.unit}` : ""}`;
    return [`${f.label}: ${value}`];
  });
  return [button.say ?? button.label, ...picked].join("\n");
}
