import { ArrowCounterClockwise, CaretLeft, CheckCircle, CircleNotch, FloppyDisk } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { z } from "zod";
import { brand, call, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field, Sheet, Switch } from "../../ui";
import "./updates.css";

const Copy = z.object({ name: z.string(), at: z.number(), size: z.number(), kind: z.enum(["made", "update", "restore"]) });
type Copy = z.infer<typeof Copy>;
const State = z.object({
  copies: z.array(Copy).nullable(), last: z.number().nullable(), busy: z.boolean(), why: z.string().nullable(), on: z.boolean(), hour: z.number(), keep: z.number(),
  restored: z.object({ ok: z.boolean(), at: z.number(), of: z.number() }).nullable(), restoring: z.object({ state: z.string(), for: z.string().nullable() }).nullable(), stayed: z.string().nullable(),
});
type State = z.infer<typeof State>;
const backups = { ...load("/api/backups", State), staleTime: 60_000, retry: false,
  refetchInterval: (q: { state: { data?: State } }) => (q.state.data?.busy || q.state.data?.restoring ? 1500 : 10 * 60_000) };

const when = (at: number) => new Date(at * 1000).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
const size = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : b >= 1e6 ? `${Math.round(b / 1e6)} MB` : `${Math.ceil(b / 1e3)} KB`);
const hour = (h: number) => new Date(2000, 0, 1, h).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
const WHY = { made: "", update: "Before an update", restore: "Before a restore" };
const DAY = 86_400;

export function Backups() {
  const qc = useQueryClient();
  const { data, error } = useQuery(backups);
  const [open, setOpen] = useState(false);
  const say = async (path: string, body: Record<string, unknown> = {}) => { qc.setQueryData(backups.queryKey, await call(State, `/api/backups${path}`, body)); };
  const now = useAction(() => say("/now")), set = useAction((b: Record<string, unknown>) => say("", b)), cancel = useAction(() => say("/cancel"));

  // everything on this page is from before, perhaps also who is signed in
  const from = useRef<number>(null);
  if (data?.restoring) from.current ??= data.restored?.at ?? 0;
  const back = from.current !== null && !!data && !data.restoring && (data.restored?.at ?? 0) !== from.current;
  useEffect(() => { if (back) location.reload(); }, [back]);

  if (!data?.copies) return null;
  const { restoring, restored } = data;
  const lately = restored && Date.now() / 1000 - restored.at < DAY ? restored : null;
  return (
    <section className="card updates">
      <h2>Backups</h2>
      {restoring ? <>
        <p role="status"><CircleNotch className="spin" size={20} aria-hidden /><span>{restoring.state === "installing" || error ? `Restoring. ${brand.name} is back in a few minutes, and prints carry on.` : restoring.for ? `Waiting for ${restoring.for}` : "Almost ready"}</span></p>
        {restoring.state !== "installing" && !error && <div><Button kind="quiet" busy={cancel.busy} onClick={() => void cancel.run()}>Cancel</Button></div>}
      </> : <>
        {data.busy ? <p role="status"><CircleNotch className="spin" size={20} aria-hidden /><span>Making a backup</span></p>
          : <p>{data.last ? <><span className="health good"><CheckCircle size={18} weight="fill" aria-hidden />Last backup</span><span className="soft">{when(data.last)}</span></> : <span className="soft">None yet</span>}</p>}
        {lately?.ok && <p className="soft">Restored to {when(lately.of)}</p>}
        <ErrorNote>{data.stayed ?? data.why ?? (lately && !lately.ok ? "That backup didn't start, so your data is as it was before." : null) ?? now.error ?? set.error}</ErrorNote>
        <div className="row">
          <Button icon={<FloppyDisk size={20} />} busy={now.busy || data.busy} onClick={() => void now.run()}>Back up now</Button>
          {data.copies.length > 0 && <Button icon={<ArrowCounterClockwise size={20} />} disabled={data.busy} onClick={() => setOpen(true)}>Restore</Button>}
        </div>
        <Switch label="Every night" checked={data.on} onChange={(on) => void set.run({ on })} />
        {data.on && <div className="backup-when">
          <Field label="Time">{(id) => <select id={id} value={data.hour} onChange={(e) => void set.run({ hour: Number(e.target.value) })}>{Array.from({ length: 24 }, (_, h) => <option key={h} value={h}>{hour(h)}</option>)}</select>}</Field>
          <Field label="Keep">{(id) => <select id={id} value={data.keep} onChange={(e) => void set.run({ keep: Number(e.target.value) })}>{[3, 7, 14, 30].map((n) => <option key={n} value={n}>{n} backups</option>)}</select>}</Field>
        </div>}
      </>}
      {open && <Restore copies={data.copies} start={(c) => say("/restore", { name: c.name })} onClose={() => setOpen(false)} />}
    </section>
  );
}

function Restore({ copies, start, onClose }: { copies: Copy[]; start: (c: Copy) => Promise<void>; onClose: () => void }) {
  const [one, setOne] = useState<Copy>();
  const go = useAction(async (c: Copy) => { await start(c); onClose(); });
  return (
    <Sheet title={one ? `Restore ${when(one.at)}?` : "Restore a backup"} onClose={onClose}>
      {one ? <>
        <p>Everything made or changed since then goes away: prints, models, chats, spools, people and settings. What you have now is backed up first, so you can go back to it.</p>
        <ErrorNote>{go.error}</ErrorNote>
        <Button kind="danger" busy={go.busy} onClick={() => void go.run(one)}>Restore</Button>
        <Button kind="quiet" icon={<CaretLeft size={20} />} onClick={() => setOne(undefined)}>Choose another</Button>
      </> : <ul className="plain backup-list">{copies.map((c) => (
        <li key={c.name}><span><b>{when(c.at)}</b><small>{[WHY[c.kind], size(c.size)].filter(Boolean).join(", ")}</small></span>
          <Button onClick={() => setOne(c)} aria-label={`Restore ${when(c.at)}`}>Restore</Button></li>))}</ul>}
    </Sheet>
  );
}
