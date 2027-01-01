import { ArrowCounterClockwise, MagnifyingGlass, SlidersHorizontal, Trash, WarningCircle } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useDeferredValue, useId, useState } from "react";
import { createPortal } from "react-dom";
import { z } from "zod";
import { call, load } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Changes } from "../../lib/schemas";
import { Button, ErrorNote, Field, Sheet, Skeleton, useHelp } from "../../ui";
import { ScrollRow } from "../../ui/ScrollRow";

const Value = z.string().nullable();
const Row = z.object({
  kind: z.enum(["process", "filament", "fins"]), key: z.string(), name: z.string(), group: z.string(), type: z.string(), usual: Value, easy: z.boolean(),
  help: z.string().optional(), unit: z.string().optional(), choices: z.array(z.string()).optional(), min: z.number().optional(), max: z.number().optional(), whole: z.boolean().optional(),
});
type Row = z.infer<typeof Row>;
const Checked = z.object({ changes: Changes, warnings: z.array(z.string()) });
const Kept = z.object({ name: z.string(), printer: z.string(), material: z.string(), goal: z.string(), brand: z.string().nullable(), changes: Changes, can_undo: z.boolean() });
type Kept = z.infer<typeof Kept>;
const saved = load("/api/print-settings/saved", z.object({ saved: z.array(Kept) }));

export interface Setup { printer: string; material: string; goal: string; brand: string | null }
export const none: Changes = { process: {}, filament: {}, fins: {} };
export const count = (c: Changes) => Object.keys(c.process).length + Object.keys(c.filament).length + Object.keys(c.fins).length;

const words = (v: string) => { const s = v.replace(/[_-]/g, " ").replace(/\((\w+)\)/, ", $1").trim(); return s[0].toUpperCase() + s.slice(1); };
const bare = (r: Row, v: string | null) => (r.type === "percent" ? v?.replace(/%$/, "") : v) ?? "";

/** Every print and filament setting. The button says how many are changed; the sheet holds the rest. */
export function Tune({ setup, changes, onChange }: { setup: Setup; changes: Changes; onChange: (c: Changes, from?: Kept) => void }) {
  const [open, setOpen] = useState(false);
  const n = count(changes);
  return <>
    <Button className="wide" icon={<SlidersHorizontal size={20} aria-hidden />} onClick={() => setOpen(true)}>{n ? `Print settings, ${n} changed` : "Print settings"}</Button>
    {/* outside the form it is opened from, because it has a form of its own */}
    {open && createPortal(<Sheet wide title="Print settings" onClose={() => setOpen(false)}><Inside setup={setup} changes={changes} onChange={onChange} /></Sheet>, document.body)}
  </>;
}

