import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Choices, ErrorNote, Page, Skeleton } from "../../ui";
import { Problems } from "../optimize/Problems";
import { Sources } from "./Sources";
import { and, guide, type Machine, type Material, type Pair, type Setting } from "./types";
import "./know.css";

const TABS = [{ value: "filament", label: "Filament" }, { value: "together", label: "Together" }, { value: "settings", label: "Settings" }, { value: "problems", label: "Problems" }, { value: "printers", label: "Printers" }] as const;
type Tab = (typeof TABS)[number]["value"];
const STICK = { well: "Sticks well", some: "Sticks a little", no: "Doesn't stick" };
const VERDICT = { yes: "Worth it", depends: "Sometimes", no: "Skip it" };
const span = (r: (number | null)[] | null) => r && r[0] != null ? (r[0] === r[1] ? `${r[0]}` : `${r[0]} to ${r[1]}`) + " °C" : "";

/** Everything the app goes by, to read. */
export function Guide({ tab = "filament", onTab }: { tab?: Tab; onTab: (t: Tab) => void }) {
  const { data: d, error } = useQuery(guide);
  return (
    <Page title="Print guide">
      <Choices label="Show" value={tab} options={[...TABS]} onChange={onTab} />
      <ErrorNote>{error?.message}</ErrorNote>
      {tab === "problems" ? <Problems /> : !d ? !error && <Skeleton /> : d.materials.length === 0 ? <p>The guide isn't available on this computer.</p>
        : tab === "filament" ? <div className="know-list">{d.materials.map((m) => <Filament key={m.id} m={m} traits={d.traits} />)}{d.kinds.length > 0 && <h2>Special kinds</h2>}{d.kinds.map((k) => <details key={k.match} className="card"><summary><strong>{k.match[0]!.toUpperCase() + k.match.slice(1)}</strong></summary><p>{k.say}</p></details>)}</div>
          : tab === "printers" ? <div className="know-list">{d.printers.map((p) => <Printer key={p.id} p={p} />)}<h2>What the parts are called</h2>
            <dl className="know-facts card">{d.parts.map((p) => <div key={p.id}><dt>{p.name}</dt><dd>{p.say}</dd></div>)}</dl></div> : tab === "together" ? <Together all={d.pairs} />
            : [...new Set(d.settings.map((s) => s.group))].map((g) => <section key={g} className="know-list"><h2>{g}</h2>{d.settings.filter((s) => s.group === g).map((s) => <One key={s.id} s={s} />)}</section>)}
    </Page>
  );
}

function Filament({ m, traits }: { m: Material; traits: Record<string, string> }) {
  const good = Object.entries(m.traits).filter(([, n]) => n >= 2).map(([t]) => traits[t] ?? t), bad = Object.entries(m.traits).filter(([, n]) => n === 0).map(([t]) => traits[t] ?? t);
  const rows: [string, string][] = [["Good at", and(good)], ["Bad at", and(bad)], ["Goes soft at", `about ${m.softens_c} °C`], ["In an AMS", m.ams ? "Yes" : "No"], ...(m.hard_nozzle ? [["Nozzle", "Hardened"] as [string, string]] : [])];
  return (
    <details className="card">
      <summary><span><strong>{m.id}</strong><small>{m.good_for}</small></span></summary>
      <p>{m.watch_out} {m.door}</p>
      <dl className="know-facts">{rows.filter(([, v]) => v).map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      {m.makers.length > 0 && <div className="know-table"><table>
        <thead><tr><th>Type</th><th>Nozzle</th><th>Plate</th><th>Dry</th></tr></thead>
        <tbody>{m.makers.map((x) => <tr key={x.brand + x.line}><td>{x.brand} {x.line}</td><td>{span(x.nozzle_c)}</td><td>{span(x.bed_c)}</td><td>{x.dry && `${x.dry.temp_c} °C${x.dry.hours ? `, ${x.dry.hours} h` : ""}`}</td></tr>)}</tbody>
      </table></div>}
      <Sources of={m.sources} />
    </details>
  );
}

function Printer({ p }: { p: Machine }) {
  const rows: [string, string][] = [["Plate", p.bed ? `${p.bed[0]} by ${p.bed[1]} mm, up to ${p.bed_max}\u00a0°C` : ""], ["Nozzle", `${p.nozzle}, up to ${p.nozzle_max}\u00a0°C`], ["Filament from", p.feeds.join(", ")], ["How it moves", p.moves], ["Screen", p.screen],
    ["Measures itself", and([...p.measures, ...(p.flow === "itself" ? ["flow dynamics"] : [])])], ["Starts from here", p.starts ? "Yes" : "Not yet"]];
  return (
    <details className="card"><summary><span><strong>{p.name || p.id.toUpperCase()}</strong><small>{p.about}</small></span></summary>
      <p>{p.good_for} {p.watch_out}</p>
      <dl className="know-facts">{rows.filter(([, v]) => v).map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      <Sources of={p.sources} /></details>
  );
}

function Together({ all }: { all: Pair[] }) {
  const kinds = [...new Set(all.flatMap((p) => [p.a, p.b]))].sort();
  const [one, setOne] = useState("any");
  return <>
    <Choices label="With" value={one} onChange={setOne} options={[{ value: "any", label: "All" }, ...kinds.map((k) => ({ value: k, label: k }))]} />
    <div className="know-list">{all.filter((p) => one === "any" || p.a === one || p.b === one).map((p) => (
      <details key={p.a + p.b} className="card">
        <summary><span><strong>{p.a} and {p.b}</strong></span>{p.stick && <span className={`know-tag ${p.stick}`}>{STICK[p.stick]}</span>}</summary>
        <p>{p.say}</p>{p.join && <p>{p.join}</p>}{p.support && <p>As support: {p.how}</p>}{p.measured && <p className="soft">{p.measured}</p>}
        <Sources of={p.sources} />
      </details>))}</div>
  </>;
}

const One = ({ s }: { s: Setting }) => (
  <details className="card">
    <summary><span><strong>{s.name}</strong></span><span className={`know-tag ${s.verdict}`}>{VERDICT[s.verdict]}</span></summary>
    <p>{s.do}</p><p>{s.why}</p>
    <Sources of={s.sources} />
  </details>
);
