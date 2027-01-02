import { CheckCircle, Circle, Cube, MagnifyingGlass, Plus } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useState, type ReactNode } from "react";
import { z } from "zod";
import { call, load } from "../../lib/api";
import { plain } from "../../lib/checks";
import { useAction } from "../../lib/hooks";
import { jobs, Uploaded, type Job } from "../../lib/schemas";
import { ago } from "../../lib/text";
import { ModelInput } from "../../lib/upload";
import { Button, Empty, ErrorNote, Page, Skeleton } from "../../ui";
import { Kind, KIND } from "../../ui/Kind";
import { ApprovePrint } from "./Approve";
import { Tidy } from "./Tidy";
import { useUpload } from "./upload";
import "./prints.css";

const Design = z.object({ id: z.string(), ready: z.boolean(), issues: z.array(z.string()), made: z.number(), picture: z.boolean(), hidden: z.boolean(), removable: z.boolean() });
const designs = load("/api/designs", z.object({ designs: z.array(Design) }));

/** Search and filters live in the address, so Back returns to the same list. */
export const PrintsSearch = z.object({
  q: z.string().optional(), printer: z.string().optional(), material: z.string().optional(), show: z.enum(["ready", "designs", "hidden"]).optional(), sort: z.enum(["name", "quick"]).optional(), kind: z.enum(["fixed", "custom"]).optional(),
}).catch({});
type Search = z.infer<typeof PrintsSearch>;
type Row = { key: string; name: string; made: number; hidden: boolean; job?: Job; design?: z.infer<typeof Design> };

const minutes = (t?: string | null) => (t ? [...t.matchAll(/(\d+)\s*([dhm])/g)].reduce((n, [, v, u]) => n + Number(v) * { d: 1440, h: 60, m: 1 }[u as "d" | "h" | "m"], 0) : Infinity);
const designName = (id: string) => id.replace(/[-_]/g, " ");

