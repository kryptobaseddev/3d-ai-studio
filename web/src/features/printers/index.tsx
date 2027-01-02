import { Camera, DownloadSimple, Drop, Plus, Printer, Sliders } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { printers, type Live, type Saved, type Slot } from "../../lib/schemas";
import { duration } from "../../lib/text";
import { Button, Choices, Empty, ErrorNote, Field, Page, Sheet, Skeleton, Switch } from "../../ui";
import { CareButton } from "../optimize/Care";
import { CameraView } from "./CameraView";
import { ConnectPrinter } from "./Connect";
import { Files } from "./Files";
import { Hands } from "./Hands";
import { useLive } from "./live";
import { PrintButtons, Problems, Progress } from "./Running";
import "./printers.css";

function SetSlot({ printer, slot, materials, onClose }: { printer: string; slot: Slot; materials: string[]; onClose: () => void }) {
  const [material, setMaterial] = useState(materials.includes(slot.material ?? "") ? slot.material! : materials[0]);
  const [color, setColor] = useState(slot.color ?? "#ffffff");
  const may = useMay()("settings");
  const save = useAction(async () => { await api("/api/printer/filament", { name: printer, unit: slot.unit, slot: slot.slot, material, color }); onClose(); });
  return (
    <Sheet title={`What is in ${slot.label.toLowerCase()}?`} onClose={onClose}>
      <Choices label="Filament" value={material} options={materials.map((m) => ({ value: m, label: m }))} onChange={setMaterial} />
      <Field label="Color">{(id) => <input id={id} type="color" value={color} onChange={(e) => setColor(e.target.value)} />}</Field>
      <ErrorNote>{save.error}</ErrorNote>
      <Button kind="main" busy={save.busy} onClick={() => save.run()}>Save to printer</Button>
      {may && <Link to="/optimize" search={{ printer, what: "filament", slot: `${slot.unit}-${slot.slot}` }} className="btn plain"><Sliders size={20} aria-hidden /><span>Optimize this filament</span></Link>}
    </Sheet>
  );
}

function Card({ printer: p, materials }: { printer: Saved; materials: string[] }) {
  const qc = useQueryClient();
  const { live: s, error } = useLive(p.name);
  const [camera, setCamera] = useState(false);
  const [slot, setSlot] = useState<Slot>();
  const [ask, setAsk] = useState<"remove" | "report">();
  const act = useAction((action: string, value?: string) => api("/api/printer/control", { name: p.name, action, value }));
  const remove = useAction(async () => { await api("/api/printer/remove", { name: p.name }); await Promise.all([printers.queryKey, ["/api/home"], ["nearby"]].map((queryKey) => qc.invalidateQueries({ queryKey }))); });
  const may = useMay();
  const can = s?.developer_mode !== false && may("prints"), fills = s?.developer_mode !== false && may("filament");
  const bay = s?.filament_units.flatMap((u) => (u.kind === 6 ? u.zones : [])).find((z) => z.slots?.length === 2);
  const damp = s?.filament_units.flatMap((u) => u.zones).find((z) => z.humidity_percent !== null)?.humidity_percent;
  return (
    <section className="card" aria-label={p.name}>
      <header className="p-head"><div><h2>{p.name}</h2><p className="soft">Bambu Lab {p.called ?? p.model.toUpperCase()}{s && `, ${s.state_text.toLowerCase()}`}</p></div>
        {may("prints") && <span className="row">{s && <Files name={p.name} />}<Button icon={<Camera size={20} />} aria-pressed={camera} onClick={() => setCamera(!camera)}>{camera ? "Hide camera" : "Camera"}</Button></span>}</header>
      <div className="row">{may("settings") && <Link to="/optimize" search={{ printer: p.name, what: "printer" }} className="btn plain"><Sliders size={20} aria-hidden /><span>Optimize</span></Link>}<CareButton name={p.name} /></div>
      {camera && <CameraView name={p.name} />}
      {error && <ErrorNote>{error}</ErrorNote>}
      {!s && !error && <Skeleton rows={2} height={56} />}
      {s && <>
        {s.busy && <Progress s={s} />}
        <Problems s={s} />
        <dl className="stats">{Object.entries(s.temps).map(([k, [now, want]]) => <div key={k}><dt>{k[0].toUpperCase() + k.slice(1)}</dt><dd>{Math.round(now)}°{want ? <small> of {Math.round(want)}°</small> : null}</dd></div>)}
          {damp != null && <div><dt>Filament humidity</dt><dd>{damp}%</dd></div>}</dl>
        {s.filaments.length > 0 && <h3>Loaded filament</h3>}
        {s.filaments.length > 0 && <ul className="loaded">{s.filaments.map((f) => {
          const inside = <><i style={f.loaded && f.color ? { background: f.color } : undefined} /><b>{f.loaded ? f.filament || f.name || f.material || "Unknown" : "Empty"}</b><small>{f.label}{f.active ? (s.busy ? ", in use" : ", last used") : ""}{f.remaining_percent != null ? `, ${f.remaining_percent}%` : ""}</small></>;
          return <li key={`${f.unit}-${f.slot}`} className={f.active ? "on" : ""}>{fills && !s.busy && f.loaded && f.kind ? <button type="button" onClick={() => setSlot(f)}>{inside}</button> : <div>{inside}</div>}</li>;
        })}</ul>}
        {bay && (bay.drying_minutes_left ?? 0) > 0 && <p className="soft">Drying slots {bay.slots!.join(" and ")}, {duration(bay.drying_minutes_left ?? 0)} left.</p>}
        {can ? <>
          <PrintButtons name={p.name} s={s} />
          {bay && <div><Button icon={<Drop size={20} />} busy={act.busy} onClick={() => act.run("dry", bay.drying_minutes_left ? "stop" : "PETG")}>{bay.drying_minutes_left ? "Stop drying" : "Dry PETG, 12 hours"}</Button></div>}
          {!s.busy && <Hands p={p} s={s} />}
        </> : null}
        {may("admin") && <Start p={p} s={s} />}
      </>}
      <ErrorNote>{act.error}</ErrorNote>
      {may("admin") && <div className="row">{s && <Button kind="quiet" onClick={() => setAsk("report")}>Save a report</Button>}<Button kind="quiet" onClick={() => setAsk("remove")}>Disconnect</Button></div>}
      {slot && <SetSlot printer={p.name} slot={slot} materials={materials} onClose={() => setSlot(undefined)} />}
      {ask === "report" && <Sheet title="Save a report" onClose={() => setAsk(undefined)}><p>A file with what the printer says about itself right now, to help find a problem. Serial number, access code, network, spool tags and file names are left out.</p>
        <a className="btn main" href={`/api/printer/report?name=${encodeURIComponent(p.name)}`} download onClick={() => setAsk(undefined)}><DownloadSimple size={20} aria-hidden /><span>Save</span></a></Sheet>}
      {ask === "remove" && <Sheet title={`Disconnect ${p.name}?`} onClose={() => setAsk(undefined)}><p>The app forgets this printer and its access code. Nothing on the printer changes, and you can connect it again.</p>
        <ErrorNote>{remove.error}</ErrorNote><Button kind="danger" busy={remove.busy} onClick={() => remove.run()}>Disconnect</Button></Sheet>}
    </section>
  );
}

