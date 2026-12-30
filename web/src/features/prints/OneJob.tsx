import { DownloadSimple, FolderOpen, PaperPlaneTilt, Printer } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useState } from "react";
import { z } from "zod";
import { api, call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { home, jobs, type Job, type Saved, type Slot } from "../../lib/schemas";
import { nice } from "../../lib/text";
import { Button, ErrorNote, Page, Sheet, Skeleton } from "../../ui";
import { useLive } from "../printers/live";
import { ApprovePrint } from "./Approve";
import { Tidy } from "./Tidy";
import { count } from "./Tune";

const Viewer = lazy(() => import("../../ui/Viewer"));
const Opened = z.object({ opened: z.boolean(), reason: z.string().nullish() });

export function OneJob({ id, slot }: { id: string; slot?: string }) {
  const { data, error, refetch } = useQuery({ ...jobs, refetchInterval: 15_000 });
  const { data: h } = useQuery(home);
  const [said, say] = useState<string>();
  const navigate = useNavigate();
  const open = useAction(async (to: "studio" | "connect") => {
    const r = await call(Opened, to === "studio" ? "/api/open" : "/api/open-connect", { job: id });
    if (!r.opened) throw new Error(r.reason || "It did not open.");
    say(to === "studio" ? "Opened in Bambu Studio. Check the preview there, then press Print." : "Opened in Bambu Connect. Pick your printer there, then press Send.");
  });
  const j = data?.jobs.find((x) => x.job === id);
  if (!data) return <Page title="Print">{error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />}</Page>;
  if (!j) return <Page title="Not here any more"><p><Link to="/prints">Back to My prints</Link></p></Page>;
  const mine = h?.printers.filter((p) => p.allow_start && p.model.toUpperCase() === j.printer) ?? [];
  const direct = j.slice.sliced && !j.waiting && mine.length > 0;
  const file = `/files/${id}/${j.slice.sliced ? "print.gcode.3mf" : "print.stl"}`;
  const notes = [...j.issues, ...j.notes];
  return (
    <Page title={nice(j.source)} intro={`${j.material} on the ${j.printer}, ${h?.goals[j.goal]?.label.toLowerCase() ?? j.goal}`}>
      <div className="split">
        <div className="job-view"><Suspense fallback={<div className="viewer-wait" />}><Viewer url={`/files/${id}/print.stl?view=${j.made}`} bed={j.printer === "A1" ? 256 : 320} /></Suspense></div>
        <div className="stack">
          {j.waiting && <ApprovePrint job={j} ask={j.waiting} done={() => void refetch()} />}
          <section className="card">
            <h2>{j.slice.sliced ? "Ready to print" : "One step left"}</h2>
            <dl className="stats">
              {j.slice.print_time && <div><dt>Takes</dt><dd>{j.slice.print_time}</dd></div>}
              {j.slice.filament_g != null && <div><dt>Uses</dt><dd>{Math.round(j.slice.filament_g)} g</dd></div>}
              <div><dt>Size</dt><dd>{j.size_mm.map((n) => Math.round(n)).join(" x ")} mm</dd></div>
            </dl>
            {!j.slice.sliced && <p>{j.slice.reason}</p>}
            <ErrorNote>{open.error}</ErrorNote>
            {said && <p role="status">{said}</p>}
            {direct && mine.map((p) => <PrintOn key={p.name} job={j} p={p} want={slot} done={() => void refetch()} />)}
            <div className="row">
              {h?.can_open_studio && <Button kind={direct ? "plain" : "main"} icon={<FolderOpen size={20} />} busy={open.busy} onClick={() => void open.run("studio")}>Open in Bambu Studio</Button>}
              {h?.can_open_connect && j.slice.sliced && <Button icon={<PaperPlaneTilt size={20} />} busy={open.busy} onClick={() => void open.run("connect")}>Send with Bambu Connect</Button>}
              {h && !h.can_open_studio && <a className={`btn ${direct ? "" : "main"}`} href={file}><DownloadSimple size={20} />Download the print file</a>}
            </div>
            {h && !h.can_open_studio && !direct && <details><summary>How to print it</summary><ol className="steps"><li>Open the downloaded file in Bambu Studio on your computer.</li>
              {!j.slice.sliced && <li>Open the settings file there once (below, under Files). Choose "{j.settings.process}" and "{j.settings.filament}".</li>}<li>Press Print there.</li></ol></details>}
          </section>
          <div className="row">
            <Link className="btn" to="/print" search={{ upload: j.source, printer: j.printer, material: j.material, goal: j.goal, from: j.changes && count(j.changes) ? j.job : undefined }}>Change my choices</Link>
            <Tidy keys={[j.job]} hidden={j.hidden} done={() => void navigate({ to: "/prints" })} />
          </div>
          {notes.length > 0 && <details className="card plain-details"><summary>What was done to it</summary><ul className="notes">{notes.map((n) => <li key={n}>{n}</li>)}</ul></details>}
          <details className="card plain-details"><summary>Files</summary><div className="row">
            <a className="btn" href={file}>Print file</a><a className="btn" href={`/files/${id}/print.stl`}>3D model (STL)</a><a className="btn" href={`/files/${id}/bambu-settings.zip`}>Bambu Studio settings</a></div></details>
        </div>
      </div>
    </Page>
  );
}

/** Only for printers that accept prints from here. This asks; the next card is where a person says yes. */
function PrintOn({ job: j, p, want, done }: { job: Job; p: Saved; want?: string; done: () => void }) {
  const { live, error } = useLive(p.name);
  const [choosing, setChoosing] = useState(false);
  const ask = useAction(async (s: Slot) => {
    await api("/api/print/request", { name: p.name, job: j.job, slot: [s.unit, s.slot] });
    setChoosing(false); done();
  });
  if (!live) return error ? <p className="soft">{p.name} can't be reached right now.</p> : null;
  if (live.developer_mode !== true) return null;
  if (live.busy) return <p className="soft">{p.name} is printing something else. You can start this when it is done.</p>;
  if (live.storage_help) return <ErrorNote>{live.storage_help}</ErrorNote>;
  const fits = live.filaments.filter((s) => s.loaded && s.material?.toUpperCase() === j.material);
  const one = fits.find((s) => `${s.unit}-${s.slot}` === want) ?? (fits.length === 1 ? fits[0] : undefined);
  return <>
    <Button kind="main" className="wide" icon={<Printer size={20} />} busy={ask.busy} onClick={() => (one ? void ask.run(one) : setChoosing(true))}>Print on {p.name}</Button>
    {!choosing && <ErrorNote>{ask.error}</ErrorNote>}
    {choosing && <Sheet title={`Which ${j.material}?`} onClose={() => setChoosing(false)}>
      {fits.length === 0 && <p>No {j.material} is loaded in {p.name}. Load some, then try again.</p>}
      <div className="stack">{fits.map((s) => <Button key={`${s.unit}-${s.slot}`} className="wide" busy={ask.busy} icon={<i className="swatch" style={{ background: s.color ?? undefined }} />} onClick={() => void ask.run(s)}>{s.label}</Button>)}</div>
      <ErrorNote>{ask.error}</ErrorNote>
    </Sheet>}
  </>;
}
