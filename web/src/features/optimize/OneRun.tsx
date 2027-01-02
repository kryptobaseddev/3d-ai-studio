import { Check, DownloadSimple, Minus } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { api, call } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { home, jobs } from "../../lib/schemas";
import { duration } from "../../lib/text";
import { Button, ErrorNote, Field, Options, Page, Skeleton } from "../../ui";
import { CameraView } from "../printers/CameraView";
import { ApprovePrint } from "../prints/Approve";
import { PrintOn } from "../prints/PrintOn";
import { and } from "../know/types";
import { Run, run as load, type Step } from "./data";
import "./optimize.css";

type Send = (path: string, body?: Record<string, unknown>) => Promise<unknown>;

/** One run: the step it is at, and nothing else. It goes on by itself when the printer is done. */
export function OneRun({ id }: { id: string }) {
  const q = load(id), qc = useQueryClient(), { data: r, error } = useQuery(q);
  const act = useAction(async (path: string, body?: Record<string, unknown>) => {
    qc.setQueryData(q.queryKey, await call(Run, `/api/optimize/${path}`, { id, ...body }));
    await Promise.all([["/api/optimize"], jobs.queryKey].map((queryKey) => qc.invalidateQueries({ queryKey, exact: true })));
  });
  const head = useRef<HTMLHeadingElement>(null), was = useRef(r && `${r.at}-${r.steps[r.at]?.round}`), now = r && `${r.at}-${r.steps[r.at]?.round}`;
  useEffect(() => { if (now && was.current && was.current !== now) { head.current?.focus({ preventScroll: true }); window.scrollTo({ top: 0, behavior: "smooth" }); } was.current = now; }, [now]);
  if (!r) return <Page title="Optimize">{error ? <><ErrorNote>{error.message}</ErrorNote><p><Link to="/optimize">Start a new one</Link></p></> : <Skeleton />}</Page>;
  const s = r.steps[r.at], n = r.steps.filter((x) => x.state === "done" || x.state === "skipped").length;
  return (
    <Page title={r.kind === "printer" ? `Optimize ${r.printer}` : `Optimize ${r.filament?.name}`} headRef={head} intro={r.kind === "printer" ? `Bambu Lab ${r.model_name}` : `On ${r.printer}`}>
      <div className="stack tight"><progress max={r.steps.length} value={n} aria-label="Steps done" /><p className="soft">{r.over ? "All done" : `Step ${r.at + 1} of ${r.steps.length}`}</p></div>
      {r.said && <p className="opt-said" role="status"><Check size={20} weight="bold" aria-hidden />{r.said}</p>}
      {s ? <Now key={`${s.id}-${s.round}`} r={r} s={s} send={act.run} busy={act.busy} error={act.error} /> : <Over r={r} />}
      <details><summary>All steps</summary><ul className="opt-steps">{r.steps.map((x, i) => <li key={x.id} aria-current={i === r.at ? "step" : undefined}>
        {x.state === "done" ? <Check size={18} weight="bold" aria-label="Done" /> : x.state === "skipped" ? <Minus size={18} aria-label="Skipped" /> : <i aria-hidden />}
        <span><b>{x.name}</b>{x.say && <small>{x.say}</small>}</span>
        {i !== r.at && <Button kind="quiet" busy={act.busy} onClick={() => void act.run("redo", { step: x.id })}>{x.state === "todo" ? "Go to" : "Again"}</Button>}</li>)}</ul></details>
    </Page>
  );
}

