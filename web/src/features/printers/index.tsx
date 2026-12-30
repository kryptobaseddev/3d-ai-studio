import { Camera, Drop, Lightbulb, MagnifyingGlass, Pause, Play, Plus, Printer, Stop } from "@phosphor-icons/react";
import { useEffect, useState, type FormEvent } from "react";
import { api } from "../../lib/api";
import type { Feature } from "../../lib/feature";
import { useAction, useApi } from "../../lib/hooks";
import { Button, Choices, Empty, ErrorNote, Field, Page, Sheet, Skeleton } from "../../ui";
import "./printers.css";

interface Saved { name: string; model: string; allow_start: boolean }
interface Slot { unit: number; slot: number; kind: number; label: string; loaded: boolean; active: boolean; material?: string; name?: string; color?: string; remaining_percent?: number | null }
interface Live {
  online: boolean; state: string; state_text: string; busy: boolean; job: string | null; progress_percent: number | null; minutes_left: number | null;
  layer: number | null; layers: number | null; temps: Record<string, [number, number | null]>; speed: string | null; light: string | null; developer_mode: boolean | null;
  filaments: Slot[]; problems: { code: string; level: string; help: string }[];
  filament_units: { unit: number; kind: number; name: string; zones: { slots: number[] | null; humidity_percent: number | null; drying_minutes_left: number }[] }[];
}
interface Found { saved: boolean; name: string; serial: string; host: string; model: string | null; model_code: string }

