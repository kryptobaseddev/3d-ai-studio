import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouteContext } from "@tanstack/react-router";
import { useState } from "react";
import { useAction } from "../../lib/hooks";
import { kept } from "../../lib/kept";
import { Button, ErrorNote } from "../../ui";

const size = (b: number) => (b >= 1e6 ? `${Math.round(b / 1e6)} MB` : `${Math.ceil(b / 1e3)} KB`);
const space = { queryKey: ["on-this-device"], networkMode: "always" as const, queryFn: async () => ({ used: (await navigator.storage.estimate()).usage ?? 0, safe: await navigator.storage.persisted() }) };

/** What this browser or installed app keeps on the phone or computer itself. Prints and models are on the server. */
export function Kept() {
  const { me } = useRouteContext({ from: "/_app" });
  const qc = useQueryClient(), able = typeof navigator !== "undefined" && !!navigator.storage?.estimate;
  const { data } = useQuery({ ...space, enabled: able });
  const [sure, setSure] = useState(false);
  const clear = useAction(async () => { await kept.forget(); await kept.me(me); await qc.invalidateQueries({ queryKey: space.queryKey }); setSure(false); });
  if (!data) return null;
  return (
    <section className="card">
      <h2>On this device</h2>
      <p className="soft">{size(data.used)}: the app itself, the lists you saw last, and work you haven't finished.{data.safe ? "" : " The browser may clear it when space runs low."}</p>
      <ErrorNote>{clear.error}</ErrorNote>
      <div className="row">{sure
        ? <><Button kind="danger" busy={clear.busy} onClick={() => void clear.run()}>Clear unfinished work</Button><Button onClick={() => setSure(false)}>Keep it</Button></>
        : <Button onClick={() => setSure(true)}>Clear</Button>}</div>
    </section>
  );
}