function Now({ r, s, send, busy, error }: { r: Run; s: Step; send: Send; busy: boolean; error?: string | null }) {
  const answer = (a: Record<string, unknown> = {}) => void send("answer", { step: s.id, answer: a });
  const done = s.done && <Button kind="main" className="wide" busy={busy} onClick={() => answer()}>{s.done}</Button>;
  return (
    <section className="card">
      <div className="stack tight"><h2>{s.name}</h2><p>{s.why}</p>{s.round > 1 && <p className="soft">Round {s.round}</p>}</div>
      {s.todo ? <><ul className="opt-todo">{s.todo.map((x) => <li key={x.id}><label><input type="checkbox" /><span><b>{x.name}</b><small>{x.do}</small></span></label></li>)}</ul>{done}</>
        : s.measures ? <Own r={r} s={s} busy={busy} done={() => answer()} />
          : s.id === "dry" ? <>{s.dry && <p className="opt-big">{s.dry.temp_c} °C{s.dry.hours ? `, ${s.dry.hours} hours` : ""}</p>}{done}</>
            : s.state === "look" ? <Look r={r} s={s} busy={busy} answer={answer} />
              : s.state === "printing" ? <Printing r={r} s={s} send={send} busy={busy} />
                : s.state === "made" && s.job ? <Ready r={r} s={s} job={s.job} send={send} busy={busy} />
                  : <>{s.state === "failed" && <><p>{r.printer} says this print failed or was stopped.</p><p><Link to="/guide" search={{ tab: "problems" }}>Find out why</Link></p></>}
                    <Button kind="main" className="wide" busy={busy} onClick={() => void send(s.state === "failed" ? "retry" : "print")}>{s.state === "failed" ? "Try again" : "Get the test ready"}</Button>
                    {s.state === "failed" && <Button kind="quiet" busy={busy} onClick={() => void send("printed")}>It did come out</Button>}</>}
      <ErrorNote>{error}</ErrorNote>
      <div><Button kind="quiet" busy={busy} onClick={() => void send("skip")}>Skip this step</Button></div>
    </section>
  );
}

