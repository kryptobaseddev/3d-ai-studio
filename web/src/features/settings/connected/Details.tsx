import { CheckCircle, Pulse, Question, Trash, WarningCircle } from "@phosphor-icons/react";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState, type ReactNode } from "react";
import { z } from "zod";
import { api, call } from "../../../lib/api";
import { CheckLine, type AgentRow } from "../../../lib/connected";
import { useAction, useMay } from "../../../lib/hooks";
import { ago } from "../../../lib/text";
import { Button, ErrorNote, Field, Sheet, Switch } from "../../../ui";
import { connectedNow } from ".";
import { program, short, status, type Row } from "./status";

const when = (at: number) => new Date(at * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
const calls = (n: number) => `${n} ${n === 1 ? "call" : "calls"}`;
const agent = (what: string, body: Record<string, unknown>) => api(`/api/account/agent/${what}`, body);

/** One agent or login: what it is, whether it is used, what it may do, and the way out. */
export function Details({ r, onClose }: { r: Row; onClose: () => void }) {
  const qc = useQueryClient(), look = () => qc.invalidateQueries(connectedNow);
  const { id } = r.it, isAgent = r.kind === "agent";
  const [name, setName] = useState(r.it.name);
  const [sure, setSure] = useState(false);
  const save = useAction(async () => { await (isAgent ? agent("rename", { id, name }) : api("/api/connected", { do: "name", id, name })); await look(); });
  const end = useAction(async () => { await (isAgent ? agent("remove", { id }) : api("/api/connected", { do: "end", id })); onClose(); await look(); });
  const here = r.kind === "device" && r.it.here;
  const facts: [string, ReactNode][] = r.kind === "agent" ? [
    ["Status", status(r).says], ["ID", short(id)], ["App", program(r.it)], ["Connects with", r.it.site ? `A sign-in from ${r.it.site}` : "A key"],
    ["Last used", r.it.used ? `${ago(r.it.used)}${r.it.last ? `, ${r.it.last.tool}${r.it.last.ok ? "" : ", which failed"}` : ""}` : "Never"], ["Last contact", r.it.seen ? ago(r.it.seen) : "Never"],
    ["Use", `${calls(r.it.today)} today, ${r.it.month} in 30 days`], ...(r.it.did ? [["Last change", `${r.it.did.what}, ${ago(r.it.did.at)}`] as [string, ReactNode]] : []), ...(r.it.made ? [["Added", when(r.it.made)] as [string, ReactNode]] : []),
  ] : [
    ["Status", status(r).says], ["ID", short(id)], ["Browser", r.it.what], ["Last used", ago(r.it.seen)], ["Signed in", when(r.it.made)], ["Until", `${when(r.it.until)}, longer when used`],
    ...(r.it.ip ? [["Signed in from", r.it.ip] as [string, ReactNode]] : []), ["Notifications", r.it.told ? "On" : "Off"],
  ];
  return (
    <Sheet title={r.it.name} onClose={onClose}>
      <form className="c-rename" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        <Field label="Name">{(at) => <input id={at} required maxLength={40} value={name} onChange={(e) => setName(e.target.value)} />}</Field>
        {name.trim() !== r.it.name && <Button type="submit" busy={save.busy}>Save</Button>}
      </form>
      <ErrorNote>{save.error}</ErrorNote>
      <dl className="c-facts">{facts.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      {r.kind === "agent" && <><Check a={r.it} /><Allowed a={r.it} look={look} /></>}
      <ErrorNote>{end.error}</ErrorNote>
      {here ? <p className="soft">This is the one you are using. Sign out under Account.</p> : sure
        ? <div className="row"><Button kind="danger" busy={end.busy} onClick={() => void end.run()}>{isAgent ? "Remove it" : "Sign it out"}</Button><Button kind="quiet" onClick={() => setSure(false)}>Keep it</Button></div>
        : <div><Button icon={<Trash size={20} />} onClick={() => setSure(true)}>{isAgent ? "Remove" : "Sign out"}</Button></div>}
    </Sheet>
  );
}

function Allowed({ a, look }: { a: AgentRow; look: () => Promise<unknown> }) {
  const may = useMay();
  const change = useAction(async (what: string, on: boolean) => { await agent("allow", { id: a.id, what, on }); await look(); });
  if (!may("prints") && !may("credits") && !may("agents")) return null;
  return <div>
    <ErrorNote>{change.error}</ErrorNote>
    {may("prints") && <Switch label="Start prints without asking me" help="Prints also need Developer Mode on the printer and the switch on its page. Nobody may be watching when one starts." checked={a.prints} onChange={(on) => void change.run("prints", on)} />}
    {may("credits") && <Switch label="Spend Meshy credits without asking me" checked={a.credits} onChange={(on) => void change.run("credits", on)} />}
    {may("agents") && <Switch label="Prepare reports for me" help="It can write a problem report or an idea for you. It waits under Report a problem or idea, and only you can open it on GitHub." checked={a.reports} onChange={(on) => void change.run("reports", on)} />}
  </div>;
}

const ICON = { good: <CheckCircle size={20} weight="fill" aria-label="Good" />, bad: <WarningCircle size={20} weight="fill" aria-label="Problem" />, unsure: <Question size={20} aria-label="Not sure" /> };
/** The app can't call an agent, only wait to be called. So it checks everything on this side, then listens for the agent. The last line is about its last call, which a new one replaces. */
function Check({ a }: { a: AgentRow }) {
  const qc = useQueryClient();
  const [got, setGot] = useState<{ lines: CheckLine[]; used: number | null }>();
  const run = useAction(async () => { const { lines } = await call(z.object({ lines: z.array(CheckLine) }), "/api/connected", { do: "check", id: a.id }); setGot({ lines, used: a.used }); });
  const heard = !!got && !!a.used && a.used !== got.used, listen = !!got && !heard;
  useEffect(() => { if (!listen) return; const t = setInterval(() => void qc.invalidateQueries(connectedNow), 3000); return () => clearInterval(t); }, [listen, qc]);
  return (
    <div className="stack">
      <div><Button icon={<Pulse size={20} />} busy={run.busy} onClick={() => void run.run()}>{got ? "Check again" : "Check the connection"}</Button></div>
      <ErrorNote>{run.error}</ErrorNote>
      {got && <ul className="c-check" aria-live="polite">
        {(heard ? got.lines.slice(0, -1) : got.lines).map((l) => <li key={l.says} className={l.is}>{ICON[l.is]}<span>{l.says}</span></li>)}
        {heard ? <li className={a.last?.ok ? "good" : "unsure"}>{a.last?.ok ? ICON.good : ICON.unsure}<span>{a.last?.ok ? "It just called, and got its answer" : `It just called, but ${a.last?.tool ?? "that"} was refused or failed`}</span></li> : <li className="wait"><Pulse size={20} aria-hidden /><span>Now ask it: "Show my printers." This shows when it calls.</span></li>}
      </ul>}
    </div>
  );
}
