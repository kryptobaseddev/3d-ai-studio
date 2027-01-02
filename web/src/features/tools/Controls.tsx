import { Minus, Plus } from "@phosphor-icons/react";
import { useEffect, useId, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { sendModel } from "../../lib/upload";
import { Choices, ErrorNote, Field, Switch, useHelp } from "../../ui";
import { ScrollRow } from "../../ui/ScrollRow";
import type { Param } from "./catalog";
import { Swatches, useLoaded } from "./Swatches";
import "./controls.css";

export type Values = Record<string, unknown>;

/** What the form starts with: the given values, or each setting's usual one. */
export const start = (params: Param[], given: Values = {}): Values => Object.fromEntries(params.map((p) => {
  const x = given[p.name] ?? (p.default || p.example || p.default);
  return [p.name, p.type === "list" && Array.isArray(x) ? x.join("\n") : x ?? (p.type === "bool" ? false : "")];
}));

/** What the form holds, as the engine wants it. Throws a sentence when something needed is empty. */
export function filled(params: Param[], v: Values): Values {
  const out: Values = {};
  for (const p of params) {
    const x = v[p.name];
    if (x === "" || x == null) { if (p.required) throw Error(`Fill in ${p.label}.`); if (p.type === "text" && p.default) out[p.name] = ""; continue; }
    out[p.name] = p.type === "number" || p.type === "integer" ? Number(x) : p.type === "list" ? String(x).split("\n").map((s) => s.trim()).filter(Boolean) : x;
  }
  return out;
}

const isFont = (p: Param) => p.type === "choice" && /(^|_)font$/.test(p.name);
const FILES = ["image", "model", "svg", "logo", "audio"];
const kindOf = (p: Param) => p.advanced ? "more" : p.moves ? "place" : p.type === "color" ? "colors" : p.type === "number" || p.type === "integer" ? "size"
  : FILES.includes(p.type) || p.type === "text" || p.type === "list" || isFont(p) ? "words" : "style";

/** The settings of a design, a template or a model from the chat. More than a handful are sorted into tabs, so each is a tap away. */
export function Controls({ params, value, onChange }: { params: Param[]; value: Values; onChange: (name: string, x: unknown) => void }) {
  const used = params.filter((p) => p.type !== "items" && Object.entries(p.show_if ?? {}).every(([k, ok]) => ok.includes(value[k])));
  const of = (k: string) => used.filter((p) => kindOf(p) === k);
  const words = of("words"), files = words.filter((p) => FILES.includes(p.type)).length;
  const tabs = [{ id: "words", name: !files ? "Words" : files === words.length ? "File" : "Content" }, { id: "style", name: "Style" }, { id: "size", name: "Size" }, { id: "place", name: "Position" },
    { id: "colors", name: "Colors" }, { id: "more", name: "More" }].filter((t) => of(t.id).length);
  const [tab, setTab] = useState("");
  const now = tabs.find((t) => t.id === tab) ?? tabs[0];
  const base = useId();
  const few = used.length <= 4;
  const show = (list: Param[]) => list.map((p) => <Control key={p.name} p={p} value={value[p.name]} set={(x) => onChange(p.name, x)} />);
  if (few || !now) return <div className="settings">{show([...used].sort((a, b) => Number(!!a.advanced) - Number(!!b.advanced)))}</div>;
  const step = (e: KeyboardEvent) => {
    const way = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!way) return;
    e.preventDefault();
    const next = tabs[(tabs.indexOf(now) + way + tabs.length) % tabs.length];
    setTab(next.id); document.getElementById(base + next.id)?.focus();
  };
  return <>
    <div className="tabs" role="tablist" aria-label="Settings" onKeyDown={step}>{tabs.map((t) => <button key={t.id} id={base + t.id} type="button" role="tab"
      aria-selected={t === now} aria-controls={base} tabIndex={t === now ? 0 : -1} onClick={() => setTab(t.id)}>{t.name}</button>)}</div>
    <div className={`settings of-${now.id}`} role="tabpanel" id={base} aria-labelledby={base + now.id}>{show(of(now.id))}</div>
  </>;
}

/** Lettering, each shown in itself. The files are the ones the model is cut from. */
export function Fonts({ p, value, set }: { p: Param; value: unknown; set: (v: unknown) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => { ref.current?.querySelector("[aria-pressed=true]")?.scrollIntoView({ inline: "center", block: "nearest" }); }, []);
  return <div ref={ref} className="fonts"><style>{p.choices!.map((c) => `@font-face{font-family:"cut-${c.value}";src:url(/api/tools/font?id=${c.value});font-display:swap}`).join("")}</style>
    <b>{p.label}</b><ScrollRow label={p.label}>{p.choices!.map((c) => <button key={c.value} type="button" aria-pressed={c.value === value} style={{ fontFamily: `"cut-${c.value}"` }} onClick={() => set(c.value)}>{c.label}</button>)}</ScrollRow></div>;
}

/** How many of something: a button for one less and one for one more. */
const isCount = (p: Param) => p.type === "integer" && !p.unit && p.min != null && p.max != null && p.max - p.min <= 20;
function Count({ p, value, set }: { p: Param; value: unknown; set: (v: unknown) => void }) {
  const id = useId(), n = Number(value);
  const { button, note } = useHelp(p.label, p.help, id + "h");
  return <div className="size count"><span className="label"><label htmlFor={id}>{p.label}</label>{button}</span>
    <span className="steps"><button type="button" aria-label={`${p.label}, one less`} disabled={n <= p.min!} onClick={() => set(Math.max(p.min!, n - 1))}><Minus size={18} aria-hidden /></button>
      <input id={id} aria-describedby={p.help ? id + "h" : undefined} required={p.required} type="number" inputMode="numeric" min={p.min!} max={p.max!} step={1} value={String(value)} onChange={(e) => set(e.target.value)} />
      <button type="button" aria-label={`${p.label}, one more`} disabled={n >= p.max!} onClick={() => set(Math.min(p.max!, n + 1))}><Plus size={18} aria-hidden /></button></span>
    {note}</div>;
}

