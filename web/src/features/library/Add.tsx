import { CheckCircle, CircleNotch, FolderOpen, HardDrives, UploadSimple, WarningCircle } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useRouteContext } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { z } from "zod";
import { call, load } from "../../lib/api";
import { listPeople, type Member } from "../../lib/auth";
import { useAction, useMay } from "../../lib/hooks";
import { Button, ErrorNote, Field, Sheet, Switch } from "../../ui";
import { fromDrop, fromInput, MOST, type Picked } from "./files";
import { Got, useFresh } from "./data";

/** One thing on its way in: a file of this device, or one in a folder of the NAS. */
interface Way { key: string; name: string; folder: string; size: number; send: (shared: boolean, stop: AbortSignal, to?: Member) => Promise<Got>; state: "waiting" | "busy" | "done" | "had" | "bad"; why?: string; on: boolean; nas?: boolean }

const Waiting = z.object({
  places: z.array(z.object({ id: z.string(), name: z.string().nullable() })), more: z.number(), whole: z.boolean(),
  files: z.array(z.object({ place: z.string(), path: z.string(), name: z.string(), folder: z.string(), size: z.number(), why: z.string().nullable() })),
});
const nas = load("/api/shelf/folder", Waiting);
const mb = (b: number) => (b < 1e6 ? `${Math.max(1, Math.round(b / 1e3))} KB` : `${(b / 1e6).toFixed(b < 1e7 ? 1 : 0)} MB`);

const mine = ({ file, folder }: Picked): Way => ({
  key: `${folder}/${file.name}`, name: file.name, folder, size: file.size, on: true, ...(file.size > MOST ? { state: "bad" as const, why: "It is over 200 MB." } : { state: "waiting" as const }),
  send: (shared, signal) => call(Got, `/api/shelf/add?folder=${encodeURIComponent(folder)}${shared ? "&shared=1" : ""}`, file, { signal }),
});

