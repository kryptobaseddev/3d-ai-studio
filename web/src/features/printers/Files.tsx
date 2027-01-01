import { DownloadSimple, FolderOpen, Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { z } from "zod";
import { api, call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, Choices, ErrorNote, Sheet, Skeleton } from "../../ui";

const Found = z.object({ files: z.array(z.object({ path: z.string(), name: z.string(), kind: z.enum(["print", "timelapse", "recording"]), size: z.number(), time: z.string() })) });
type File = z.infer<typeof Found>["files"][number];
const KINDS = [["print", "Prints"], ["timelapse", "Timelapses"], ["recording", "Recordings"]] as const;
const size = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : b >= 1e6 ? `${Math.round(b / 1e6)} MB` : `${Math.ceil(b / 1e3)} KB`);

/** What is on the printer's own storage. */
export function Files({ name }: { name: string }) {
  const [open, setOpen] = useState(false);
  return <><Button icon={<FolderOpen size={20} />} onClick={() => setOpen(true)}>Files</Button>{open && <List name={name} onClose={() => setOpen(false)} />}</>;
}

function List({ name, onClose }: { name: string; onClose: () => void }) {
  const key = ["/api/printer/files", name], qc = useQueryClient(), at = encodeURIComponent(name);
  const { data, error } = useQuery({ queryKey: key, queryFn: () => call(Found, `/api/printer/files?name=${at}`), retry: false, staleTime: 30_000 });
  const [kind, setKind] = useState<File["kind"]>("print"), [gone, setGone] = useState<File>();
  const drop = useAction(async (f: File) => { await api("/api/printer/files/delete", { name, paths: [f.path] }); setGone(undefined); await qc.invalidateQueries({ queryKey: key }); });
  const shown = data?.files.filter((f) => f.kind === kind) ?? [];
  if (gone) return <Sheet title="Delete this file?" onClose={() => setGone(undefined)} foot={<Button kind="danger" busy={drop.busy} onClick={() => void drop.run(gone)}>Delete</Button>}>
    <p>{gone.name} goes from {name} for good.</p><ErrorNote>{drop.error}</ErrorNote></Sheet>;
  return <Sheet title={`Files on ${name}`} onClose={onClose}><div className="stack">
    <Choices label="Show" value={kind} onChange={setKind} options={KINDS.map(([value, label]) => ({ value, label }))} />
    <ErrorNote>{error?.message}</ErrorNote>{!data && !error && <Skeleton rows={4} height={56} />}
    {data && !shown.length && <p className="soft">{data.files.length ? "None here." : "Nothing here. Is a USB drive or memory card in the printer?"}</p>}
    <ul className="p-files">{shown.map((f) => <li key={f.path}><div><b>{f.name}</b><small>{size(f.size)}, {f.time}</small></div>
      <a className="btn quiet" aria-label={`Save ${f.name}`} title="Save" href={`/api/printer/file?name=${at}&path=${encodeURIComponent(f.path)}`} download><DownloadSimple size={20} aria-hidden /></a>
      <button type="button" className="btn quiet" aria-label={`Delete ${f.name}`} title="Delete" onClick={() => setGone(f)}><Trash size={20} aria-hidden /></button></li>)}</ul>
  </div></Sheet>;
}
