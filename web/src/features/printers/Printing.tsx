import { Cube, Printer } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { jobs, now, type Glance } from "../../lib/schemas";
import { duration, nice } from "../../lib/text";
import { Empty, ErrorNote, Page, Skeleton } from "../../ui";
import { ApprovePrint } from "../prints/Approve";
import { TellMe } from "../settings/Notifications";
import { CutOff } from "./CutOff";
import { Running } from "./Running";
import "../home/home.css";

/** What a printer is doing, in a few words. */
export const doing = (p: Glance) => !p.online ? "Not connected right now" : p.problems ? "Needs a look"
  : p.busy ? `${p.state === "RUNNING" ? "Printing" : p.state_text}, ${p.progress_percent ?? 0}%${p.minutes_left ? `, ${duration(p.minutes_left)} left` : ""}`
  : p.state_text + (p.job && p.state !== "IDLE" ? `, ${nice(p.job)}` : "");

/** Every print going on now, the ones waiting for a yes, and what the other printers do. */
export function Printing() {
  const { data, error } = useQuery(now);
  const { data: work, refetch } = useQuery({ ...jobs, refetchInterval: 15_000 });
  const busy = data?.printers.filter((p) => p.busy) ?? [], rest = data?.printers.filter((p) => !p.busy) ?? [];
  const waiting = work?.jobs.filter((j) => j.waiting) ?? [];
  return (
    <Page title="Printing">
      <ErrorNote>{!data && error?.message}</ErrorNote>
      {!data && !error && <Skeleton rows={1} height={300} />}
      <CutOff />
      {waiting.map((j) => <ApprovePrint key={j.waiting!.ticket} job={j} ask={j.waiting!} done={() => void refetch()} />)}
      {busy.map((p) => <Running key={p.name} name={p.name} watch />)}
      {busy.length > 0 && <TellMe />}
      {data && !busy.length && !waiting.length && <Empty icon={<Cube />} title={data.printers.length ? "Nothing is printing" : "No printer connected"}
        action={data.printers.length ? <Link to="/prints" className="btn main">Choose a print</Link> : <Link to="/printers" className="btn main">Connect a printer</Link>} />}
      {rest.length > 0 && <div className="mine-list">{rest.map((p) => <PrinterRow key={p.name} p={p} />)}</div>}
    </Page>
  );
}

export function PrinterRow({ p }: { p: Glance }) {
  return <Link to="/printers" className="way slim"><Printer size={26} aria-hidden /><span><b>{p.name}</b><small>{doing(p)}</small></span></Link>;
}
