import { Cube, DownloadSimple, FolderOpen, MagnifyingGlass, Plus, Printer, UploadSimple } from "@phosphor-icons/react";
import { lazy, Suspense, useEffect, useState } from "react";
import { api } from "../../lib/api";
import type { Feature } from "../../lib/feature";
import { go, useAction, useApi, useRoute } from "../../lib/hooks";
import { A, Button, Choices, Empty, ErrorNote, Field, Page, Sheet, Skeleton, Switch } from "../../ui";
import { ago } from "../../lib/text";
import { ApprovePrint } from "./Approve";
import type { Home, Job } from "./types";

const Viewer = lazy(() => import("../../ui/Viewer"));
const FILES = ".stl,.3mf,.obj,.ply,.glb";

function Prints() {
  const { path, query } = useRoute();
  if (path === "/print") return <Prepare key={query.toString()} upload={query.get("upload")} given={Object.fromEntries(query)} />;
  const job = path.split("/")[2];
  return job ? <OneJob id={decodeURIComponent(job)} /> : <List />;
}

function useUpload() {
  return useAction(async (f: File | undefined) => {
    if (!f) return;
    const d = await api<{ upload: string }>("/api/upload", f);
    go(`/print?upload=${encodeURIComponent(d.upload)}`);
  });
}

function List() {
  const { data, error, loading, reload } = useApi<{ jobs: Job[] }>("/api/jobs");
  const [finding, setFinding] = useState(false);
  const up = useUpload();
  const waiting = data?.jobs.filter((j) => j.waiting) ?? [];
  return (
    <Page title="Prints" action={
      <div className="row">
        <Button icon={<MagnifyingGlass size={20} />} onClick={() => setFinding(true)}>Find a model</Button>
        <label className="btn main"><Plus size={20} aria-hidden />{up.busy ? "Loading" : "Add a file"}<input type="file" accept={FILES} disabled={up.busy} onChange={(e) => void up.run(e.target.files?.[0])} /></label>
      </div>}>
      <ErrorNote>{up.error ?? error?.message}</ErrorNote>
      {waiting.map((j) => <ApprovePrint key={j.waiting!.ticket} job={j} ask={j.waiting!} done={reload} />)}
      {loading ? <Skeleton rows={2} height={180} /> : data?.jobs.length === 0 ? (
        <Empty icon={<Cube />} title="Nothing ready to print yet">Add a file from this device, or make something in <A to="/">Make</A>. It gets turned the strongest way, given supports that snap off, and sliced for your printer.</Empty>
      ) : (
        <div className="grid">{data?.jobs.map((j) => (
          <A key={j.job} to={`/prints/${j.job}`} className="tile">
            {j.files.preview ? <img src={`/files/${j.job}/preview.png?t=${j.made}`} alt="" loading="lazy" /> : <div className="blank"><Cube size={32} /></div>}
            <b>{j.source.replace(/\.[^.]+$/, "")}</b>
            <span>{j.printer}, {j.material}</span>
            <span>{j.slice.sliced ? j.slice.print_time ?? "Sliced" : "Not sliced"}, {ago(j.made)}</span>
          </A>))}
        </div>
      )}
      <Designs />
      {finding && <Find onClose={() => setFinding(false)} />}
    </Page>
  );
}

interface Design { id: string; ready: boolean; issues: string[]; made: number; picture: boolean }
/** Models an agent made outside the app's own chat. */
function Designs() {
  const { data, reload } = useApi<{ designs: Design[] }>("/api/designs");
  useEffect(() => { const t = setInterval(() => void reload(), 5000); return () => clearInterval(t); }, [reload]);
  const use = useAction(async (id: string) => go(`/print?upload=${encodeURIComponent((await api<{ upload: string }>("/api/designs/use", { id })).upload)}`));
  if (!data?.designs.length) return null;
  return (
    <section className="stack">
      <h2>Made by your agents</h2><ErrorNote>{use.error}</ErrorNote>
      <div className="grid">{data.designs.map((d) => (
        <button key={d.id} type="button" className="tile" disabled={use.busy} onClick={() => void use.run(d.id)}>
          {d.picture ? <img src={`/api/designs/picture?id=${d.id}&t=${d.made}`} alt="" loading="lazy" /> : <div className="blank"><Cube size={32} /></div>}
          <b>{d.id.replace(/[-_]/g, " ")}</b><span>{d.ready ? "Passed the print check" : d.issues[0] ?? "Needs a look before printing"}</span><span>{ago(d.made)}</span>
        </button>))}
      </div>
    </section>
  );
}

function Find({ onClose }: { onClose: () => void }) {
  const [q, setQ] = useState("");
  const [links, setLinks] = useState<{ site: string; url: string }[]>([]);
  const { run, busy, error } = useAction(async () => setLinks((await api<{ links: typeof links }>(`/api/links?q=${encodeURIComponent(q)}`)).links));
  return (
    <Sheet title="Find a model" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void run(); }}>
        <Field label="What are you looking for?">{(id) => <input id={id} type="search" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Phone stand" required />}</Field>
        <Button kind="main" type="submit" busy={busy}>Search</Button>
      </form>
      <ErrorNote>{error}</ErrorNote>
      {links.length > 0 && <>
        <div className="row">{links.map((l) => <a key={l.site} className="btn" href={l.url} target="_blank" rel="noopener noreferrer">{l.site}</a>)}</div>
        <p className="soft">Download the one you like, then come back and choose Add a file.</p>
      </>}
    </Sheet>
  );
}