/** Starting prints from here is a person's choice for each printer, and each print still asks. */
function Start({ p, s }: { p: Saved; s: Live }) {
  const qc = useQueryClient();
  const set = useAction(async (on: boolean) => {
    await api("/api/printer/allow", { name: p.name, on });
    await Promise.all([qc.invalidateQueries({ queryKey: printers.queryKey }), qc.invalidateQueries({ queryKey: ["/api/home"] })]);
  });
  if (!p.starts) return <p className="soft">Starting prints from this app doesn't work with this printer yet. Save the file and print it from Bambu Studio or a memory card.</p>;
  if (s.developer_mode) return <><Switch label="Start prints from this app" help="It asks you before each print, except for an agent you let start prints in Settings." checked={p.allow_start} onChange={(v) => void set.run(v)} /><ErrorNote>{set.error}</ErrorNote></>;
  if (s.developer_mode === null) return null;
  return (
    <details><summary>Control it from here too</summary>
      <div className="stack"><p>Right now you can watch this printer. To pause it, change filament or start prints from this app, Bambu wants two settings on the printer's own screen: LAN Only, then Developer Mode.</p>
        <p>While they are on, the Bambu Handy app and Bambu's cloud stop working for this printer. You can switch back any time.</p>
        <p>Without them, print from Bambu Studio as you do now. This app gets the file ready for it.</p></div>
    </details>
  );
}

export function Printers() {
  const { data, error } = useQuery(printers);
  const [adding, setAdding] = useState(false);
  const add = useMay()("admin") && <Button kind="main" icon={<Plus size={20} />} onClick={() => setAdding(true)}>Connect a printer</Button>;
  return (
    <Page title="Printers" action={data?.printers.length ? add : undefined}>
      <ErrorNote>{error?.message}</ErrorNote>
      {!data && !error && <Skeleton rows={2} height={200} />}
      {data && !data.printers.length && <Empty icon={<Printer />} title={add ? "Connect your first printer" : "No printers yet"} action={add} />}
      <div className="p-list">{data?.printers.map((p) => <Card key={p.name} printer={p} materials={data.materials} />)}</div>
      {adding && <ConnectPrinter onClose={() => setAdding(false)} />}
    </Page>
  );
}
