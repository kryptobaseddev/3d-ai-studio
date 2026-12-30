import { Camera, Drop, Lightbulb, Pause, Play, Plus, Printer, Stop } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { printers, type Live, type Saved, type Slot } from "../../lib/schemas";
import { duration } from "../../lib/text";
import { Button, Choices, Empty, ErrorNote, Field, Page, Sheet, Skeleton, Switch } from "../../ui";
import { ConnectPrinter } from "./Connect";
import { useLive } from "./live";
import "./printers.css";

const q = encodeURIComponent;

/** The A1 sends video. The H3C gives one picture at a time. */
function CameraView({ name, model }: { name: string; model: string }) {
  const video = model.startsWith("a1");
  const [src, setSrc] = useState<string>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    let gone = false, timer = 0;
    const next = async () => {
      try {
        const { image } = await api<{ image: string }>("/api/printer/read", { name, what: "camera" });
        if (gone) return;
        setSrc(video ? `/api/printer/camera.mjpg?name=${q(name)}&t=${Date.now()}` : `${image}?t=${Date.now()}`);
        if (!video) timer = window.setTimeout(next, 3000);
      } catch (e) { if (!gone) setError((e as Error).message); }
    };
    void next();
    return () => { gone = true; clearTimeout(timer); };
  }, [name, video]);
  if (error) return <ErrorNote>{error}</ErrorNote>;
  return src ? <img className="cam" src={src} alt={`Live view from ${name}`} onError={() => setError("The camera stopped. Hide it and open it again.")} /> : <div className="skeleton cam" role="status" aria-label="Loading the camera" />;
}

function SetSlot({ printer, slot, materials, onClose }: { printer: string; slot: Slot; materials: string[]; onClose: () => void }) {
  const [material, setMaterial] = useState(materials.includes(slot.material ?? "") ? slot.material! : materials[0]);
  const [color, setColor] = useState(slot.color ?? "#ffffff");
  const save = useAction(async () => { await api("/api/printer/filament", { name: printer, unit: slot.unit, slot: slot.slot, material, color }); onClose(); });
  return (
    <Sheet title={`What is in ${slot.label.toLowerCase()}?`} onClose={onClose}>
      <Choices label="Filament" value={material} options={materials.map((m) => ({ value: m, label: m }))} onChange={setMaterial} />
      <Field label="Color">{(id) => <input id={id} type="color" value={color} onChange={(e) => setColor(e.target.value)} />}</Field>
      <ErrorNote>{save.error}</ErrorNote>
      <Button kind="main" busy={save.busy} onClick={() => save.run()}>Save to printer</Button>
    </Sheet>
  );
}

