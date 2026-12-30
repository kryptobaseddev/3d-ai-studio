import { Cube, MagnifyingGlass } from "@phosphor-icons/react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useDeferredValue, useState } from "react";
import { z } from "zod";
import { call, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Uploaded } from "../../lib/schemas";
import { nice } from "../../lib/text";
import { ErrorNote } from "../../ui";

const Model = z.object({ path: z.string(), name: z.string(), folder: z.string(), size: z.number(), modified: z.number() });
const Folder = z.object({ connected: z.boolean(), files: z.array(Model), more: z.number() });

/** The models folder on the NAS or computer that runs the app. Nothing shows when none is connected. */
export function Library() {
  const [q, setQ] = useState("");
  const words = useDeferredValue(q.trim());
  const { data } = useQuery({ ...load(`/api/library?q=${encodeURIComponent(words)}`, Folder), placeholderData: keepPreviousData });
  const navigate = useNavigate();
  const use = useAction(async (path: string) => navigate({ to: "/print", search: { upload: (await call(Uploaded, "/api/library/use", { path })).upload } }));
  if (!data?.connected) return null;
  return (
    <section className="card">
      <h2>Your models folder</h2>
      <label className="p-search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search the models folder" placeholder="Search" value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <ErrorNote>{use.error}</ErrorNote>
      {data.files.length === 0 && <p className="soft">{words ? "No model matches." : "The folder is empty."}</p>}
      <div className="stack">{data.files.map((f) => (
        <button key={f.path} type="button" className="found" disabled={use.busy} onClick={() => void use.run(f.path)}><Cube size={24} aria-hidden /><span><b>{nice(f.name)}</b>{f.folder && <small>{f.folder}</small>}</span><small className="kind">{f.name.split(".").pop()!.toUpperCase()}</small></button>))}</div>
      {data.more > 0 && <p className="soft">{data.more} more. Search to find them.</p>}
    </section>
  );
}
