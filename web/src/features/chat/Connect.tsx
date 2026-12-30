import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { z } from "zod";
import { api, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field, Switch } from "../../ui";

const SERVICES = {
  claude: { name: "Claude", why: "Designs what you describe. Uses your Anthropic API key. Anthropic bills you for what you use." },
  meshy: { name: "Meshy", why: "Good for people, animals and other rounded shapes. Uses your Meshy API key. The app asks before it spends credits." },
} as const;
type Service = keyof typeof SERVICES;

const State = z.object({ connected: z.boolean(), needs: z.string().nullish() });
export const status = load("/api/maker/status", z.object({ claude: State, meshy: State, blender: State }));

/** `only` keeps the first visit to the one thing that is needed. */
export function Connect({ only, done }: { only?: Service; done?: () => void }) {
  const { data, refetch } = useQuery(status);
  const reload = async () => { await refetch(); };
  const blender = useAction(async (on: boolean) => { await api("/api/maker/blender", { on }); await reload(); });
  if (!data) return null;
  if (only) return <One s={only} on={data[only].connected} reload={async () => { await reload(); done?.(); }} start />;
  return (
    <section className="card">
      <h2>Design help</h2>
      {(Object.keys(SERVICES) as Service[]).map((s) => <One key={s + data[s].connected} s={s} on={data[s].connected} reload={reload} />)}
      <Switch label="Blender" help={data.blender.connected ? "On" : `Optional. Needs ${data.blender.needs}.`} checked={data.blender.connected} onChange={(v) => void blender.run(v)} />
      <ErrorNote>{blender.error}</ErrorNote>
    </section>
  );
}

/** One key, on its own. Setup and Settings show the same box. */
export function Service({ s }: { s: Service }) {
  const { data, refetch } = useQuery(status);
  return data ? <One key={s + data[s].connected} s={s} on={data[s].connected} reload={async () => { await refetch(); }} /> : null;
}

function One({ s, on, reload, start = false }: { s: Service; on: boolean; reload: () => Promise<void>; start?: boolean }) {
  const [key, setKey] = useState("");
  const [edit, setEdit] = useState(start);
  const save = useAction(async () => { await api("/api/maker/keys", { service: s, key: key.trim() }); setKey(""); setEdit(false); await reload(); });
  const remove = useAction(async () => { await api("/api/maker/keys", { service: s, key: "" }); await reload(); });
  return (
    <div className="stack">
      <div className="switch"><span><b>{start ? `Connect ${SERVICES[s].name} once, then just ask` : SERVICES[s].name}</b><small>{on ? "Connected" : SERVICES[s].why}</small></span>{!edit && <Button onClick={() => setEdit(true)}>{on ? "Change" : "Connect"}</Button>}</div>
      {edit && <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        <Field label={`${SERVICES[s].name} API key`} help="Kept only on the machine that runs this app. It is never shown again.">{(id, h) => <input id={id} aria-describedby={h} type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} required />}</Field>
        <ErrorNote>{save.error}</ErrorNote>
        <div className="row"><Button kind="main" type="submit" busy={save.busy}>Save</Button>{!start && <Button kind="quiet" onClick={() => setEdit(false)}>Not now</Button>}
          {on && <Button kind="danger" onClick={() => void remove.run()}>Disconnect</Button>}</div>
      </form>}
    </div>
  );
}
