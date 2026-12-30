import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { z } from "zod";
import { call, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote } from "../../ui";

const Temp = z.object({ files: z.number(), bytes: z.number(), days: z.number() });
const temp = load("/api/find/temp", Temp);
const size = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : b >= 1e6 ? `${Math.round(b / 1e6)} MB` : `${Math.ceil(b / 1e3)} KB`);

/** Models and zips someone added that no print, plate or design uses. */
export function Temporary() {
  const { data } = useQuery(temp);
  const qc = useQueryClient();
  const [sure, setSure] = useState(false);
  const clear = useAction(async () => { qc.setQueryData(temp.queryKey, await call(Temp, "/api/find/temp/clear", {})); setSure(false); });
  if (!data) return null;
  return (
    <section className="card">
      <h2>Unused files</h2>
      <p className="soft">{data.files ? `${data.files} ${data.files === 1 ? "file" : "files"}, ${size(data.bytes)}. No print, plate or design uses them.` : "Nothing to clear."}</p>
      <ErrorNote>{clear.error}</ErrorNote>
      {data.files > 0 && <div className="row">{sure
        ? <><Button kind="danger" busy={clear.busy} onClick={() => void clear.run()}>Delete them for good</Button><Button onClick={() => setSure(false)}>Keep them</Button></>
        : <Button onClick={() => setSure(true)}>Clear</Button>}</div>}
    </section>
  );
}