const PULLS = { "": null, "1,0,0": "Left to right", "0,1,0": "Front to back", "0,0,1": "Up and down" } as const;

/** One question per line, sensible answers already chosen. */
function Prepare({ upload, given }: { upload: string | null; given: Record<string, string> }) {
  const { data: home, error: loadError } = useApi<Home>("/api/home");
  const [pick, setPick] = useState<{ upload?: string; download?: string } | null>(upload ? { upload } : null);
  const saved = (() => { try { return JSON.parse(localStorage.getItem("print-choices") || "{}"); } catch { return {}; } })();
  const [c, setC] = useState({ goal: "everyday", printer: "H3C", material: "PLA", brand: "", ...saved,
    ...Object.fromEntries(["goal", "printer", "material"].filter((k) => given[k]).map((k) => [k, given[k]])), pull: "" as keyof typeof PULLS, fins: true });
  const set = (v: Partial<typeof c>) => setC((o: typeof c) => ({ ...o, ...v }));
  const up = useUpload();
  const make = useAction(async () => {
    localStorage.setItem("print-choices", JSON.stringify({ goal: c.goal, printer: c.printer, material: c.material, brand: c.brand }));
    const p = await api<Job>("/api/prepare", { ...pick, ...c, brand: c.brand || null, pull: c.pull ? c.pull.split(",").map(Number) : null });
    go(`/prints/${p.job}`, true);
  });
  if (!home) return <Page title="Get it ready">{loadError ? <ErrorNote>{loadError.message}</ErrorNote> : <Skeleton />}</Page>;
  const name = pick?.upload ?? pick?.download;
  return (
    <Page title="Get it ready" intro={name}>
      {!pick ? (
        <div className="card">
          <label className="btn main wide"><UploadSimple size={20} aria-hidden />{up.busy ? "Loading" : "Choose a file"}<input type="file" accept={FILES} onChange={(e) => void up.run(e.target.files?.[0])} /></label>
          <ErrorNote>{up.error}</ErrorNote>
          {home.downloads.length > 0 && <><h2>Recent downloads</h2><div className="row">{home.downloads.slice(0, 8).map((d) => <Button key={d.name} onClick={() => setPick({ download: d.name })}>{d.name}</Button>)}</div></>}
        </div>
      ) : (
        <form className="card" onSubmit={(e) => { e.preventDefault(); void make.run(); }}>
          <Choices label="What matters most?" value={c.goal} onChange={(goal) => set({ goal })} options={Object.entries(home.goals).map(([value, g]) => ({ value, label: g.label }))} />
          <p className="soft">{home.goals[c.goal]?.why}</p>
          <Choices label="Printer" value={c.printer} onChange={(printer) => set({ printer })} options={home.models.map((m) => ({ value: m, label: m }))} />
          <Choices label="Filament" value={c.material} onChange={(material) => set({ material, brand: "" })} options={home.materials.map((m) => ({ value: m, label: m }))} />
          <details>
            <summary>More choices</summary>
            <div className="stack">
              {home.brands.length > 0 && <Field label="Filament brand">{(id) => <select id={id} value={c.brand} onChange={(e) => set({ brand: e.target.value })}><option value="">Any brand</option>{home.brands.map((b) => <option key={b}>{b}</option>)}</select>}</Field>}
              <Field label="Which way will it be pulled?" help="Prints are strongest along their layers. This turns the part so the pull runs that way.">
                {(id, h) => <select id={id} aria-describedby={h} value={c.pull} onChange={(e) => set({ pull: e.target.value as keyof typeof PULLS })}>{Object.entries(PULLS).map(([v, l]) => <option key={v} value={v}>{l ?? "Work it out for me"}</option>)}</select>}
              </Field>
              <Switch label="Snap-off supports" help="Thin fins that hold up overhangs and break away by hand." checked={c.fins} onChange={(fins) => set({ fins })} />
            </div>
          </details>
          <ErrorNote>{make.error}</ErrorNote>
          <Button kind="main" type="submit" busy={make.busy}>{make.busy ? "Working on it" : "Make it printable"}</Button>
          {make.busy && <p className="soft" role="status">Big models can take a few minutes. You can leave this page; the result will be in Prints.</p>}
        </form>
      )}
    </Page>
  );
}

