import { ArrowClockwise } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { z } from "zod";
import { call, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Switch } from "../../ui";
import { when } from "./changes";

const State = z.object({ version: z.string().nullable(), at: z.number().nullable(), say: z.string().nullable(), auto: z.boolean(), checked: z.number().nullable(), problem: z.string().nullable() });
const knowledge = load("/api/knowledge", State);

/** What the app knows about printing. It is renewed by itself, apart from the app. */
export function Knowledge() {
  const qc = useQueryClient(), { data: d, error } = useQuery(knowledge);
  const say = useAction(async (what: Record<string, unknown>) => { qc.setQueryData(knowledge.queryKey, await call(State, "/api/knowledge", what)); });
  if (!d?.version) return error ? <section className="card"><h2>Print knowledge</h2><ErrorNote>{error.message}</ErrorNote></section> : null;
  return (
    <section className="card updates">
      <h2>Print knowledge</h2>
      <dl className="versions"><div><dt>In use</dt><dd><b>{d.version}</b>{d.at && <span className="soft">{when(new Date(d.at).toISOString())}</span>}</dd></div></dl>
      {d.say && <p className="soft">{d.say}</p>}
      <Switch label="Get new knowledge by itself" checked={d.auto} onChange={(auto) => void say.run({ auto })} />
      <ErrorNote>{say.error ?? d.problem}</ErrorNote>
      <div className="row"><Button icon={<ArrowClockwise size={20} />} busy={say.busy} onClick={() => void say.run({ check: true })}>Check now</Button><Link to="/guide" className="btn plain"><span>Print guide</span></Link></div>
    </section>
  );
}
