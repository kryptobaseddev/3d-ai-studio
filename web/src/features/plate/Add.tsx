import { Cube, UploadSimple } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { jobs, Uploaded } from "../../lib/schemas";
import { ErrorNote, Sheet } from "../../ui";
import { FILES } from "../prints/upload";

/** Pick a model: a file, or something already in My prints. Gives back a source the engine knows. */
export function AddSheet({ onClose, add, busy, error }: { onClose: () => void; add: (source: string) => Promise<unknown>; busy: boolean; error: string | null }) {
  const { data } = useQuery(jobs), [find, setFind] = useState("");
  const up = useAction(async (f: File | undefined) => { if (f) await add(`file:${(await call(Uploaded, "/api/upload", f)).upload}`); });
  const hits = (data?.jobs ?? []).filter((j) => !j.hidden && j.name.toLowerCase().includes(find.toLowerCase())).slice(0, 30);
  return <Sheet title="Add a model" onClose={onClose}><div className="stack">
    <label className="btn main wide"><UploadSimple size={20} aria-hidden />{up.busy || busy ? "Adding it" : "Choose a file"}<input type="file" accept={FILES} disabled={up.busy || busy} onChange={(e) => void up.run(e.target.files?.[0])} /></label>
    <ErrorNote>{up.error ?? error}</ErrorNote>
    {(data?.jobs.length ?? 0) > 8 && <input type="search" aria-label="Search My prints" placeholder="Search My prints" value={find} onChange={(e) => setFind(e.target.value)} />}
    {hits.map((j) => <button key={j.job} type="button" className="found" disabled={busy || up.busy} onClick={() => void add(`print:${j.job}`)}>{j.files.preview ? <img src={`/files/${j.job}/preview.png?view=${j.made}`} alt="" width={52} height={44} loading="lazy" /> : <Cube size={28} aria-hidden />}<span><b>{j.name}</b><small>{j.size_mm.map((n) => Math.round(n)).join(" x ")} mm</small></span></button>)}
  </div></Sheet>;
}