/** The settings themselves. `each`: only those one model on a plate can have for itself. */
export function Inside({ setup, changes, onChange, each }: { setup: Setup; changes: Changes; onChange: (c: Changes, from?: Kept) => void; each?: boolean }) {
  const [q, setQ] = useState("");
  const [group, setGroup] = useState("main");
  const { data, error } = useQuery({ queryKey: ["/api/print-settings", setup, !!each], staleTime: Infinity, retry: false,
    queryFn: async () => (await call(z.object({ settings: z.array(Row) }), "/api/print-settings", { ...setup, every: true, each })).settings });
  const now = useQuery({ queryKey: ["/api/print-settings/check", setup, changes], placeholderData: (d) => d, retry: false, enabled: count(changes) > 0 && !each,
    queryFn: () => call(Checked, "/api/print-settings/check", { ...setup, changes }) });
  const find = useDeferredValue(q).toLowerCase().split(/\s+/).filter(Boolean);
  if (error) return <ErrorNote>{error.message}</ErrorNote>;
  if (!data) return <Skeleton rows={6} height={52} />;
  const mine = (r: Row) => r.key in changes[r.kind];
  const rows = data.filter((r) => find.length ? find.every((w) => `${r.name} ${r.key.replace(/_/g, " ")} ${r.group} ${r.help ?? ""}`.toLowerCase().includes(w))
    : group === "main" ? r.easy : group === "changed" ? mine(r) : r.group === group);
  const n = count(changes);
  const tabs = [["main", "Main"], ...(n ? [["changed", `Changed ${n}`]] : []), ...[...new Set(data.map((r) => r.group))].map((g) => [g, g])];
  const put = async (r: Row, v: string | null) => {
    const { [r.key]: _, ...rest } = changes[r.kind];
    const next = { ...changes, [r.kind]: v === null ? rest : { ...rest, [r.key]: v } };
    onChange(v === null ? next : (await call(Checked, "/api/print-settings/check", { ...setup, each, changes: next })).changes);
  };
  return <>
    {!each && <Sets setup={setup} changes={changes} onChange={onChange} />}
    <div className="p-search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search all settings" placeholder={`Search ${data.length} settings`} value={q} onChange={(e) => setQ(e.target.value)} /></div>
    {!find.length && <ScrollRow label="Kinds of setting">{tabs.map(([id, name]) => <button key={id} type="button" aria-pressed={group === id} onClick={() => setGroup(id)}>{name}</button>)}</ScrollRow>}
    {n > 0 && <ErrorNote>{now.error?.message}</ErrorNote>}
    {n > 0 && now.data?.warnings.map((w) => <p key={w} className="warn" role="status"><WarningCircle size={20} aria-hidden /><span>{w}</span></p>)}
    {!rows.length && <p className="soft">{find.length ? "No setting matches." : "Nothing changed."}</p>}
    {(["process", "filament", "fins"] as const).map((k) => { const some = rows.filter((r) => r.kind === k); return some.length > 0 && <section key={k} className="tune">
      <h3>{k === "process" ? "Print" : k === "fins" ? "Snap-off fins" : setup.material}</h3>
      {some.map((r) => <One key={r.key + (changes[k][r.key] ?? "")} r={r} value={changes[k][r.key]} put={(v) => put(r, v)} />)}
    </section>; })}
    {n > 0 && <div><Button icon={<ArrowCounterClockwise size={20} aria-hidden />} onClick={() => { onChange(none); setGroup("main"); }}>Put everything back</Button></div>}
  </>;
}

function One({ r, value, put }: { r: Row; value?: string; put: (v: string | null) => Promise<void> }) {
  const id = useId();
  const [v, setV] = useState(bare(r, value ?? r.usual));
  const save = useAction(put);
  const { button, note } = useHelp(r.name, r.help, id + "h");
  const send = () => { if (v !== bare(r, value ?? r.usual)) void save.run(v.trim() === "" ? null : v.trim()); };
  const p = { id, "aria-describedby": r.help ? id + "h" : undefined };
  const unit = r.type === "percent" ? "%" : r.unit;
  const usual = r.usual === null ? "Automatic" : r.type === "yes_no" ? (r.usual === "1" ? "on" : "off") : r.type === "choice" ? words(r.usual) : r.usual;
  return (
    <div className={value === undefined ? "tune-row" : "tune-row changed"}>
      <div className="label"><label htmlFor={id}>{r.name}</label>{button}</div>
      <div className="tune-set">
        {value !== undefined && <button type="button" className="why" aria-label={`Put ${r.name} back to ${usual}`} title={`Back to ${usual}`} onClick={() => void save.run(null)}><ArrowCounterClockwise size={18} aria-hidden /></button>}
        {r.type === "yes_no" ? <input {...p} type="checkbox" role="switch" checked={v === "1"} disabled={save.busy} onChange={(e) => { const x = e.target.checked ? "1" : "0"; setV(x); void save.run(x); }} />
          : r.type === "choice" ? <select {...p} value={v} disabled={save.busy} onChange={(e) => { setV(e.target.value); void save.run(e.target.value); }}>
            {!r.choices?.includes(v) && <option value={v}>{v ? words(v) : "Automatic"}</option>}{r.choices?.map((c) => <option key={c} value={c}>{words(c)}</option>)}</select>
          : <span className="unit"><input {...p} type="text" inputMode={r.min !== undefined && r.min < 0 ? "text" : "decimal"} autoComplete="off" aria-invalid={!!save.error} placeholder="Auto" value={v}
            onChange={(e) => setV(e.target.value)} onBlur={send} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); send(); } }} />{unit && <i>{unit}</i>}</span>}
      </div>
      {note}
      <ErrorNote>{save.error}</ErrorNote>
    </div>
  );
}