function Card({ printer: p, materials }: { printer: Saved; materials: string[] }) {
  const qc = useQueryClient();
  const { live: s, error } = useLive(p.name);
  const [camera, setCamera] = useState(false);
  const [slot, setSlot] = useState<Slot>();
  const [ask, setAsk] = useState<"cancel" | "remove">();
  const act = useAction((action: string, value?: string) => api("/api/printer/control", { name: p.name, action, value }));
  const remove = useAction(async () => { await api("/api/printer/remove", { name: p.name }); await Promise.all([printers.queryKey, ["/api/home"], ["nearby"]].map((queryKey) => qc.invalidateQueries({ queryKey }))); });
  const can = s?.developer_mode !== false;
  const bay = s?.filament_units.flatMap((u) => (u.kind === 6 ? u.zones : [])).find((z) => z.slots?.length === 2);
  const damp = s?.filament_units.flatMap((u) => u.zones).find((z) => z.humidity_percent !== null)?.humidity_percent;
  return (
    <section className="card" aria-label={p.name}>
      <header className="p-head"><div><h2>{p.name}</h2><p className="soft">Bambu Lab {p.model.toUpperCase()}{s && `, ${s.state_text.toLowerCase()}`}</p></div>
        <Button icon={<Camera size={20} />} aria-pressed={camera} onClick={() => setCamera(!camera)}>{camera ? "Hide camera" : "Camera"}</Button></header>
      {camera && <CameraView name={p.name} model={p.model} />}
      {error && <ErrorNote>{error}</ErrorNote>}
      {!s && !error && <Skeleton rows={2} height={56} />}
      {s && <>
        {s.busy && <div className="stack">
          <b className="job">{s.job}</b>
          <progress max={100} value={s.progress_percent ?? undefined} aria-label="Print progress" />
          <p className="soft">{s.progress_percent ?? 0}% done{s.minutes_left ? `, ${duration(s.minutes_left)} left` : ""}{s.layers ? `, layer ${s.layer} of ${s.layers}` : ""}</p>
        </div>}
        {s.problems.map((x) => <p key={x.code} className="error"><span>The printer reports a problem ({x.code}). {x.help.startsWith("http") ? <a href={x.help} target="_blank" rel="noreferrer">See what it means</a> : x.help}</span></p>)}
        <dl className="stats">{Object.entries(s.temps).map(([k, [now, want]]) => <div key={k}><dt>{k[0].toUpperCase() + k.slice(1)}</dt><dd>{Math.round(now)}°{want ? <small> of {Math.round(want)}°</small> : null}</dd></div>)}
          {damp != null && <div><dt>Filament humidity</dt><dd>{damp}%</dd></div>}</dl>
        {s.filaments.length > 0 && <h3>Loaded filament</h3>}
        {s.filaments.length > 0 && <ul className="loaded">{s.filaments.map((f) => {
          const inside = <><i style={f.loaded && f.color ? { background: f.color } : undefined} /><b>{f.loaded ? f.name || f.material || "Unknown" : "Empty"}</b><small>{f.label}{f.active ? (s.busy ? ", in use" : ", last used") : ""}{f.remaining_percent != null ? `, ${f.remaining_percent}%` : ""}</small></>;
          return <li key={`${f.unit}-${f.slot}`} className={f.active ? "on" : ""}>{can && !s.busy && f.loaded && f.kind ? <button type="button" onClick={() => setSlot(f)}>{inside}</button> : <div>{inside}</div>}</li>;
        })}</ul>}
        {bay && (bay.drying_minutes_left ?? 0) > 0 && <p className="soft">Drying slots {bay.slots!.join(" and ")}, {duration(bay.drying_minutes_left ?? 0)} left.</p>}
        {can ? <>
          <div className="row">
            {s.state === "RUNNING" && <Button icon={<Pause size={20} />} busy={act.busy} onClick={() => act.run("pause")}>Pause</Button>}
            {s.state === "PAUSE" && <Button kind="main" icon={<Play size={20} />} busy={act.busy} onClick={() => act.run("resume")}>Resume</Button>}
            {s.busy && <Button kind="danger" icon={<Stop size={20} />} onClick={() => setAsk("cancel")}>Cancel print</Button>}
            {s.light && <Button icon={<Lightbulb size={20} weight={s.light === "on" ? "fill" : "regular"} />} busy={act.busy} onClick={() => act.run("light", s.light === "on" ? "off" : "on")}>{s.light === "on" ? "Light off" : "Light on"}</Button>}
            {bay && <Button icon={<Drop size={20} />} busy={act.busy} onClick={() => act.run("dry", bay.drying_minutes_left ? "stop" : "PETG")}>{bay.drying_minutes_left ? "Stop drying" : "Dry PETG, 12 hours"}</Button>}
          </div>
          {s.state === "RUNNING" && s.speed && <Choices label="Speed" value={s.speed} onChange={(v) => void act.run("speed", v)}
            options={[["silent", "Quiet"], ["standard", "Normal"], ["sport", "Fast"], ["ludicrous", "Fastest"]].map(([value, label]) => ({ value, label }))} />}
        </> : null}
        <Start p={p} s={s} />
      </>}
      <ErrorNote>{act.error}</ErrorNote>
      <div><Button kind="quiet" onClick={() => setAsk("remove")}>Disconnect</Button></div>
      {slot && <SetSlot printer={p.name} slot={slot} materials={materials} onClose={() => setSlot(undefined)} />}
      {ask === "cancel" && <Sheet title="Cancel this print?" onClose={() => setAsk(undefined)}><p>It can't be continued afterwards.</p>
        <Button kind="danger" busy={act.busy} onClick={async () => { await act.run("cancel"); setAsk(undefined); }}>Cancel print</Button></Sheet>}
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
  if (s.developer_mode) return <><Switch label="Start prints from this app" help="It asks you every time before anything prints." checked={p.allow_start} onChange={(v) => void set.run(v)} /><ErrorNote>{set.error}</ErrorNote></>;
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
  const add = <Button kind="main" icon={<Plus size={20} />} onClick={() => setAdding(true)}>Connect a printer</Button>;
  return (
    <Page title="Printers" action={data?.printers.length ? add : undefined}>
      <ErrorNote>{error?.message}</ErrorNote>
      {!data && !error && <Skeleton rows={2} height={200} />}
      {data && !data.printers.length && <Empty icon={<Printer />} title="Connect your first printer" action={add}>The app looks for it on your network. Then you can see what it is printing, what filament is loaded and how long is left.</Empty>}
      <div className="p-list">{data?.printers.map((p) => <Card key={p.name} printer={p} materials={data.materials} />)}</div>
      {adding && <ConnectPrinter onClose={() => setAdding(false)} />}
    </Page>
  );
}