/** The printer's own measuring moves it, so it is a button that says what will happen. */
function Own({ r, s, done, busy }: { r: Run; s: Step; done: () => void; busy: boolean }) {
  const may = useMay()("prints"), [said, setSaid] = useState("");
  const go = useAction(async () => setSaid((await api<{ text: string }>("/api/printer/hands-on", { name: r.printer, action: "calibrate" })).text));
  return <><p>{s.look} It measures {and(s.measures!)}.</p>
    {said ? <p role="status">{said}</p> : may && <Button kind="main" className="wide" busy={go.busy} onClick={() => void go.run()}>The plate is empty, start</Button>}
    <ErrorNote>{go.error}</ErrorNote>{go.error && <p>You can also start it on the printer's screen, under Calibration.</p>}<Button kind={said || go.error || !may ? "main" : "plain"} className="wide" busy={busy} onClick={done}>{s.done}</Button></>;
}

function Ready({ r, s, job, send, busy }: { r: Run; s: Step; job: string; send: Send; busy: boolean }) {
  const qc = useQueryClient(), { data } = useQuery(jobs), { data: h } = useQuery(home), may = useMay()("prints");
  const j = data?.jobs.find((x) => x.job === job), p = h?.printers.find((x) => x.name === r.printer);
  const again = () => void Promise.all([jobs.queryKey, load(r.id).queryKey].map((queryKey) => qc.invalidateQueries({ queryKey })));
  const mine = r.starts && p?.allow_start && may;
  return <>
    <Picture job={job} name={s.name} />
    <p className="soft">{[s.slice?.print_time, s.slice?.filament_g != null && `${Math.round(s.slice.filament_g)} g`].filter(Boolean).join(", ")}</p>
    {!j ? <Skeleton rows={1} /> : j.waiting ? <ApprovePrint job={j} ask={j.waiting} done={again} />
      : mine ? <PrintOn job={j} p={p} done={again} />
        : <><p>{r.starts ? `Starting prints from here is off for ${r.printer}.` : `Print this file in your own way, such as with Bambu Studio or a memory card.`} {r.starts && <Link to="/printers">Printers</Link>}</p>
          <a className="btn main wide" href={`/files/${job}/print.gcode.3mf`}><DownloadSimple size={20} aria-hidden /><span>Save the print file</span></a></>}
    <Button busy={busy} onClick={() => void send("printed")}>It is printed</Button>
  </>;
}

const Picture = ({ job, name }: { job: string; name: string }) => <img className="opt-pic" src={`/files/${job}/preview.png`} alt={`The test for ${name.toLowerCase()}`} />;

function Printing({ r, s, send, busy }: { r: Run; s: Step; send: Send; busy: boolean }) {
  const [eye, setEye] = useState(false), n = s.now;
  return <>
    <div className="far"><b>{n?.busy ? "Printing" : n && !n.online ? `${r.printer} can't be reached right now` : n?.state_text || "Sent"}</b>{n?.progress_percent != null && <strong>{n.progress_percent}%</strong>}</div>
    <progress max={100} value={n?.progress_percent ?? undefined} aria-label="Print progress" />
    {!!n?.minutes_left && <p className="soft">{duration(n.minutes_left)} left. You can leave this page.</p>}
    {eye && <CameraView name={r.printer} />}
    <div className="row"><Button onClick={() => setEye(!eye)}>{eye ? "Hide camera" : "Camera"}</Button>{!n?.busy && <Button busy={busy} onClick={() => void send("printed")}>It is printed</Button>}</div>
  </>;
}

function Look({ r, s, busy, answer }: { r: Run; s: Step; busy: boolean; answer: (a: Record<string, unknown>) => void }) {
  const [v, setV] = useState<Record<string, string>>({}), set = (k: string) => (x: string) => setV((o) => ({ ...o, [k]: x }));
  const save = (ready: boolean, a: () => Record<string, unknown>) => <Button kind="main" className="wide" busy={busy} disabled={!ready} onClick={() => answer(a())}>Save and go on</Button>;
  const of = (all: { value: number; label: string }[]) => all.map((o) => ({ value: String(o.value), label: o.label }));
  return <>
    {s.job && <Picture job={s.job} name={s.name} />}
    <p>{s.look}</p>
    {s.fields ? <><div className="opt-fields">{s.fields.map((f) => <Field key={f.id} label={f.label}>{(id) => <input id={id} type="text" inputMode="decimal" placeholder={f.expected.toFixed(2)} value={v[f.id] ?? ""} onChange={(e) => set(f.id)(e.target.value.replace(",", "."))} />}</Field>)}</div>
      {save(s.fields.every((f) => Number(v[f.id]) > 0), () => Object.fromEntries(s.fields!.map((f) => [f.id, Number(v[f.id])])))}</>
      : s.slopes && s.bridges ? <><Options tight label={s.labels?.slope ?? "Slope"} value={v.slope ?? null} onChange={set("slope")} options={of(s.slopes)} /><Options tight label={s.labels?.bridge ?? "Bridge"} value={v.bridge ?? null} onChange={set("bridge")} options={of(s.bridges)} />
        {save(!!v.slope && !!v.bridge, () => ({ slope: Number(v.slope), bridge: Number(v.bridge) }))}</>
        : s.choices ? <><Options label="What do you see?" value={v.choice ?? null} onChange={set("choice")} options={s.choices.map((c) => ({ value: c.id, label: c.label, fact: c.about }))} />{save(!!v.choice, () => ({ choice: v.choice }))}</>
          : <><Options tight label="Which is best?" value={v.pick ?? null} onChange={set("pick")} options={[...of(s.options ?? []), ...(s.none ? [{ value: "none", label: s.none }] : [])]} />
            {save(!!v.pick, () => (v.pick === "none" ? { choice: "none" } : { pick: Number(v.pick) }))}</>}
    {r.kind === "filament" && s.round >= 3 && <p className="soft">This is the last round.</p>}
  </>;
}

const Over = ({ r }: { r: Run }) => (
  <section className="card"><h2>{r.kind === "printer" ? `${r.printer} is set up` : `${r.filament?.name} is set up`}</h2>
    <p>{r.kind === "printer" ? "Every print you get ready for it uses this by itself." : `Every print in it on ${r.printer} uses this by itself.`}</p>
    <div className="row"><Link to="/optimize" className="btn main"><span>{r.kind === "printer" ? "Optimize a filament" : "Optimize another"}</span></Link><Link to="/prints" className="btn plain"><span>My prints</span></Link></div></section>
);
