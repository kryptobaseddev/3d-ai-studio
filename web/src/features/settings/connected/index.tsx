import { CaretRight, DeviceMobile, Desktop, MagnifyingGlass, Plus, Robot } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { load } from "../../../lib/api";
import { Connected } from "../../../lib/connected";
import { useMay } from "../../../lib/hooks";
import { useReach } from "../../../lib/reach";
import { Button, Empty, ErrorNote, Skeleton } from "../../../ui";
import { Pane } from "../Frame";
import { Add } from "./Add";
import { Details } from "./Details";
import { lastUse, program, short, status, type Row, type State } from "./status";
import "../../prints/prints.css";
import "./connected.css";

export const connectedNow = load("/api/connected", Connected);

/** Search and filters live in the address, so Back returns to the same list. */
export const ConnectedSearch = z.object({
  q: z.string().optional(), show: z.enum(["agents", "devices"]).optional(), state: z.enum(["active", "quiet", "never", "trouble"]).optional(), sort: z.enum(["name", "new"]).optional(),
}).catch({});
type Search = z.infer<typeof ConnectedSearch>;
const STATES: [State, string][] = [["active", "Used this week"], ["quiet", "Not used this week"], ["never", "Never used"], ["trouble", "Needs you"]];

const said = (r: Row) => (r.kind === "agent" ? program(r.it) : r.it.what);
const isPhone = (what: string) => /iPhone|iPad|Android/.test(what);
export const Picture = ({ r }: { r: Row }) => (r.kind === "agent" ? <Robot size={24} aria-hidden /> : isPhone(r.it.what) ? <DeviceMobile size={24} aria-hidden /> : <Desktop size={24} aria-hidden />);

/** Everything that can use the app as this person: agents, and the browsers and phones they are signed in on. */
export function ConnectedPage({ search }: { search: Search }) {
  const { away } = useReach(), may = useMay();
  const { data, error } = useQuery({ ...connectedNow, refetchInterval: 15_000 });
  const navigate = useNavigate();
  const set = (s: Search) => void navigate({ to: "/settings/connections", search: Object.fromEntries(Object.entries({ ...search, ...s }).filter(([, v]) => v)), replace: true, resetScroll: false });
  const [open, setOpen] = useState<string>();
  const [adding, setAdding] = useState(false);

  const all: Row[] = [...(data?.agents ?? []).map((it) => ({ kind: "agent" as const, it })), ...(data?.devices ?? []).map((it) => ({ kind: "device" as const, it }))];
  const words = (search.q ?? "").toLowerCase().split(/\s+/).filter(Boolean);
  const rows = all.filter((r) => (!search.show || search.show === `${r.kind}s`) && (!search.state || status(r).is === search.state)
    && words.every((w) => `${r.it.name} ${said(r)} ${short(r.it.id)} ${r.kind === "agent" ? r.it.site ?? "" : r.it.ip ?? ""}`.toLowerCase().includes(w)))
    .sort((a, b) => (search.sort === "name" ? a.it.name.localeCompare(b.it.name) : search.sort === "new" ? (b.it.made ?? 0) - (a.it.made ?? 0) : lastUse(b) - lastUse(a) || (b.it.made ?? 0) - (a.it.made ?? 0)));
  const groups = ([["agent", "Agents"], ["device", "Browsers and phones"]] as const).map(([k, name]) => ({ k, name, rows: rows.filter((r) => r.kind === k) })).filter((g) => g.rows.length);
  const pick = (label: string, k: "show" | "state" | "sort", any: string, options: (readonly [string, string])[]) => (
    <select aria-label={label} value={search[k] ?? ""} onChange={(e) => set({ [k]: e.target.value || undefined })}><option value="">{any}</option>{options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>);
  const it = all.find((r) => r.it.id === open);

  return (
    <Pane title="Connections">
      <div className="p-tools">
        <label className="p-search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search connections" placeholder="Name, app or ID" value={search.q ?? ""} onChange={(e) => set({ q: e.target.value })} /></label>
        {may("agents") && <Button kind="main" icon={<Plus size={20} />} onClick={() => setAdding(true)}>Connect an agent</Button>}
        <div className="p-filters c-filters">
          {pick("Show", "show", "Everything", [["agents", "Agents"], ["devices", "Browsers and phones"]])}
          {pick("Use", "state", "Any use", STATES)}
          {pick("Order", "sort", "Last used first", [["name", "By name"], ["new", "Newest first"]])}
        </div>
      </div>
      {!away && <ErrorNote>{error?.message}</ErrorNote>}
      {!data ? !error && <Skeleton /> : <>
        {!data.agents.length && !Object.keys(search).length && <section className="card"><h2>Agents</h2><p>No agent is connected yet.</p></section>}
        {!rows.length && <Empty icon={<MagnifyingGlass aria-hidden />} title="Nothing matches" action={<Button onClick={() => void navigate({ to: "/settings/connections", search: {}, replace: true })}>Show all</Button>} />}
        {groups.map((g) => (
          <section key={g.k} className="card c-list"><h2>{g.name}</h2>
            <ul>{g.rows.map((r) => { const s = status(r); return (
              <li key={r.it.id}><button type="button" onClick={() => setOpen(r.it.id)}>
                <Picture r={r} /><span className="c-name"><b>{r.it.name}</b><small>{said(r) === r.it.name ? "" : `${said(r)}, `}ID {short(r.it.id)}</small></span>
                <span className={`c-state ${s.is === "trouble" ? "bad" : s.now ? "now" : ""}`}>{s.says}</span><CaretRight size={18} aria-hidden /></button></li>); })}</ul>
          </section>))}
      </>}
      {it && <Details key={it.it.id} r={it} onClose={() => setOpen(undefined)} />}
      {adding && <Add agents={data?.agents ?? []} onClose={() => setAdding(false)} onOpen={(id) => { setAdding(false); setOpen(id); }} />}
    </Pane>
  );
}
