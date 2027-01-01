import { Camera, Lightbulb, MinusCircle, Pause, Play, Stop } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { z } from "zod";
import { api, call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { useReach } from "../../lib/reach";
import { now, type Live } from "../../lib/schemas";
import { duration, nice } from "../../lib/text";
import { Button, Choices, ErrorNote, Sheet, Skeleton } from "../../ui";
import { CameraView } from "./CameraView";
import { useLive } from "./live";
import "./printers.css";

const clock = (minutes: number) => new Date(Date.now() + minutes * 60_000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });

/** How far the print is. */
export function Progress({ s }: { s: Live }) {
  const facts = [s.minutes_left ? `${duration(s.minutes_left)} left` : "", s.minutes_left && s.state === "RUNNING" ? `done around ${clock(s.minutes_left)}` : "", s.layers && s.layer != null ? `layer ${s.layer} of ${s.layers}` : ""].filter(Boolean).join(", ");
  return (
    <div className="stack">
      <div className="far"><b className="job">{s.job ? nice(s.job) : s.state_text}</b><strong>{s.progress_percent ?? 0}%</strong></div>
      <progress max={100} value={s.progress_percent ?? undefined} aria-label="Print progress" />
      <p className="soft">{s.state === "RUNNING" ? facts : [s.state_text, facts].filter(Boolean).join(", ")}</p>
    </div>
  );
}

const Models = z.object({ can: z.boolean(), bed: z.array(z.number()).optional(), objects: z.array(z.object({ id: z.number(), name: z.string(), skipped: z.boolean(), box: z.array(z.number()).length(4).nullish() })) });

/** Leaves a model that failed out of the rest of the print, so the others can finish. */
function LeaveOut({ name }: { name: string }) {
  const key = ["/api/printer/models", name], qc = useQueryClient(), [open, setOpen] = useState(false), [out, setOut] = useState<number[]>([]);
  const { data } = useQuery({ queryKey: key, queryFn: () => call(Models, `/api/printer/models?name=${encodeURIComponent(name)}`), refetchInterval: open ? 5000 : 60_000, retry: false });
  const go = useAction(async () => { await api("/api/printer/control", { name, action: "skip", value: out }); setOut([]); setOpen(false); await qc.invalidateQueries({ queryKey: key }); });
  const all = data?.objects ?? [], left = all.filter((o) => !o.skipped), [w = 256, d = 256] = data?.bed ?? [];
  if (!data?.can || left.length < 2) return null;
  const flip = (id: number) => setOut((x) => (x.includes(id) ? x.filter((y) => y !== id) : [...x, id]));
  const close = () => { setOpen(false); setOut([]); }, tooMany = out.length >= left.length;
  return <><Button icon={<MinusCircle size={20} />} onClick={() => setOpen(true)}>Leave one out</Button>
    {open && <Sheet title="Which one failed?" onClose={close} foot={<Button kind="danger" busy={go.busy} disabled={!out.length || tooMany} onClick={() => void go.run()}>{out.length > 1 ? `Stop printing these ${out.length}` : "Stop printing this one"}</Button>}><div className="stack">
      <svg className="leave-out" viewBox={`0 0 ${w} ${d}`} aria-hidden><rect width={w} height={d} rx={8} />{all.map((o) => o.box && <rect key={o.id} className={o.skipped ? "gone" : out.includes(o.id) ? "out" : "on"} x={o.box[0]} y={d - o.box[3]} width={o.box[2] - o.box[0]} height={o.box[3] - o.box[1]} rx={3} onClick={o.skipped ? undefined : () => flip(o.id)} />)}</svg>
      <ul className="things" aria-label="Models">{all.map((o) => <li key={o.id}><button type="button" aria-pressed={out.includes(o.id)} disabled={o.skipped} onClick={() => flip(o.id)}><b>{o.name}</b><small>{o.skipped ? "Left out" : ""}</small></button></li>)}</ul>
      {tooMany && <p role="status">That is all of them. Use Stop print instead.</p>}<ErrorNote>{go.error}</ErrorNote></div></Sheet>}</>;
}

/** Pause, go on, stop, light and speed for a print that is running. */
export function PrintButtons({ name, s }: { name: string; s: Live }) {
  const qc = useQueryClient();
  const [ask, setAsk] = useState(false);
  const act = useAction(async (action: string, value?: string) => {
    await api("/api/printer/control", { name, action, value });
    await qc.invalidateQueries({ queryKey: now.queryKey });
  });
  const stop = useAction(async () => { await api("/api/printer/control", { name, action: "cancel" }); setAsk(false); await qc.invalidateQueries({ queryKey: now.queryKey }); });
  const { away } = useReach();
  if (s.developer_mode === false) return null;
  return (
    <fieldset className="bare" disabled={!!away}>
      <div className="row">
        {s.state === "RUNNING" && <Button icon={<Pause size={20} />} busy={act.busy} onClick={() => act.run("pause")}>Pause</Button>}
        {s.state === "PAUSE" && <Button kind="main" icon={<Play size={20} />} busy={act.busy} onClick={() => act.run("resume")}>Resume</Button>}
        {s.busy && <Button kind="danger" icon={<Stop size={20} />} onClick={() => setAsk(true)}>Stop print</Button>}
        {(s.state === "RUNNING" || s.state === "PAUSE") && <LeaveOut name={name} />}
        {s.light && <Button icon={<Lightbulb size={20} weight={s.light === "on" ? "fill" : "regular"} />} busy={act.busy} onClick={() => act.run("light", s.light === "on" ? "off" : "on")}>{s.light === "on" ? "Light off" : "Light on"}</Button>}
      </div>
      {s.state === "RUNNING" && s.speed && <Choices label="Speed" value={s.speed} onChange={(v) => void act.run("speed", v)}
        options={[["silent", "Quiet"], ["standard", "Normal"], ["sport", "Fast"], ["ludicrous", "Fastest"]].map(([value, label]) => ({ value, label }))} />}
      <ErrorNote>{act.error}</ErrorNote>
      {ask && <Sheet title="Stop this print?" onClose={() => setAsk(false)}><p>It can't be continued afterwards.</p><ErrorNote>{stop.error}</ErrorNote>
        <Button kind="danger" busy={stop.busy} onClick={() => stop.run()}>Stop print</Button></Sheet>}
    </fieldset>
  );
}

export function Problems({ s }: { s: Live }) {
  return s.problems.map((x) => <p key={x.code} className="error"><span>{x.help.startsWith("http") ? <>The printer reports a problem. <a href={x.help} target="_blank" rel="noreferrer">See what it means</a></> : x.help} <small>({x.code})</small></span></p>);
}

/** One print that is going on now, with everything needed to follow it. */
export function Running({ name, watch }: { name: string; watch?: boolean }) {
  const { live: s, error } = useLive(name);
  const [camera, setCamera] = useState(!!watch);
  return (
    <section className={watch ? "card running watch" : "card running"} aria-label={`Printing on ${name}`}>
      {camera && <div className="eye"><CameraView name={name} /></div>}
      <div className="stack">
        <header className="p-head"><h2>{name}</h2><Button kind="quiet" icon={<Camera size={20} />} aria-pressed={camera} onClick={() => setCamera(!camera)}>{camera ? "Hide camera" : "Camera"}</Button></header>
        {error && <ErrorNote>{error}</ErrorNote>}
        {!s && !error && <Skeleton rows={1} height={90} />}
        {s && <><Progress s={s} /><Problems s={s} /><PrintButtons name={name} s={s} /></>}
      </div>
    </section>
  );
}