/** Settings kept under a name, for this printer and filament. */
function Sets({ setup, changes, onChange }: { setup: Setup; changes: Changes; onChange: (c: Changes, from?: Kept) => void }) {
  const qc = useQueryClient();
  const { data } = useQuery(saved);
  const [on, setOn] = useState("");
  const [name, setName] = useState<string>();
  const may = useMay()("settings");
  const fits = data?.saved.filter((s) => s.printer.toUpperCase() === setup.printer.toUpperCase() && s.material === setup.material) ?? [];
  const at = fits.find((s) => s.name === on);
  const fresh = () => qc.invalidateQueries({ queryKey: saved.queryKey });
  const keep = useAction(async (as: string) => { await call(z.object({ name: z.string() }), "/api/print-settings/save", { ...setup, name: as, changes }); await fresh(); setOn(as.split(/\s+/).join(" ").trim()); setName(undefined); });
  const undo = useAction(async (s: Kept) => { const r = await call(Kept.omit({ can_undo: true }), "/api/print-settings/undo", { name: s.name }); await fresh(); onChange(r.changes, { ...r, can_undo: false }); });
  const drop = useAction(async (s: Kept) => { await call(z.object({ removed: z.boolean() }), "/api/print-settings/delete", { name: s.name }); setOn(""); await fresh(); });
  const [sure, setSure] = useState(false);
  const edited = at && JSON.stringify(at.changes) !== JSON.stringify(changes);
  if (!fits.length && !(may && count(changes))) return null;
  return (
    <div className="stack">
      <div className="row">
        {fits.length > 0 && <select className="tune-sets" aria-label="My settings" value={at ? on : ""} onChange={(e) => { const s = fits.find((x) => x.name === e.target.value); setOn(s?.name ?? ""); setSure(false); onChange(s?.changes ?? none, s); }}>
          <option value="">Usual settings</option>{fits.map((s) => <option key={s.name}>{s.name}</option>)}</select>}
        {may && edited && <Button busy={keep.busy} onClick={() => void keep.run(at.name)}>Update {at.name}</Button>}
        {may && count(changes) > 0 && name === undefined && (!at || edited) && <Button kind={at ? "quiet" : "plain"} onClick={() => setName("")}>Save as</Button>}
        {may && at?.can_undo && !edited && <Button kind="quiet" busy={undo.busy} onClick={() => void undo.run(at)}>Undo last save</Button>}
        {may && at && !edited && (sure ? <Button kind="danger" busy={drop.busy} onClick={() => void drop.run(at).then(() => setSure(false))}>Delete {at.name}?</Button>
          : <Button kind="quiet" aria-label={`Delete ${at.name}`} icon={<Trash size={20} aria-hidden />} onClick={() => setSure(true)} />)}
      </div>
      {name !== undefined && <form className="stack" onSubmit={(e) => { e.preventDefault(); e.stopPropagation(); void keep.run(name); }}>
        <Field label="Name">{(id) => <input id={id} type="text" required maxLength={60} autoFocus value={name} onChange={(e) => setName(e.target.value)} />}</Field>
        <div className="row"><Button kind="main" type="submit" busy={keep.busy}>Save</Button><Button kind="quiet" onClick={() => setName(undefined)}>Cancel</Button></div></form>}
      <ErrorNote>{keep.error ?? undo.error ?? drop.error}</ErrorNote>
    </div>
  );
}
