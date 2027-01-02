import { DownloadSimple, Export, Eye, EyeSlash, FolderOpen, NotePencil, PaintBrush, PaperPlaneTilt, PencilSimple, Printer, TextT, Trash, Wall } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { z } from "zod";
import { api, call } from "../../lib/api";
import { plain } from "../../lib/checks";
import { useAction, useMay } from "../../lib/hooks";
import { useSeen } from "../../lib/notify";
import { home, jobs, type Job, type Saved, type Slot } from "../../lib/schemas";
import { Button, ErrorNote, Field, Page, Sheet, Skeleton } from "../../ui";
import { Kind } from "../../ui/Kind";
import { ModelPage } from "../../ui/ModelPage";
import { useLive } from "../printers/live";
import { Picked } from "../know/Picked";
import { SaveToLibrary } from "../library/Save";
import { ChangeModel } from "../tools/ChangeModel";
import { ApprovePrint } from "./Approve";
import { useTidy } from "./Tidy";
import { count } from "./Tune";
import "./prints.css";

const Viewer = lazy(() => import("../../ui/Viewer"));
const PlaceFins = lazy(() => import("./PlaceFins"));
const Opened = z.object({ opened: z.boolean(), reason: z.string().nullish() });

export function OneJob({ id, slot }: { id: string; slot?: string }) {
  const { data, error } = useQuery({ ...jobs, refetchInterval: 15_000 });
  const j = data?.jobs.find((x) => x.job === id);
  if (!data) return <Page title="Print">{error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />}</Page>;
  if (!j) return <Page title="Not here any more"><p><Link to="/prints">Back to My prints</Link></p></Page>;
  return <Shown j={j} slot={slot} />;
}