/** Files, a folder or a zip into the library, as many as someone likes. They go two at a time, and one that fails stops nothing. */
export function AddToLibrary({ first, admin, onClose }: { first?: Promise<Picked[]>; admin: boolean; onClose: () => void }) {
  const [ways, setWays] = useState<Way[]>([]);
  const [shared, setShared] = useState(false);
  const [going, setGoing] = useState(false);
  const [none, setNone] = useState(false);
  const stop = useRef<AbortController>(undefined);
  const fresh = useFresh();
  const { data: folder } = useQuery({ ...nas, enabled: admin, staleTime: 0 });
  const { me } = useRouteContext({ from: "/_app" }), may = useMay();
  const [to, setTo] = useState("");
  const { data: team } = useQuery({ queryKey: ["people"], queryFn: listPeople, enabled: admin && ways.some((w) => w.nas) });
  const put = (p: Picked[]) => { setNone(!p.length); setWays((w) => [...w, ...p.map(mine).filter((x) => !w.some((y) => y.key === x.key))]); };
  const drop = useAction(async (p: Promise<Picked[]>) => put(await p));
  const began = useRef(false);
  useEffect(() => { if (first && !began.current) { began.current = true; void drop.run(first); } }, []);
  useEffect(() => () => stop.current?.abort(), []);
  const set = (key: string, d: Partial<Way>) => setWays((w) => w.map((x) => (x.key === key ? { ...x, ...d } : x)));
  const todo = ways.filter((w) => w.on && w.state === "waiting");

  const go = useAction(async () => {
    const line = [...todo], c = (stop.current = new AbortController());
    setGoing(true);
    const hand = async () => {
      for (let w = line.shift(); w && !c.signal.aborted; w = line.shift()) {
        set(w.key, { state: "busy" });
        try {
          const r = await w.send(shared, c.signal, team?.people.find((p) => p.id === to));
          const why = [...r.failed.map((f) => (f.name === w!.name ? f.why : `${f.name}: ${f.why}`)), ...(r.added.some((a) => a.kept_private) ? ["Kept private, because its license doesn't allow sharing the file."] : [])].join(" ");
          set(w.key, { state: r.failed.length ? "bad" : r.added.every((a) => a.had) ? "had" : "done", why: why || undefined });
        } catch (e) {
          if (c.signal.aborted) return;
          set(w.key, { state: "bad", why: (e as Error).message });
        }
      }
    };
    try { await Promise.all([hand(), hand()]); } finally { setGoing(false); await fresh(); }
  });
  const fromNas = () => setWays((w) => [...w, ...folder!.files.map((f): Way => ({
    key: `${f.place}:${f.path}`, name: f.name, folder: f.folder, size: f.size, on: !f.why, state: "waiting", why: f.why ?? undefined,
    send: (all, signal, to) => call(Got, "/api/shelf/folder", { place: f.place, path: f.path, shared: all, ...(to && { to: { id: to.id, name: to.name } }) }, { signal }), nas: true,
  })).filter((x) => !w.some((y) => y.key === x.key))]);

  const n = (s: Way["state"]) => ways.filter((w) => w.state === s).length;
  const finished = ways.length > 0 && !going && !todo.length;
  const said = [n("done") && `${n("done")} added`, n("had") && `${n("had")} you already had`, n("bad") && `${n("bad")} didn't work`].filter(Boolean).join(", ");
  const canFolder = typeof document !== "undefined" && "webkitdirectory" in document.createElement("input") && !matchMedia("(pointer: coarse)").matches;
  const folders = [...new Set(ways.map((w) => w.folder))].sort();
  return (
    <Sheet wide title="Add to your library" onClose={onClose} foot={ways.length > 0 && <div className="row">
      {finished ? <><Button kind="main" onClick={onClose}>Done</Button><span role="status">{said}</span></>
        : <><Button kind="main" icon={<UploadSimple size={20} aria-hidden />} busy={going} disabled={!todo.length} onClick={() => void go.run()}>{going ? `${ways.filter((w) => w.on).length - n("waiting") - n("busy")} of ${ways.filter((w) => w.on).length}` : `Add ${todo.length}`}</Button>
          {going && <Button onClick={() => { stop.current?.abort(); setWays((w) => w.map((x) => (x.state === "busy" ? { ...x, state: "waiting" } : x))); }}>Stop</Button>}</>}
    </div>}>
      <div className={ways.length ? "lib-drop small" : "lib-drop"} onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); void drop.run(fromDrop(e.dataTransfer)); }}>
        <label className={ways.length ? "btn" : "btn main"}><UploadSimple size={20} aria-hidden />Choose files<input type="file" multiple disabled={going} onChange={(e) => { const input = e.currentTarget; void fromInput(input.files!).then((p) => { put(p); input.value = ""; }); }} /></label>
        {canFolder && <label className="btn"><FolderOpen size={20} aria-hidden />Choose a folder<input type="file" multiple disabled={going} ref={(el) => el?.setAttribute("webkitdirectory", "")} onChange={(e) => { const input = e.currentTarget; void fromInput(input.files!).then((p) => { put(p); input.value = ""; }); }} /></label>}
        {!!folder?.files.length && <Button icon={<HardDrives size={20} aria-hidden />} disabled={going} onClick={fromNas}>{folder.files.length + folder.more} in the connected folder</Button>}
      </div>
      <ErrorNote>{drop.error ?? go.error ?? (none ? "There is no model or template in that. Use STL, 3MF, OBJ, PLY, GLB, .template or a zip." : null)}</ErrorNote>
      {ways.length > 0 && <>
        {may("share") && <Switch label="Share with everyone here" checked={shared} onChange={setShared} />}
        {(team?.people.length ?? 0) > 1 && ways.some((w) => w.nas) && <Field label="Whose library?">{(id) => <select id={id} disabled={going} value={to} onChange={(e) => setTo(e.target.value)}><option value="">Mine</option>{team!.people.filter((p) => p.id !== me.id).map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</select>}</Field>}
        <div className="lib-ways">{folders.map((f) => { const here = ways.filter((w) => w.folder === f); return (
          <section key={f}>{(f || folders.length > 1) && <h3><label><input type="checkbox" disabled={going} checked={here.some((w) => w.on)} onChange={(e) => setWays((w) => w.map((x) => (x.folder === f ? { ...x, on: e.target.checked } : x)))} />{f || "No folder"}</label></h3>}
            <ul>{here.map((w) => (
              <li key={w.key} className={w.state}><label><input type="checkbox" disabled={going || w.state !== "waiting"} checked={w.on} onChange={(e) => set(w.key, { on: e.target.checked })} /><span>{w.name}{w.why && <small>{w.why}</small>}</span></label>
                <small>{w.state === "had" ? "Already there" : w.state === "waiting" ? mb(w.size) : null}</small>
                {w.state === "busy" ? <CircleNotch className="spin" size={20} aria-label="Adding" /> : w.state === "done" || w.state === "had" ? <CheckCircle size={20} weight="fill" aria-label="Added" /> : w.state === "bad" ? <WarningCircle size={20} weight="fill" aria-label="Didn't work" /> : null}
              </li>))}</ul></section>); })}</div>
      </>}
    </Sheet>
  );
}