function OneJob({ id }: { id: string }) {
  const { data, error, reload } = useApi<{ jobs: Job[] }>("/api/jobs");
  const { data: home } = useApi<Home>("/api/home");
  const j = data?.jobs.find((x) => x.job === id);
  const open = useAction(async () => {
    const r = await api<{ opened: boolean; reason?: string }>("/api/open", { job: id });
    if (!r.opened) throw Error(r.reason ?? "Bambu Studio did not open.");
    setOpened(true);
  });
  const [opened, setOpened] = useState(false);
  if (!data) return <Page title="Print">{error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />}</Page>;
  if (!j) return <Page title="Not here any more"><A to="/prints">Back to Prints</A></Page>;
  const file = j.slice.sliced ? "print.gcode.3mf" : "print.stl";
  return (
    <Page title={j.source.replace(/\.[^.]+$/, "")} intro={`${j.printer}, ${j.material}, ${home?.goals[j.goal]?.label.toLowerCase() ?? j.goal}`}>
      <div className="split">
        <div className="job-view"><Suspense fallback={<div className="viewer-wait" />}><Viewer url={`/files/${id}/print.stl?view=${j.made}`} bed={j.printer === "A1" ? 256 : 320} /></Suspense></div>
        <div className="stack">
          {j.waiting && <ApprovePrint job={j} ask={j.waiting} done={reload} />}
          <section className="card">
            <dl className="stats">
              {j.slice.print_time && <div><dt>Time</dt><dd>{j.slice.print_time}</dd></div>}
              {j.slice.filament_g != null && <div><dt>Filament</dt><dd>{j.slice.filament_g} g</dd></div>}
              <div><dt>Size</dt><dd>{j.size_mm.map((n) => Math.round(n)).join(" x ")} mm</dd></div>
            </dl>
            {!j.slice.sliced && <p className="soft">Not sliced yet. {j.slice.reason} Import the settings file into Bambu Studio once, then pick "{j.settings.process}" and "{j.settings.filament}".</p>}
            <ErrorNote>{open.error}</ErrorNote>
            {opened && <p role="status">Opened in Bambu Studio. Check the preview there, then press Print.</p>}
            <div className="row">
              {home?.can_open_studio
                ? <Button kind="main" icon={<FolderOpen size={20} />} busy={open.busy} onClick={() => void open.run()}>Open in Bambu Studio</Button>
                : <a className="btn main" href={`/files/${id}/${file}`}><DownloadSimple size={20} />Download for Bambu Studio</a>}
              {!j.waiting && j.slice.sliced && home?.printers.filter((p) => p.allow_start && p.model.toUpperCase() === j.printer).map((p) => <PrintOn key={p.name} job={id} name={p.name} material={j.material} done={reload} />)}
            </div>
          </section>
          {[...j.issues, ...j.notes].length > 0 && <section className="card"><h2>What was done</h2><ul className="notes">{[...j.issues, ...j.notes].map((n) => <li key={n}>{n}</li>)}</ul></section>}
          <div className="row">
            <A className="btn quiet" to={`/print?${new URLSearchParams({ upload: j.source, printer: j.printer, material: j.material, goal: j.goal })}`}>Change settings</A>
            <a className="btn quiet" href={`/files/${id}/print.stl`}>Model file</a>
            <a className="btn quiet" href={`/files/${id}/bambu-settings.zip`}>Settings file</a>
          </div>
        </div>
      </div>
    </Page>
  );
}

type Slot = { unit: number; slot: number; label: string; loaded: boolean; material?: string; color?: string };
/** Only for printers that say they accept prints from here (Developer Mode). */
function PrintOn({ job, name, material, done }: { job: string; name: string; material: string; done: () => void }) {
  const [slots, setSlots] = useState<Slot[] | null>(null);
  const [choosing, setChoosing] = useState(false);
  useEffect(() => {
    let on = true;
    api<{ developer_mode: boolean | null; filaments: Slot[] }>("/api/printer/read", { name, what: "status" })
      .then((s) => on && s.developer_mode === true && setSlots(s.filaments), () => {});
    return () => { on = false; };
  }, [name]);
  const ask = useAction(async (slot?: Slot) => {
    await api("/api/print/request", { name, job, slot: slot ? [slot.unit, slot.slot] : null });
    setChoosing(false); done();
  });
  if (!slots) return null;
  const fits = slots.filter((s) => s.loaded && s.material?.toUpperCase() === material);
  return <>
    <Button icon={<Printer size={20} />} busy={ask.busy} onClick={() => fits.length === 1 ? void ask.run(fits[0]) : setChoosing(true)}>Print on {name}</Button>
    {!choosing && <ErrorNote>{ask.error}</ErrorNote>}
    {choosing && <Sheet title={`Which ${material}?`} onClose={() => setChoosing(false)}>
      {fits.length === 0 && <p>No {material} is loaded in {name}. Load some, then try again.</p>}
      <div className="stack">{fits.map((s) => <Button key={`${s.unit}-${s.slot}`} className="wide" busy={ask.busy} icon={<i className="swatch" style={{ background: s.color }} />} onClick={() => void ask.run(s)}>{s.label}</Button>)}</div>
      <ErrorNote>{ask.error}</ErrorNote>
    </Sheet>}
  </>;
}

export default { id: "prints", title: "Prints", path: "/prints", also: ["/print"], icon: Cube, order: 3, Screen: Prints } satisfies Feature;
