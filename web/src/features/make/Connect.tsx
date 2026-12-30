import { useState } from "react";
import { api } from "../../lib/api";
import { useAction, useApi } from "../../lib/hooks";
import { Button, ErrorNote, Field, Switch } from "../../ui";

const SERVICES = {
  claude: { name: "Claude", why: "Designs what you describe. Needs an Anthropic API key, billed to you by Anthropic." },
  meshy: { name: "Meshy", why: "Optional. Good for people, animals and other rounded shapes. It asks before it spends credits." },
} as const;
type Service = keyof typeof SERVICES;

interface Link { connected: boolean; needs: string }
export interface Status { claude: Link; meshy: Link; blender: Link }

/** `only` keeps the first visit to the one thing that is needed. */
export function Connect({ only, done }: { only?: Service; done?: () => void }) {
  const { data, reload } = useApi<Status>("/api/maker/status");
  const blender = useAction(async (on: boolean) => { await api("/api/maker/blender", { on }); reload(); });
  if (!data) return null;
  if (only) return <section className="card"><One s={only} on={data[only].connected} reload={done ?? reload} start /></section>;
  return (
    <section className="card">
      <h2>Design by chatting</h2>
      {(Object.keys(SERVICES) as Service[]).map((s) => <One key={s + data[s].connected} s={s} on={data[s].connected} reload={reload} />)}
      <Switch label="Blender" help={data.blender.connected ? "On" : `Optional. Needs ${data.blender.needs}.`} checked={data.blender.connected} onChange={(v) => void blender.run(v)} />
      <ErrorNote>{blender.error}</ErrorNote>
    </section>
  );
}

function One({ s, on, reload, start = false }: { s: Service; on: boolean; reload: () => void; start?: boolean }) {
  const [key, setKey] = useState("");
  const [edit, setEdit] = useState(start);
  const save = useAction(async () => { await api("/api/maker/keys", { service: s, key: key.trim() }); setKey(""); setEdit(false); reload(); });
  const remove = useAction(async () => { await api("/api/maker/keys", { service: s, key: "" }); reload(); });
  return (
    <div className="stack">
      <div className="switch"><span><b>{start ? `Connect ${SERVICES[s].name} to start` : SERVICES[s].name}</b><small>{on ? "Connected" : SERVICES[s].why}</small></span>{!edit && <Button onClick={() => setEdit(true)}>{on ? "Change" : "Connect"}</Button>}</div>
      {edit && <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        <Field label={`${SERVICES[s].name} API key`} help="Stored only on the computer that runs this app.">{(id, h) => <input id={id} aria-describedby={h} type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} required />}</Field>
        <ErrorNote>{save.error}</ErrorNote>
        <div className="row"><Button kind="main" type="submit" busy={save.busy}>Save</Button>{!start && <Button kind="quiet" onClick={() => setEdit(false)}>Not now</Button>}
          {on && <Button kind="danger" onClick={() => void remove.run()}>Disconnect</Button>}</div>
      </form>}
    </div>
  );
}
