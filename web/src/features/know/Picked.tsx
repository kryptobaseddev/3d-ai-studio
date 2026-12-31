import { useQueryClient } from "@tanstack/react-query";
import { useId } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { type Advice, type Job, jobs } from "../../lib/schemas";
import { Button, ErrorNote, Switch, useHelp } from "../../ui";
import { Sources } from "./Sources";
import "./know.css";

const Why = ({ a }: { a: Advice }) => <><p>{a.say} {a.why}</p><Sources of={a.sources} /></>;

/** What was set for the shape of this model, each with a switch, and ideas that are left to the person. */
export function Picked({ job: j }: { job: Job }) {
  const qc = useQueryClient();
  const tune = useAction(async (rule: string, on: boolean) => { await api("/api/prints/tune", { job: j.job, rule, on }); await qc.invalidateQueries({ queryKey: jobs.queryKey }); });
  const a = j.advice;
  if (!a || !(a.used.length + a.off.length + a.ideas.length)) return null;
  const set = [...a.used.map((x) => ({ x, on: true })), ...a.off.map((x) => ({ x, on: false }))].sort((p, q) => p.x.id.localeCompare(q.x.id));
  return (
    <section className="card picked-for">
      {set.length > 0 && <h2>Picked for this model</h2>}
      <fieldset disabled={tune.busy}>
        {set.map(({ x, on }) => <Switch key={x.id} label={x.name} help={<Why a={x} />} checked={on} onChange={(v) => void tune.run(x.id, v)} />)}
        {a.ideas.length > 0 && <h2>Ideas</h2>}
        {a.ideas.map((x) => <Idea key={x.id} a={x} use={() => void tune.run(x.id, true)} />)}
      </fieldset>
      {tune.busy && <p role="status" className="soft">Making the print again</p>}
      <ErrorNote>{tune.error}</ErrorNote>
    </section>
  );
}

function Idea({ a, use }: { a: Advice; use: () => void }) {
  const { button, note } = useHelp(a.name, <Why a={a} />, useId());
  return <div className="know-idea"><b>{a.name}</b>{button}<Button onClick={use} aria-label={`Use ${a.name}`}>Use it</Button>{note}</div>;
}
