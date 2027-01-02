import { CaretRight, Printer } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { api, call } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { printers, type Saved } from "../../lib/schemas";
import { Button, Choices, Empty, ErrorNote, Field, Options, Page, Skeleton } from "../../ui";
import { useLive } from "../printers/live";
import { optimize, Run, type Brief, type Measured } from "./data";
import "./optimize.css";

export interface Ask { printer?: string; what?: "printer" | "filament"; slot?: string; only?: string }

/** Where a run starts, and what the earlier ones found out. */
export function Optimize({ ask }: { ask: Ask }) {
  const { data, error } = useQuery(printers), { data: d } = useQuery(optimize);
  const [name, setName] = useState(ask.printer);
  const may = useMay()("settings"), all = data?.printers ?? [], p = all.find((x) => x.name === name) ?? all[0];
  const going = d?.runs.filter((r) => !r.progress.over) ?? [];
  return (
    <Page title="Optimize">
      <ErrorNote>{error?.message}</ErrorNote>
      {!data && !error && <Skeleton />}
      {data && !p && <Empty icon={<Printer />} title="Connect a printer first" action={<Link to="/printers" className="btn main"><span>Printers</span></Link>} />}
      {going.length > 0 && !ask.only && <section className="stack"><h2>Go on</h2>{going.map((r) => <Going key={r.id} r={r} />)}</section>}
      {p && may && <>{all.length > 1 && <Choices label="Printer" value={p.name} onChange={setName} options={all.map((x) => ({ value: x.name, label: x.name }))} />}
        <Begin key={p.name} p={p} ask={ask} open={d?.machines.find((m) => m.key === p.model)?.slices ?? true} /></>}
      {p && !may && <p>An admin hasn't let you change saved print settings yet.</p>}
      {d && d.measured.length > 0 && <section className="stack"><h2>Measured so far</h2>{d.measured.map((m) => <Found key={m.key} m={m} may={may} name={d.machines.find((x) => x.key === m.printer)?.name ?? m.printer} />)}</section>}
    </Page>
  );
}

const title = (r: Pick<Brief, "kind" | "printer" | "filament">) => (r.kind === "printer" ? r.printer : `${r.filament?.name} on ${r.printer}`);
function Going({ r }: { r: Brief }) {
  const qc = useQueryClient();
  const drop = useAction(async () => { await api("/api/optimize/delete", { id: r.id }); await qc.invalidateQueries({ queryKey: optimize.queryKey }); });
  return <div className="opt-going"><Link to="/optimize/$id" params={{ id: r.id }} className="found"><span><b>{title(r)}</b><small>{r.progress.done} of {r.progress.of} steps done</small></span><CaretRight className="tick" size={20} aria-hidden /></Link>
    <Button kind="quiet" busy={drop.busy} onClick={() => void drop.run()}>Stop</Button><ErrorNote>{drop.error}</ErrorNote></div>;
}

function Begin({ p, ask, open }: { p: Saved; ask: Ask; open: boolean }) {
  const navigate = useNavigate();
  const { live, error } = useLive(p.name);
  const [what, setWhat] = useState<"printer" | "filament">(ask.what ?? "filament");
  const loaded = live?.filaments.filter((f) => f.loaded) ?? [];
  const [slot, setSlot] = useState<string | null>(ask.slot ?? null), one = loaded.find((f) => `${f.unit}-${f.slot}` === slot);
  const [name, setName] = useState(""), [material, setMaterial] = useState("PLA");
  const known = one?.filament && !one.filament.startsWith("Generic") ? one.filament : "";
  const go = useAction(async () => {
    const by = one ? (known || what === "printer" ? { slot: [one.unit, one.slot] } : { name: name.trim(), material: one.material, color: one.color }) : { name: name.trim(), material };
    const r = await call(Run, "/api/optimize/begin", { printer: p.name, only: ask.only, [what === "printer" ? "with" : "filament"]: by });
    await navigate({ to: "/optimize/$id", params: { id: r.id } });
  });
  const ready = what === "printer" ? !!one || !loaded.length : one ? !!(known || name.trim()) : !loaded.length && !!name.trim();
  if (!open) return <p>{p.name} can't be optimized from here yet.</p>;
  return (
    <section className="card">
      {!ask.only && <Options label="What should get better?" value={what} onChange={setWhat} options={[
        { value: "filament", label: "A filament", fact: "Temperature, flow, speed, strings" }, { value: "printer", label: "The printer", fact: "First layer, exact size, overhangs" }]} />}
      {!live && !error && <Skeleton rows={1} />}
      {loaded.length > 0 && <Options tight label={what === "printer" ? "Print the tests in" : "Which filament?"} value={slot} onChange={setSlot}
        options={loaded.map((f) => ({ value: `${f.unit}-${f.slot}`, label: f.filament || f.material || "Unknown", fact: f.label, lead: <i className="swatch" style={{ background: f.color ?? undefined }} /> }))} />}
      {!loaded.length && (live || error) && <Choices label="Material" value={material} onChange={setMaterial} options={["PLA", "PETG", "ABS", "ASA", "PLA-CF", "PETG-CF"].map((m) => ({ value: m, label: m }))} />}
      {what === "filament" && (one ? !known : !loaded.length && !!(live || error)) && <Field label="Maker and kind">{(id) => <input id={id} type="text" maxLength={60} placeholder="SUNLU PETG" value={name} onChange={(e) => setName(e.target.value)} />}</Field>}
      <ErrorNote>{go.error}</ErrorNote>
      <Button kind="main" className="wide" busy={go.busy} disabled={!ready} onClick={() => void go.run()}>Start</Button>
    </section>
  );
}

function Found({ m, name, may }: { m: Measured; name: string; may: boolean }) {
  const qc = useQueryClient(), [sure, setSure] = useState(false);
  const act = useAction(async (how: "undo" | "forget") => { await api(`/api/optimize/measured/${how}`, { key: m.key }); setSure(false); await qc.invalidateQueries({ queryKey: optimize.queryKey }); });
  return (
    <details className="card"><summary><span><strong>{m.filament ?? name}</strong>{m.filament && <small>{m.material} on {name}</small>}</span></summary>
      <dl className="opt-facts">{m.settings.map((s) => <div key={s.name}><dt>{s.name}</dt><dd>{String(Array.isArray(s.value) ? s.value[0] : s.value)}{s.unit && !/ or /.test(s.unit) ? ` ${s.unit}` : ""}</dd></div>)}
        {typeof m.facts?.bridge_mm === "number" && <div><dt>Longest clean bridge</dt><dd>{m.facts.bridge_mm} mm</dd></div>}</dl>
      <ErrorNote>{act.error}</ErrorNote>
      {may && <div className="row">{m.undo && <Button busy={act.busy} onClick={() => void act.run("undo")}>Undo the last one</Button>}
        <Button kind="danger" busy={act.busy} onClick={() => (sure ? void act.run("forget") : setSure(true))}>{sure ? "Forget all of it?" : "Forget"}</Button></div>}
    </details>
  );
}