export function Prints({ search }: { search: Search }) {
  const { data, error, isPending, refetch } = useQuery({ ...jobs, refetchInterval: 15_000 });
  const { data: made } = useQuery({ ...designs, refetchInterval: 15_000 });
  const navigate = useNavigate();
  const set = (s: Partial<Search>) => { setPicked(undefined); void navigate({ to: "/prints", search: Object.fromEntries(Object.entries({ ...search, ...s }).filter(([, v]) => v)), replace: true }); };
  const up = useUpload();
  const [picked, setPicked] = useState<Set<string>>();
  const use = useAction(async (id: string) => navigate({ to: "/print", search: { upload: (await call(Uploaded, "/api/designs/use", { id })).upload } }));

  const all: Row[] = [
    ...(data?.jobs ?? []).map((j) => ({ key: "j:" + j.job, name: j.name, made: j.made, hidden: j.hidden, job: j })),
    ...(made?.designs ?? []).map((d) => ({ key: "d:" + d.id, name: designName(d.id), made: d.made, hidden: d.hidden, design: d }))];
  const of = (k: "printer" | "material") => [...new Set((data?.jobs ?? []).map((j) => j[k]))].sort();
  const words = (search.q ?? "").toLowerCase().split(/\s+/).filter(Boolean);
  const rows = all.filter((r) => r.hidden === (search.show === "hidden")
    && (search.show !== "ready" || r.job?.slice.sliced) && (search.show !== "designs" || r.design)
    && (!search.printer || r.job?.printer === search.printer) && (!search.material || r.job?.material === search.material)
    && (!search.kind || (r.job && (search.kind === "custom") === !!r.job.adjustable))
    && words.every((w) => `${r.name} ${r.job?.note ?? ""} ${r.job?.material ?? ""} ${r.job?.printer ?? ""}`.toLowerCase().includes(w)))
    .sort((a, b) => (search.sort === "name" ? a.name.localeCompare(b.name) : search.sort === "quick" ? minutes(a.job?.slice.print_time) - minutes(b.job?.slice.print_time) || b.made - a.made : b.made - a.made));
  const narrowed = !!(search.q || search.printer || search.material || search.show || search.kind);
  const flip = (k: string) => setPicked((o) => { const n = new Set(o); if (!n.delete(k)) n.add(k); return n; });
  const pick = (label: string, k: "printer" | "material" | "show" | "sort" | "kind", any: string, options: [string, string][]) => (
    <select aria-label={label} value={search[k] ?? ""} onChange={(e) => set({ [k]: e.target.value || undefined })}><option value="">{any}</option>{options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}</select>);
  const chosen = rows.filter((r) => picked?.has(r.key));

  return (
    <Page title="My prints" action={<div className="row"><Button onClick={() => void navigate({ to: "/plate" })}>Plates</Button>{all.length > 0 && <Button aria-pressed={!!picked} disabled={!rows.length && !picked} onClick={() => setPicked(picked ? undefined : new Set())}>{picked ? "Done" : "Select"}</Button>}<label className="btn main"><Plus size={20} aria-hidden />{up.busy ? "Opening it" : "Open a file"}<ModelInput run={up.run} disabled={up.busy} /></label></div>}>
      <ErrorNote>{up.error ?? use.error ?? error?.message}</ErrorNote>{up.sheet}
      {data?.jobs.filter((j) => j.waiting).map((j) => <ApprovePrint key={j.waiting!.ticket} job={j} ask={j.waiting!} done={() => void refetch()} />)}
      {all.length > 0 && <div className="p-tools">
        <label className="p-search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search my prints" placeholder="Search" value={search.q ?? ""} onChange={(e) => set({ q: e.target.value })} /></label>
        <div className="p-filters">
          {pick("Show", "show", "All prints", [["ready", "Ready to print"], ["designs", "Made by agents"], ["hidden", "Hidden"]])}
          {pick("Kind", "kind", "Any kind", [["fixed", KIND.fixed], ["custom", KIND.adjustable]])}
          {of("printer").length > 1 && pick("Printer", "printer", "Any printer", of("printer").map((x) => [x, x]))}
          {of("material").length > 1 && pick("Filament", "material", "Any filament", of("material").map((x) => [x, x]))}
          {pick("Order", "sort", "Newest first", [["name", "By name"], ["quick", "Quickest first"]])}
        </div>
      </div>}
      {isPending ? <Skeleton rows={2} height={180} />
        : !rows.length ? (narrowed && all.length ? <Empty icon={<MagnifyingGlass />} title={search.show === "hidden" && !search.q ? "Nothing hidden" : "No prints match"} action={<Button onClick={() => void navigate({ to: "/prints", search: {}, replace: true })}>Show all</Button>} />
          : <Empty icon={<Cube />} title="Nothing here yet" action={<Link to="/find" className="btn">Find a model</Link>} />)
        : <div className="grid">{rows.map((r) => <Tile key={r.key} r={r} on={picked?.has(r.key)} flip={picked && (() => flip(r.key))} use={() => void use.run(r.design!.id)} busy={use.busy} />)}</div>}
      {picked && <div className="p-bar" role="group" aria-label="With the selected prints">
        <b>{chosen.length} selected</b>
        <Button kind="quiet" onClick={() => setPicked(new Set(chosen.length === rows.length ? [] : rows.map((r) => r.key)))}>{chosen.length === rows.length ? "Clear" : "Select all"}</Button>
        <Tidy keys={chosen.flatMap((r) => r.job?.job ?? [])} designs={chosen.flatMap((r) => r.design?.id ?? [])} hidden={search.show === "hidden"} done={() => setPicked(undefined)} />
      </div>}
    </Page>
  );
}

function Tile({ r, on, flip, use, busy }: { r: Row; on?: boolean; flip?: () => void; use: () => void; busy: boolean }) {
  const j = r.job, d = r.design;
  const src = j ? j.files.preview && `/files/${j.job}/preview.png?t=${j.made}` : d!.picture && `/api/designs/picture?id=${d!.id}&t=${d!.made}`;
  const inside: ReactNode = <>
    {src ? <img src={src} alt="" loading="lazy" /> : <div className="blank"><Cube size={32} /></div>}
    <b>{r.name}</b>
    <span>{j ? `${j.material}, ${j.printer}` : d!.ready ? "Made by an agent" : plain(d!.issues)[0] ?? "Check before printing"}</span>
    <span>{j ? j.slice.sliced ? j.slice.print_time ?? "Ready to print" : "Finish in Bambu Studio" : ago(r.made)}</span>
    {j && !j.ready_sliced && <Kind adjustable={j.adjustable} />}
  </>;
  if (flip) return <button type="button" className={on ? "tile picked" : "tile"} aria-pressed={!!on} onClick={flip}>{on ? <CheckCircle className="tick" size={28} weight="fill" aria-hidden /> : <Circle className="tick" size={28} aria-hidden />}{inside}</button>;
  return j ? <Link to="/prints/$job" params={{ job: j.job }} className="tile">{inside}</Link> : <button type="button" className="tile" disabled={busy} onClick={use}>{inside}</button>;
}
