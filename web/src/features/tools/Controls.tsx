import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { ErrorNote, Field, Switch } from "../../ui";
import type { Param } from "./catalog";
import "./controls.css";

export type Values = Record<string, unknown>;

/** What the form starts with: the given values, or each setting's usual one. */
export const start = (params: Param[], given: Values = {}): Values => Object.fromEntries(params.map((p) => {
  const x = given[p.name] ?? p.default;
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

/** The settings of a design, a template or a model from the chat. The less used ones fold away. */
export function Controls({ params, value, onChange }: { params: Param[]; value: Values; onChange: (name: string, x: unknown) => void }) {
  const used = params.filter((p) => Object.entries(p.show_if ?? {}).every(([k, ok]) => ok.includes(value[k])));
  const main = used.filter((p) => !p.advanced), more = used.filter((p) => p.advanced);
  const show = (p: Param) => <Control key={p.name} p={p} value={value[p.name]} set={(x) => onChange(p.name, x)} />;
  return <>{main.map(show)}{more.length > 0 && <details open={!main.length || undefined}><summary>More choices</summary><div className="stack">{more.map(show)}</div></details>}</>;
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

function Control({ p, value, set }: { p: Param; value: unknown; set: (v: unknown) => void }) {
  const up = useAction(async (f: File | undefined) => {
    if (!f) return;
    set((await api<{ upload: string }>(p.type === "model" ? "/api/upload" : "/api/tools/upload", f)).upload);
  });
  if (p.type === "bool") return <Switch label={p.label} help={p.help} checked={!!value} onChange={set} />;
  const number = p.type === "number" || p.type === "integer";
  const step = p.step ?? (p.type === "integer" ? 1 : undefined);
  const slider = number && p.min != null && p.max != null;
  return (
    <Field label={p.unit ? `${p.label} (${p.unit})` : p.label} help={p.help}>
      {(id, h) => {
        const common = { id, "aria-describedby": h, required: p.required };
        if (p.type === "choice") return <select {...common} value={String(value)} onChange={(e) => set(p.choices!.find((c) => String(c.value) === e.target.value)?.value)}>{p.choices?.map((c) => <option key={String(c.value)} value={String(c.value)}>{c.label}</option>)}</select>;
        if (p.type === "list") return <textarea {...common} rows={3} placeholder="One per line" value={String(value)} onChange={(e) => set(e.target.value)} />;
        if (p.type === "color") return <input {...common} type="color" value={String(value || "#ff6b35")} onChange={(e) => set(e.target.value)} />;
        if (["image", "model", "svg", "audio"].includes(p.type)) return <>
          <label className="btn">{up.busy ? "Loading" : value ? "Change the file" : "Choose a file"}<input id={id} aria-describedby={h} type="file" accept={p.accept ?? undefined} onChange={(e) => void up.run(e.target.files?.[0])} /></label>
          {!!value && <p className="help">{String(value)}</p>}<ErrorNote>{up.error}</ErrorNote></>;
        if (slider) return <div className="slide"><input type="range" tabIndex={-1} aria-hidden min={p.min!} max={p.max!} step={step ?? "any"} value={Number(value)} onChange={(e) => set(e.target.value)} />
          <input {...common} type="number" inputMode="decimal" min={p.min!} max={p.max!} step={p.type === "integer" ? 1 : "any"} value={String(value)} onChange={(e) => set(e.target.value)} /></div>;
        return <input {...common} type={number ? "number" : "text"} step={number ? (p.type === "integer" ? 1 : "any") : undefined} min={p.min ?? undefined} max={p.max ?? undefined} value={String(value ?? "")} onChange={(e) => set(e.target.value)} />;
      }}
    </Field>
  );
}