function Shown({ j, slot }: { j: Job; slot?: string }) {
  const id = j.job;
  useSeen(`job:${id}`, j.made);
  const qc = useQueryClient();
  const refetch = () => void qc.invalidateQueries({ queryKey: jobs.queryKey });
  const { data: h } = useQuery(home);
  const [said, say] = useState<string>();
  const [sheet, setSheet] = useState<"edit" | "export" | "fins">();
  const navigate = useNavigate();
  const open = useAction(async (to: "studio" | "connect") => {
    const r = await call(Opened, to === "studio" ? "/api/open" : "/api/open-connect", { job: id });
    if (!r.opened) throw new Error(r.reason || "It did not open.");
    say(to === "studio" ? "Opened in Bambu Studio. Check the preview there, then press Print." : "Opened in Bambu Connect. Pick your printer there, then press Send.");
  });
  const tidy = useTidy({ keys: [id], hidden: j.hidden, done: (how) => { if (how === "delete" || !j.hidden) void navigate({ to: "/prints" }); } });
  const may = useMay();
  const same = h?.printers.filter((p) => may("prints") && p.model.toUpperCase() === j.printer) ?? [];
  const mine = same.filter((p) => p.allow_start);
  const direct = j.slice.sliced && !j.waiting && mine.length > 0;
  const off = j.slice.sliced && !j.waiting && !mine.length ? same[0] : undefined;
  const asked = useRef<HTMLDivElement>(null), before = useRef(j.waiting?.ticket);
  useEffect(() => {                                    // the question opens above the button that was pressed, so bring it into view
    if (j.waiting && j.waiting.ticket !== before.current) asked.current?.scrollIntoView({ block: "start", behavior: "smooth" });
    before.current = j.waiting?.ticket;
  }, [j.waiting?.ticket]);
  const changed = j.changes ? count(j.changes) : 0;
  const look = plain([...j.issues, ...j.warnings]);
  const ready = j.ready_sliced;
  const chosen: [string, ReactNode][] = [
    ["Kind", ready ? "Sliced already" : <Kind adjustable={j.adjustable} />], ["Printer", j.printer], ...(j.colors ? [["Colors", <span className="hues">{j.colors.map((c) => <span key={c.filament} className="with-swatch"><i className="swatch" style={{ background: c.color }} />{c.grams != null ? `${c.grams < 1 ? c.grams.toFixed(1) : Math.round(c.grams)} g` : ""}</span>)}</span>] as [string, ReactNode]] : []),
    ["Filament", j.tuned_for || j.material], ...(ready ? [] : [["Made for", h?.goals[j.goal]?.label ?? j.goal] as [string, ReactNode]]), ...(j.slice.slicer ? [["Sliced with", j.slice.slicer] as [string, ReactNode]] : []),
    ...(j.fins && (j.fins.fins || j.fins.braces) ? [["Fins", `${[j.fins.fins && `${j.fins.fins} fin${j.fins.fins === 1 ? "" : "s"}`, j.fins.braces && `${j.fins.braces} brace${j.fins.braces === 1 ? "" : "s"}`].filter(Boolean).join(", ")} to snap off`] as [string, ReactNode]] : []),
    ...(j.color_cost?.minutes != null ? [["Color changes", `${j.color_cost.changes}, adding ${j.color_cost.minutes} min and ${j.color_cost.grams?.toFixed(1)} g`] as [string, ReactNode]] : []),
    ...(changed ? [["Settings", `${changed} changed`] as [string, ReactNode]] : [])];
  return (
    <ModelPage back={{ to: "/prints", label: "My prints" }} name={j.name} note={j.note || undefined} actions={[
      ...(ready ? [] : [{ label: "Edit", icon: <PencilSimple size={20} aria-hidden />, run: () => void navigate({ to: "/print", search: { job: id } }) }]),
      { label: j.hidden ? "Show" : "Hide", icon: j.hidden ? <Eye size={20} aria-hidden /> : <EyeSlash size={20} aria-hidden />, busy: tidy.hide.busy, run: () => void tidy.hide.run() },
      { label: "Delete", icon: <Trash size={20} aria-hidden />, danger: true, run: tidy.ask },
      { label: "Export", icon: <Export size={20} aria-hidden />, run: () => setSheet("export") },
      ...(j.fins?.file !== undefined ? [{ label: "Place fins", icon: <Wall size={20} aria-hidden />, run: () => setSheet("fins") }] : [])]}
      view={ready ? j.files.preview ? <img className="sliced-view" src={`/files/${id}/preview.png?t=${j.made}`} alt={`${j.name} on the plate`} /> : undefined : <Suspense fallback={<div className="viewer-wait" />}><Viewer url={`/files/${id}/print.${j.colors ? "glb" : "stl"}?view=${j.made}`} kind={j.colors ? "glb" : "stl"} bed={j.printer === "A1" ? 256 : 320} /></Suspense>}>
          {tidy.sheet}
          {sheet === "fins" && <Suspense fallback={null}><PlaceFins job={j} onClose={() => setSheet(undefined)} done={refetch} /></Suspense>}
          {j.waiting && <div ref={asked} className="asked"><ApprovePrint job={j} ask={j.waiting} done={refetch} /></div>}
          <section className="card">
            <h2>{j.slice.sliced ? "Ready to print" : "One step left"}</h2>
            <dl className="stats">
              {j.slice.print_time && <div><dt>Takes</dt><dd>{j.slice.print_time}</dd></div>}
              {j.slice.filament_g != null && <div><dt>Uses</dt><dd>{Math.round(j.slice.filament_g)} g</dd></div>}
              {j.size_mm.length === 3 && <div><dt>Size</dt><dd>{j.size_mm.map((n) => Math.round(n)).join(" x ")} mm</dd></div>}
            </dl>
            {!!j.slice.time_parts?.length && <TimeParts parts={j.slice.time_parts} />}
            {look.length > 0 && <ul className="look">{look.map((n) => <li key={n}>{n}</li>)}</ul>}
            {!j.slice.sliced && <p>{j.slice.reason}</p>}
            <ErrorNote>{open.error}</ErrorNote>
            {said && <p role="status">{said}</p>}
            {off && <p>Printing from here is off for {off.name}. <Link to="/printers">Turn it on under Printers</Link>, or download the file.</p>}
            <div className="row">
              {h?.can_open_studio && <Button kind={direct ? "plain" : "main"} icon={<FolderOpen size={20} />} busy={open.busy} onClick={() => void open.run("studio")}>Open in Bambu Studio</Button>}
              {h?.can_open_connect && j.slice.sliced && <Button icon={<PaperPlaneTilt size={20} />} busy={open.busy} onClick={() => void open.run("connect")}>Send with Bambu Connect</Button>}
              {h && !h.can_open_studio && !direct && !j.waiting && <Button kind="main" icon={<DownloadSimple size={20} />} onClick={() => setSheet("export")}>Download to print</Button>}
            </div>
          </section>
          {direct && <div className="print-now">{mine.map((p) => <PrintOn key={p.name} job={j} p={p} want={slot} done={refetch} />)}</div>}
          <section className="card">
            <dl className="chosen">{chosen.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
            <div className="row">{!ready && <><Button icon={<PaintBrush size={20} aria-hidden />} onClick={() => void navigate({ to: "/plate", search: { from: `print:${id}`, printer: j.printer.toLowerCase() } })}>Paint and arrange</Button><ChangeModel from={`print:${id}`} /><SaveToLibrary from={`print:${id}`} /><Button icon={<TextT size={20} />} onClick={() => void navigate({ to: "/add", search: { from: `print:${id}` } })}>Add text or an image</Button></>}<Button icon={<NotePencil size={20} />} onClick={() => setSheet("edit")}>Name and note</Button></div>
          </section>
          {!ready && <Picked job={j} />}
      {sheet === "edit" && <Edit j={j} onClose={() => setSheet(undefined)} />}
      {sheet === "export" && <ExportSheet j={j} onClose={() => setSheet(undefined)} />}
    </ModelPage>
  );
}

const span = (s: number) => s < 60 ? `${Math.round(s)} s` : s < 3600 ? `${Math.round(s / 60)} min` : `${Math.floor(s / 3600)} h ${Math.round(s % 3600 / 60)} min`;
/** What the print time goes to, longest first, so it shows what is worth changing. */
function TimeParts({ parts }: { parts: { what: string; seconds: number }[] }) {
  const all = parts.reduce((n, p) => n + p.seconds, 0);
  return <details><summary>Where the time goes</summary>
    <dl className="chosen parts">{parts.map((p) => <div key={p.what} style={{ "--share": `${p.seconds / all * 100}%` } as CSSProperties}><dt>{p.what}</dt><dd>{span(p.seconds)}</dd></div>)}</dl></details>;
}

function Edit({ j, onClose }: { j: Job; onClose: () => void }) {
  const qc = useQueryClient();
  const [name, setName] = useState(j.name);
  const [note, setNote] = useState(j.note);
  const save = useAction(async () => { await api("/api/job/edit", { job: j.job, name, note }); await qc.invalidateQueries({ queryKey: jobs.queryKey }); onClose(); });
  return (
    <Sheet title="Name and note" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        <Field label="Name">{(id) => <input id={id} type="text" required maxLength={80} autoFocus value={name} onChange={(e) => setName(e.target.value)} />}</Field>
        <Field label="Note">{(id) => <textarea id={id} rows={4} maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} />}</Field>
        <ErrorNote>{save.error}</ErrorNote>
        <Button kind="main" type="submit" busy={save.busy}>Save</Button>
      </form>
    </Sheet>
  );
}

