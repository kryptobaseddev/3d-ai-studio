import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { printers } from "../../lib/schemas";
import { ErrorNote, Field, Button, Skeleton } from "../../ui";
import { OF_PRINTER, problems, type Fix, type Problem } from "./data";
import "./optimize.css";

/** What to try when a print goes wrong, likeliest first. What helped here before is said beside it. */
export function Problems() {
  const { data, error } = useQuery(problems), { data: p } = useQuery(printers), [words, setWords] = useState("");
  const models = new Set(p?.printers.map((x) => x.model));
  const fits = (x: Problem) => words.toLowerCase().split(/\s+/).every((w) => `${x.name} ${x.looks} ${x.words.join(" ")}`.toLowerCase().includes(w));
  const all = data?.problems.filter(fits) ?? [];
  if (!data) return error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />;
  return <>
    <Field label="What do you see?">{(id) => <input id={id} type="search" value={words} placeholder="strings" onChange={(e) => setWords(e.target.value)} />}</Field>
    {all.length === 0 && <p>Nothing by that name. Try one plain word.</p>}
    {[...new Set(all.map((x) => x.group))].map((g) => <section key={g} className="know-list"><h2>{g}</h2>{all.filter((x) => x.group === g).map((x) => (
      <details key={x.id} className="card"><summary><span><strong>{x.name}</strong><small>{x.looks}</small></span></summary>
        <ol className="fixes">{x.steps.filter((s) => !s.printers || !models.size || s.printers.some((m) => models.has(m))).map((s) => <One key={s.do} x={x} s={s} />)}</ol></details>))}</section>)}
  </>;
}

function One({ x, s }: { x: Problem; s: Fix }) {
  const qc = useQueryClient(), [told, setTold] = useState(false);
  const tell = useAction(async (helped: boolean) => { await api("/api/problems/tell", { problem: x.id, step: s.do, helped }); setTold(true); await qc.invalidateQueries({ queryKey: problems.queryKey }); });
  return <li><p><b>{s.do}</b> {s.why}</p>{s.helped.yes > 0 && <p className="soft">Helped here {s.helped.yes === 1 ? "once" : `${s.helped.yes} times`}.</p>}
    <div className="row">{s.test && <Link to="/optimize" search={{ only: s.test, what: OF_PRINTER.includes(s.test) ? "printer" : "filament" }} className="btn plain"><span>{s.test === "dry" ? "Drying time" : s.test === "own" ? "Measure" : "Print the test"}</span></Link>}
      {told ? <span className="soft" role="status">Noted</span> : <><Button kind="quiet" busy={tell.busy} onClick={() => void tell.run(true)}>Helped</Button><Button kind="quiet" busy={tell.busy} onClick={() => void tell.run(false)}>Didn't</Button></>}</div>
    <ErrorNote>{tell.error}</ErrorNote></li>;
}