const time = (m: number) => (m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`);
const q = encodeURIComponent;

/** The server sends the status each time it changes. */
function useLive(name: string) {
  const [live, setLive] = useState<Live>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    let es: EventSource, timer = 0, gone = false;
    const start = () => {
      es = new EventSource(`/api/printer/live?name=${q(name)}`);
      es.onmessage = (e) => { setLive(JSON.parse(e.data)); setError(undefined); };
      es.onerror = async () => {
        es.close();
        // a stream can't say why it failed, so ask once in the ordinary way
        try { setLive(await api<Live>("/api/printer/read", { name, what: "status" })); if (!gone) { setError(undefined); timer = window.setTimeout(start, 2000); } }
        catch (e) { if (!gone) { setError((e as Error).message); timer = window.setTimeout(start, 15000); } }
      };
    };
    start();
    return () => { gone = true; es.close(); clearTimeout(timer); };
  }, [name]);
  return { live, error };
}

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

function Card({ printer: p, materials, onChanged }: { printer: Saved; materials: string[]; onChanged: () => void }) {
  const { live: s, error } = useLive(p.name);
  const [camera, setCamera] = useState(false);
  const [slot, setSlot] = useState<Slot>();
  const [ask, setAsk] = useState<"cancel" | "remove">();
  const act = useAction((action: string, value?: string) => api("/api/printer/control", { name: p.name, action, value }));
  const remove = useAction(async () => { await api("/api/printer/remove", { name: p.name }); onChanged(); });
  const can = s?.developer_mode !== false;
  const bay = s?.filament_units.flatMap((u) => (u.kind === 6 ? u.zones : [])).find((z) => z.slots?.length === 2);
  const damp = s?.filament_units.flatMap((u) => u.zones).find((z) => z.humidity_percent !== null)?.humidity_percent;
  return (
    <section className="card" aria-label={p.name}>
      <header className="p-head"><div><h2>{p.name}</h2><p className="soft">{p.model.toUpperCase()}{s && `, ${s.state_text.toLowerCase()}`}</p></div>
        <Button icon={<Camera size={20} />} aria-pressed={camera} onClick={() => setCamera(!camera)}>{camera ? "Hide camera" : "Camera"}</Button></header>
      {camera && <CameraView name={p.name} model={p.model} />}
      {error && <ErrorNote>{error}</ErrorNote>}
      {!s && !error && <Skeleton rows={2} height={56} />}
      {s && <>
        {s.busy && <div className="stack">
          <b className="job">{s.job}</b>
          <progress max={100} value={s.progress_percent ?? undefined} aria-label="Print progress" />
          <p className="soft">{s.progress_percent ?? 0}% done{s.minutes_left ? `, ${time(s.minutes_left)} left` : ""}{s.layers ? `, layer ${s.layer} of ${s.layers}` : ""}</p>
        </div>}
        {s.problems.map((x) => <p key={x.code} className="error"><span>The printer reports a problem ({x.code}). {x.help.startsWith("http") ? <a href={x.help} target="_blank" rel="noreferrer">See what it means</a> : x.help}</span></p>)}
        <dl className="stats">{Object.entries(s.temps).map(([k, [now, want]]) => <div key={k}><dt>{k[0].toUpperCase() + k.slice(1)}</dt><dd>{Math.round(now)}°{want ? <small> of {Math.round(want)}°</small> : null}</dd></div>)}
          {damp != null && <div><dt>Filament humidity</dt><dd>{damp}%</dd></div>}</dl>
        {s.filaments.length > 0 && <ul className="slots">{s.filaments.map((f) => {
          const inside = <><i style={f.loaded && f.color ? { background: f.color } : undefined} /><b>{f.loaded ? f.name || f.material || "Unknown" : "Empty"}</b><small>{f.label}{f.active ? ", in use" : ""}{f.remaining_percent != null ? `, ${f.remaining_percent}%` : ""}</small></>;
          return <li key={`${f.unit}-${f.slot}`} className={f.active ? "on" : ""}>{can && !s.busy && f.loaded && f.kind ? <button type="button" onClick={() => setSlot(f)}>{inside}</button> : <div>{inside}</div>}</li>;
        })}</ul>}
        {bay && bay.drying_minutes_left > 0 && <p className="soft">Drying slots {bay.slots!.join(" and ")}, {time(bay.drying_minutes_left)} left.</p>}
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
        </> : <p className="soft">You can watch this printer here. To pause or change a print, use its screen or the Bambu app.</p>}
      </>}
      <ErrorNote>{act.error}</ErrorNote>
      <div><Button kind="quiet" onClick={() => setAsk("remove")}>Remove from this app</Button></div>
      {slot && <SetSlot printer={p.name} slot={slot} materials={materials} onClose={() => setSlot(undefined)} />}
      {ask === "cancel" && <Sheet title="Cancel this print?" onClose={() => setAsk(undefined)}><p>It can't be continued afterwards.</p>
        <Button kind="danger" busy={act.busy} onClick={async () => { await act.run("cancel"); setAsk(undefined); }}>Cancel print</Button></Sheet>}
      {ask === "remove" && <Sheet title={`Remove ${p.name}?`} onClose={() => setAsk(undefined)}><p>This forgets its access code here. The printer itself is not changed.</p>
        <ErrorNote>{remove.error}</ErrorNote><Button kind="danger" busy={remove.busy} onClick={() => remove.run()}>Remove</Button></Sheet>}
    </section>
  );
}

const open = location.protocol === "http:" && !["localhost", "127.0.0.1"].includes(location.hostname);

/** Finds printers by itself. The access code is the only thing a person has to type. */
function Add({ onClose, onSaved }: { onClose: () => void; onSaved: () => void }) {
  const [found, setFound] = useState<Found[]>();
  const [p, setP] = useState<Found>();
  const [ip, setIp] = useState("");
  const [name, setName] = useState("");
  const [code, setCode] = useState("");
  const pick = (x: Found) => { setP(x); setName(x.name); setCode(""); };
  const ask = async (body: { host?: string }) => (await api<{ printers: Found[] }>("/api/printer/discover", body)).printers;
  const find = useAction(async () => setFound(await ask({})));
  const byIp = useAction(async () => { const [x] = await ask({ host: ip }); if (!x.model) throw new Error("That is a Bambu printer, but this app only knows the H3C and A1 so far."); if (x.saved) throw new Error("That printer is already here."); pick(x); });
  const save = useAction(async () => {
    const given = { name: name.trim(), model: p!.model, host: p!.host, serial: p!.serial, access_code: code.trim() };
    await api("/api/printer/save", given);
    try { await api("/api/printer/read", { name: given.name, what: "status" }); }
    catch (e) { await api("/api/printer/remove", { name: given.name }); throw e; }      // a wrong code is asked again, not kept
    onSaved();
  });
  useEffect(() => { void find.run(); }, []); // eslint-disable-line
  if (p) return (
    <Sheet title={`Connect ${p.name}`} onClose={onClose}>
      <form className="stack" onSubmit={(e: FormEvent) => { e.preventDefault(); void save.run(); }}>
        <Field label="Access code" help="On the printer's screen, open Settings, then WLAN. The code stays on the computer running this app.">{(id, h) =>
          <input id={id} aria-describedby={h} required autoFocus value={code} autoComplete="off" autoCapitalize="off" spellCheck={false} onChange={(e) => setCode(e.target.value)} />}</Field>
        <Field label="Name">{(id) => <input id={id} required value={name} onChange={(e) => setName(e.target.value)} />}</Field>
        {open && <p className="error"><span>This page is not encrypted. Do this step on the computer running the app, so the code doesn't cross your network.</span></p>}
        <ErrorNote>{save.error}</ErrorNote>
        <Button kind="main" type="submit" busy={save.busy}>Connect</Button>
        <Button kind="quiet" onClick={() => setP(undefined)}>Choose a different printer</Button>
      </form>
    </Sheet>
  );
  return (
    <Sheet title="Add a printer" onClose={onClose}>
      {find.busy && <><p className="soft" role="status">Looking for printers on your network.</p><Skeleton rows={2} height={64} /></>}
      <ErrorNote>{find.error}</ErrorNote>
      {!find.busy && found?.map((x) => <button key={x.serial} type="button" className="found" disabled={!x.model || x.saved} onClick={() => pick(x)}>
        <Printer size={28} aria-hidden /><span><b>{x.name}</b><small>{x.saved ? "Already added" : x.model ? `${x.model.toUpperCase()} at ${x.host}` : "This model isn't supported yet"}</small></span></button>)}
      {!find.busy && found && !found.length && <p>No printer answered. Check that it is on and uses the same network as this app.</p>}
      {!find.busy && <>
        <Button icon={<MagnifyingGlass size={20} />} onClick={() => find.run()}>Look again</Button>
        <form className="stack" onSubmit={(e: FormEvent) => { e.preventDefault(); void byIp.run(); }}>
          <Field label="Not listed? Type its IP address" help="On the printer's screen, open Settings, then WLAN.">{(id, h) => <input id={id} aria-describedby={h} required inputMode="decimal" placeholder="192.168.1.50" value={ip} onChange={(e) => setIp(e.target.value)} />}</Field>
          <ErrorNote>{byIp.error}</ErrorNote>
          <Button type="submit" busy={byIp.busy}>Find this printer</Button>
        </form></>}
    </Sheet>
  );
}

function Screen() {
  const { data, error, reload } = useApi<{ printers: Saved[]; materials: string[] }>("/api/printers");
  const [adding, setAdding] = useState(false);
  const add = <Button kind="main" icon={<Plus size={20} />} onClick={() => setAdding(true)}>Add a printer</Button>;
  return (
    <Page title="Printers" action={data?.printers.length ? add : undefined}>
      <ErrorNote>{error?.message}</ErrorNote>
      {!data && !error && <Skeleton rows={2} height={200} />}
      {data && !data.printers.length && <Empty icon={<Printer />} title="Add your first printer" action={add}>See what it is doing, what is loaded and how long is left.</Empty>}
      <div className="p-list">{data?.printers.map((p) => <Card key={p.name} printer={p} materials={data.materials} onChanged={reload} />)}</div>
      {adding && <Add onClose={() => setAdding(false)} onSaved={() => { setAdding(false); void reload(); }} />}
    </Page>
  );
}

export default { id: "printers", title: "Printers", path: "/printers", icon: Printer, order: 4, Screen } satisfies Feature;