/** To use a print outside this app. Each choice says what it opens in. */
function ExportSheet({ j, onClose }: { j: Job; onClose: () => void }) {
  const at = (f: string) => `/files/${j.job}/${f}`;
  const rows = [
    ...(j.slice.sliced ? [{ file: "print.gcode.3mf", name: "Print file", kind: "3MF", use: "Ready to print, with these settings" }] : []),
    ...(j.ready_sliced ? [] : [{ file: "print.stl", name: "3D model", kind: "STL", use: "The shape, for any 3D or slicer app" },
    { file: "bambu-settings.zip", name: "Print settings", kind: "ZIP", use: "To import into Bambu Studio" }])];
  return (
    <Sheet title="Export" onClose={onClose}>
      <div className="stack">{rows.map((r) => <a key={r.file} className="found" href={at(r.file)}><DownloadSimple size={24} aria-hidden /><span><b>{r.name}</b><small>{r.use}</small></span><small className="kind">{r.kind}</small></a>)}</div>
      {!j.slice.sliced && <p>In Bambu Studio, open the 3D model, import the settings, and choose "{j.settings.process}" and "{j.settings.filament}".</p>}
    </Sheet>
  );
}

/** Only for printers that accept prints from here. This asks; the next card is where a person says yes. When it can't ask, it says why. */
function PrintOn({ job: j, p, want, done }: { job: Job; p: Saved; want?: string; done: () => void }) {
  const { live, error } = useLive(p.name);
  const [choosing, setChoosing] = useState(false);
  const ask = useAction(async (s?: Slot) => {
    await api("/api/print/request", { name: p.name, job: j.job, slot: s && [s.unit, s.slot] });
    setChoosing(false); done();
  });
  if (!live) return error ? <div className="cant" role="status"><b>{p.name} can't be reached right now</b><p>{error}</p></div>
    : <Button kind="main" className="wide" busy>Connecting to {p.name}</Button>;
  if (live.developer_mode === false) return <div className="cant" role="status"><b>{p.name} doesn't take prints from here yet</b><p>On the printer's own screen, turn on LAN Only, then Developer Mode. The print button then appears here.</p></div>;
  if (live.busy) return <div className="cant" role="status"><b>{p.name} is busy: {live.state_text.toLowerCase()}</b><p>You can start this when it is done.</p></div>;
  if (live.problems.length) return <div className="cant" role="status"><b>{p.name} reports a problem</b><p>{/^https:/.test(live.problems[0]!.help) ? <a href={live.problems[0]!.help} target="_blank" rel="noreferrer">What it means</a> : live.problems[0]!.help}</p><p>Clear it on the printer's screen, then print from here.</p></div>;
  if (live.storage_help) return <ErrorNote>{live.storage_help}</ErrorNote>;
  const fits = live.filaments.filter((s) => s.loaded && s.material?.toUpperCase() === j.material);
  const one = fits.find((s) => `${s.unit}-${s.slot}` === want) ?? (fits.length === 1 ? fits[0] : undefined);
  return <>
    {!choosing && <ErrorNote>{ask.error}</ErrorNote>}
    <Button kind="main" className="wide" icon={<Printer size={20} />} busy={ask.busy} onClick={() => (one || j.colors ? void ask.run(j.colors ? undefined : one) : setChoosing(true))}>Print on {p.name}</Button>
    {choosing && <Sheet title={`Which ${j.material}?`} onClose={() => setChoosing(false)}>
      {fits.length === 0 && <p>No {j.material} is loaded in {p.name}. Load some, then try again.</p>}
      <div className="stack">{fits.map((s) => <Button key={`${s.unit}-${s.slot}`} className="wide" busy={ask.busy} icon={<i className="swatch" style={{ background: s.color ?? undefined }} />} onClick={() => void ask.run(s)}>{s.label}</Button>)}</div>
      <ErrorNote>{ask.error}</ErrorNote>
    </Sheet>}
  </>;
}
