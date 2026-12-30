import { CheckCircle, WarningCircle } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import { load } from "../../lib/api";
import { ErrorNote } from "../../ui";

const Places = z.object({
  places: z.array(z.object({ id: z.enum(["data", "models", "templates"]), set: z.boolean(), name: z.string().nullable(), ready: z.boolean(), free: z.number().nullable() })),
  refused: z.array(z.object({ file: z.string(), why: z.string() })),
});
const WHAT = { data: "Prints and designs", models: "Models folder", templates: "Templates folder" };
const size = (b: number) => (b > 1e12 ? `${(b / 1e12).toFixed(1)} TB` : `${Math.round(b / 1e9)} GB`);

/** Which folders of the NAS or computer the app uses. They are chosen where the app is started, so this only shows them. */
export function Storage() {
  const { data } = useQuery(load("/api/storage", Places));
  if (!data) return null;
  return (
    <section className="card">
      <h2>Storage</h2>
      <ul className="plain">{data.places.map((p) => (
        <li key={p.id}><span><b>{WHAT[p.id]}</b><small>{p.set ? p.name : "Not set up"}</small></span>
          {p.set && <span className={`health ${p.ready ? "good" : "bad"}`}>{p.ready ? <CheckCircle size={18} weight="fill" aria-hidden /> : <WarningCircle size={18} weight="fill" aria-hidden />}{p.ready ? `${size(p.free ?? 0)} free` : "Can't be opened"}</span>}</li>))}
      </ul>
      {data.refused.map((r) => <ErrorNote key={r.file}>{r.file}: {r.why}</ErrorNote>)}
    </section>
  );
}