/** A few short choices all fit as buttons. Longer lists are a dropdown. */
const fits = (c: { label: string }[]) => c.length <= 5 || (c.length <= 8 && c.reduce((n, x) => n + x.label.length, 0) <= 70);

/** A size on one line: its name, a slider, and a box to type in. */
function Size({ p, value, set }: { p: Param; value: unknown; set: (v: unknown) => void }) {
  const id = useId();
  const { button, note } = useHelp(p.label, p.help, id + "h");
  return <div className="size"><span className="label"><label htmlFor={id}>{p.label}</label>{button}</span>
    <input type="range" tabIndex={-1} aria-hidden style={{ "--at": Math.min(1, Math.max(0, (Number(value) - p.min!) / (p.max! - p.min! || 1))) } as CSSProperties} min={p.min!} max={p.max!} step={p.step ?? (p.type === "integer" ? 1 : "any")} value={Number(value)} onChange={(e) => set(e.target.value)} />
    <span className="amount"><input id={id} aria-describedby={p.help ? id + "h" : undefined} required={p.required} type="number" inputMode="decimal" min={p.min!} max={p.max!} step={p.type === "integer" ? 1 : "any"} value={String(value)} onChange={(e) => set(e.target.value)} />{p.unit && <small>{p.unit}</small>}</span>
    {note}</div>;
}

/** Runs `work` with the newest values as someone moves a setting. One at a time; values it can't keep up with are skipped. */
export function useLiveWork<T>(work: (v: T) => Promise<unknown>) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const s = useRef<{ next?: { v: T }; timer?: ReturnType<typeof setTimeout>; running: boolean; gone: boolean }>({ running: false, gone: false });
  const fn = useRef(work);
  fn.current = work;
  useEffect(() => { const r = s.current; r.gone = false; return () => { r.gone = true; clearTimeout(r.timer); r.timer = undefined; }; }, []);
  const go = async () => {
    const r = s.current;
    if (r.running) return;
    r.running = true;
    while (r.next && !r.gone) {
      const { v } = r.next;
      r.next = undefined;
      try { await fn.current(v); setError(null); } catch (e) { if (!r.next) setError((e as Error).message); }
    }
    r.running = false;
    setBusy(false);
  };
  return {
    busy, error,
    push: (v: T, wait = 250) => { const r = s.current; r.next = { v }; setBusy(true); r.timer ??= setTimeout(() => { r.timer = undefined; void go(); }, wait); },
    drop: () => { const r = s.current; r.next = undefined; clearTimeout(r.timer); r.timer = undefined; if (!r.running) setBusy(false); },
  };
}

const Paint = ({ p, value, set }: { p: Param; value: unknown; set: (v: unknown) => void }) => <Swatches label={p.label} value={String(value || "#ff6b35")} options={useLoaded()} set={set} />;

function Control({ p, value, set }: { p: Param; value: unknown; set: (v: unknown) => void }) {
  const up = useAction(async (f: File | undefined) => {
    if (!f) return;
    set(p.type === "model" ? await sendModel(f) : (await api<{ upload: string }>("/api/tools/upload", f)).upload);
  });
  if (p.type === "bool") return <Switch label={p.label} help={p.help} checked={!!value} onChange={set} />;
  const number = p.type === "number" || p.type === "integer";
  if (isCount(p)) return <Count p={p} value={value} set={set} />;
  if (number && p.min != null && p.max != null) return <Size p={p} value={value} set={set} />;
  if (p.type === "color") return <Paint p={p} value={value} set={set} />;
  if (isFont(p)) return <Fonts p={p} value={value} set={set} />;
  if (p.type === "choice" && fits(p.choices!)) return <Choices label={p.label} value={String(value)} options={p.choices!} onChange={set} />;
  return (
    <Field label={p.unit ? `${p.label} (${p.unit})` : p.label} help={p.help}>
      {(id, h) => {
        const common = { id, "aria-describedby": h, required: p.required };
        if (p.type === "choice") return <select {...common} value={String(value)} onChange={(e) => set(p.choices!.find((c) => String(c.value) === e.target.value)?.value)}>{p.choices?.map((c) => <option key={String(c.value)} value={String(c.value)}>{c.label}</option>)}</select>;
        if (p.type === "list") return <textarea {...common} rows={3} placeholder="One per line" value={String(value)} onChange={(e) => set(e.target.value)} />;
        if (["image", "model", "svg", "logo", "audio"].includes(p.type)) return <>
          <label className="btn">{up.busy ? "Loading" : value ? "Change the file" : "Choose a file"}<input id={id} aria-describedby={h} type="file" accept={p.type === "model" ? undefined : p.accept ?? undefined} onChange={(e) => void up.run(e.target.files?.[0])} /></label>
          {!!value && <p className="help">{String(value)}</p>}<ErrorNote>{up.error}</ErrorNote></>;
        return <input {...common} type={number ? "number" : "text"} step={number ? (p.type === "integer" ? 1 : "any") : undefined} min={p.min ?? undefined} max={p.max ?? undefined} value={String(value ?? "")} onChange={(e) => set(e.target.value)} />;
      }}
    </Field>
  );
}
