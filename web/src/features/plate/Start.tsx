import { GridNine, Plus, Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { z } from "zod";
import { api, call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { home } from "../../lib/schemas";
import { Button, Empty, ErrorNote, Page, Sheet, Skeleton } from "../../ui";
import { AddSheet } from "./Add";
import { Listed, plates } from "./types";
import "./plate.css";

export const PlateSearch = z.object({ from: z.string().optional(), printer: z.string().optional(), at: z.string().optional(), upload: z.string().optional(), made: z.string().optional() });
type Row = z.infer<typeof Listed>;
const about = (all: Row[]) => { const n = all.reduce((n, p) => n + p.objects, 0); return `${n} ${n === 1 ? "model" : "models"} on ${all.length > 1 ? `${all.length} plates` : "the"}${all.length > 1 ? " of the" : ""} ${all[0].printer}`; };
const Made = z.object({ id: z.string() });

/** All plates. With `from` it opens that model on a plate; with `at` a model comes back from another screen. */
export function PlateStart({ search }: { search: z.infer<typeof PlateSearch> }) {
  const { data, error } = useQuery(plates), { data: h } = useQuery(home), navigate = useNavigate(), [adding, setAdding] = useState(false), once = useRef(false), qc = useQueryClient(), [gone, setGone] = useState<Row>();
  const remove = useAction(async () => { for (const p of data!.plates.filter((p) => p.id === gone!.id || (p.project && p.project === gone!.project))) await api("/api/plates/delete", { id: p.id }); await qc.invalidateQueries({ queryKey: plates.queryKey }); setGone(undefined); });
  const go = async (id: string, replace = true) => navigate({ to: "/plate/$id", params: { id }, replace });
  const start = useAction(async (source: string, replace: boolean) => go((await call(Made, "/api/plates/start", { source, printer: search.printer ?? h?.printers[0]?.name ?? "h3c" })).id, replace));
  const back = useAction(async () => {
    const [id, object] = search.at!.split(":");
    if (search.upload) await call(Made, "/api/plates/change", { id, ops: [{ do: "swap", object, upload: search.upload, made: search.made ?? null }] });
    await go(id);
  });
  useEffect(() => {
    // back from adding text without saving it: return to that plate
    const away = sessionStorage.getItem("plate-away");
    if (away && !once.current) { sessionStorage.removeItem("plate-away"); if (!search.at && !search.from) { once.current = true; void go(away); return; } }
    if (once.current || (search.from && !h)) return;
    if (search.at) { once.current = true; void back.run(); } else if (search.from) { once.current = true; void start.run(search.from, true); }
  });
  // plates that belong together are one line, opened at the first
  const rows = data?.plates.filter((p) => !p.project || !data.plates.some((o) => o.project === p.project && (o.number ?? 1) < (p.number ?? 1))) ?? [];
  const many = (p: Row) => (p.project ? data!.plates.filter((o) => o.project === p.project) : [p]);
  const wrong = start.error ?? back.error;
  if ((search.from || search.at) && !wrong) return <Page title="Plate"><Skeleton rows={1} height={420} /></Page>;
  return <Page title="Plates" action={<Button kind="main" icon={<Plus size={20} aria-hidden />} onClick={() => setAdding(true)}>New plate</Button>}>
    <ErrorNote>{wrong ?? error?.message}</ErrorNote>
    {!data ? <Skeleton /> : data.plates.length === 0 ? <Empty icon={<GridNine aria-hidden />} title="Nothing on a plate yet" />
      : <div className="stack">{rows.map((p) => <div key={p.id} className="plate-row"><Link className="found" style={{ color: "inherit", textDecoration: "none" }} to="/plate/$id" params={{ id: p.id }}><GridNine size={28} aria-hidden /><span><b>{p.name}</b><small>{about(many(p))}</small></span></Link><button type="button" className="btn quiet" aria-label={`Delete ${p.name}`} title="Delete" onClick={() => setGone(p)}><Trash size={20} aria-hidden /></button></div>)}</div>}
    {gone && <Sheet title={`Delete ${gone.name}?`} onClose={() => setGone(undefined)} foot={<Button kind="main" busy={remove.busy} onClick={() => void remove.run()}>Delete</Button>}><p>{many(gone).length > 1 && `All ${many(gone).length} plates go. `}Prints made from it stay in My prints.</p><ErrorNote>{remove.error}</ErrorNote></Sheet>}
    {adding && <AddSheet onClose={() => setAdding(false)} add={(s: string) => start.run(s, false)} busy={start.busy} error={start.error} />}
  </Page>;
}
