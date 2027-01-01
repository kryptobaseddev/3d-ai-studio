/** The address that opens GitHub's own form with its boxes filled in. The names are the ids in .github/ISSUE_TEMPLATE, checked by tests/reports.test.mjs. */
export type Kind = "problem" | "idea";
export type Values = Record<string, string>;

/** Short facts come first, so they are never what is cut. `last` is the box that takes what didn't fit. */
export const FORMS: Record<Kind, { file: string; must: string[]; short: string[]; long: string[]; last: string }> = {
  problem: { file: "problem.yml", must: ["happened", "expected"], short: ["version", "where", "printer", "browser"], long: ["happened", "expected", "steps", "details"], last: "details" },
  idea: { file: "idea.yml", must: ["want", "why"], short: [], long: ["want", "why", "how"], last: "how" },
};
/** The words on GitHub's form, so people find the same box there. */
export const LABEL: Values = {
  title: "Title", happened: "What happened?", expected: "What did you expect instead?", steps: "How can we make it happen too?", version: "Version or date",
  where: "Where does Bambuly run?", printer: "Printer model and firmware", browser: "Browser and device", details: "Details or logs",
  want: "What do you want to do?", why: "Why, and what gets in the way now?", how: "How could it work?",
};

/** What is typed so far. `got`: the details were loaded once, so a box that is empty now was emptied. `v.title` is only there once someone changed it. */
export interface Draft { kind: Kind; look: boolean; add: boolean; got: boolean; v: Values }
export const FACTS = [...FORMS.problem.short, "details"];

/** A report as an agent left it. The text may be anyone's: only the boxes of the form are taken from it, and the app adds the rest. */
export interface Prepared { kind: Kind; add: boolean; v: Values }
export const HELPED = "An agent helped to write this.";
export function begin({ kind, add, v }: Prepared): Draft {
  const names = FORMS[kind].long.filter((n) => n !== "details"), first = names[0]!;
  return { kind, add, look: false, got: false, v: { ...Object.fromEntries(["title", ...names].map((n) => [n, v[n] ?? ""])), [first]: `${v[first] ?? ""}\n\n${HELPED}` } };
}

/** Worth a word before they go on: someone may stop reading halfway. Lines count too, or a short text could still be a long page. */
export function long(kind: Kind, v: Values) {
  const all = ["title", ...FORMS[kind].long].filter((n) => n !== "details").map((n) => v[n] ?? "").join("\n");
  return all.length > 1500 || all.split("\n").length > 40;
}

/** The boxes as they are now. The page, the last look, the address, the copy and the file all use this, so what isn't shown can't be sent. */
export const boxes = ({ kind, add, v }: Pick<Draft, "kind" | "add" | "v">): Values =>
  Object.fromEntries(["title", ...FORMS[kind].long, ...FORMS[kind].short].map((n) => [n,
    n === "title" ? v.title ?? titled(v[FORMS[kind].long[0]!] ?? "") : FACTS.includes(n) && !add ? "" : v[n] ?? ""]));

/** Loaded details go only into empty boxes, and nowhere when they were turned off in the meantime. Null: they could not be loaded. */
export const fill = (d: Draft, facts: Values | null): Draft =>
  !d.add || !facts ? d : { ...d, got: true, v: { ...d.v, ...Object.fromEntries(Object.entries(facts).filter(([n]) => !d.v[n]?.trim())) } };

export const MOST = 3000;            // longer addresses get lost when GitHub asks someone to sign in first
export const MORE = " (continued in the last box)";
const LEAST = 300;                   // what each box may count on, so one long box can't push the others out

const size = (name: string, v: string) => new URLSearchParams({ [name]: v }).toString().length + 1;

/** The address, and what didn't fit in it: to be pasted at the end of the form's last box. */
export function link(repo: string, kind: Kind, values: Values): { url: string; rest: string } {
  const { file, short, long } = FORMS[kind], q = new URLSearchParams({ template: file }), rest: string[] = [];
  const boxes = ["title", ...short, ...long].filter((n) => values[n]?.trim()).map((name) => ({ name, text: values[name]!, size: size(name, values[name]!) }));
  const url = () => `${repo}/issues/new?${q}`;
  boxes.forEach(({ name, text, size: whole }, i) => {
    const room = MOST - url().length - boxes.slice(i + 1).reduce((n, b) => n + Math.min(b.size, LEAST), 0);
    if (whole <= room) { q.set(name, text); return; }
    const letters = Array.from(text);           // never half an emoji
    let fits = 0, not = letters.length;
    while (not - fits > 1) { const k = (fits + not) >> 1; if (size(name, letters.slice(0, k).join("") + MORE) <= room) fits = k; else not = k; }
    q.set(name, letters.slice(0, fits).join("") + MORE);
    rest.push(`${LABEL[name]} (continued)\n${letters.slice(fits).join("")}`);
  });
  return { url: url(), rest: rest.join("\n\n") };
}

/** Everything as text, to paste by hand. */
export const asText = (kind: Kind, values: Values) =>
  ["title", ...FORMS[kind].long.filter((n) => n !== FORMS[kind].last), ...FORMS[kind].short, FORMS[kind].last].filter((n) => values[n]?.trim()).map((n) => `${LABEL[n]}\n${values[n]}`).join("\n\n");

/** A first title: the start of what they wrote. */
export function titled(text: string) {
  const line = Array.from(text.trim().split("\n")[0]!.replace(/\s+/g, " "));
  return line.length > 80 ? line.slice(0, 79).join("").trimEnd() + "…" : line.join("");
}
