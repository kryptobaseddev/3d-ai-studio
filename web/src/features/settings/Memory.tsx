import { Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { z } from "zod";
import { api, brand, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote } from "../../ui";

const memory = load("/api/memory", z.object({ memories: z.array(z.object({ id: z.number(), text: z.string(), at: z.number() })) }));

/** What the agent carries from one chat to the next. */
export function Memory() {
  const { data, error } = useQuery(memory);
  const qc = useQueryClient();
  const [sure, setSure] = useState(false);
  const drop = useAction(async (what: number | "all") => { qc.setQueryData(memory.queryKey, await api("/api/memory", { forget: what })); setSure(false); });
  return (
    <section className="card" id="memory">
      <h2>What {brand.name} remembers</h2>
      <ErrorNote>{drop.error ?? error?.message}</ErrorNote>
      {data && !data.memories.length && <p className="soft">Nothing yet.</p>}
      <ul className="plain">{data?.memories.map((m) => (
        <li key={m.id}><span>{m.text}</span><Button kind="quiet" icon={<Trash size={20} aria-label={`Forget: ${m.text}`} />} disabled={drop.busy} onClick={() => void drop.run(m.id)} /></li>))}
      </ul>
      {(data?.memories.length ?? 0) > 1 && <div className="row">{sure
        ? <><Button kind="danger" busy={drop.busy} onClick={() => void drop.run("all")}>Forget everything</Button><Button onClick={() => setSure(false)}>Keep it</Button></>
        : <Button onClick={() => setSure(true)}>Forget everything</Button>}</div>}
    </section>
  );
}
