import { Books, CheckCircle } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote } from "../../ui";
import { useFresh } from "./data";

/** Keep a model that is somewhere else in the app. `from` is print:JOB, design:NAME or file:UPLOAD. */
export function SaveToLibrary({ from }: { from: string }) {
  const [id, setId] = useState<string>();
  const fresh = useFresh();
  const save = useAction(async () => { const r = await call(z.object({ id: z.string() }), "/api/shelf/keep", { from }); await fresh(); setId(r.id); });
  if (id) return <Link className="btn" to="/library/$id" params={{ id }}><CheckCircle size={20} weight="fill" aria-hidden /><span role="status">In your Library</span></Link>;
  return <><Button icon={<Books size={20} aria-hidden />} busy={save.busy} onClick={() => void save.run()}>Save to Library</Button><ErrorNote>{save.error}</ErrorNote></>;
}
