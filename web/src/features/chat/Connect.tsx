import { ArrowSquareOut, CheckCircle, CircleNotch, WarningCircle } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { z } from "zod";
import { api, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field, Switch } from "../../ui";

const SERVICES = {
  claude: { name: "Claude", why: "Designs what you ask for. Pay per use.", keys: "https://platform.claude.com/keys/api-keys" },
  meshy: { name: "Meshy", why: "Optional. People, animals and round shapes.", keys: "https://www.meshy.ai/developers/keys" },
} as const;
type Service = keyof typeof SERVICES;

const State = z.object({ connected: z.boolean(), needs: z.string().nullish() });
export const status = load("/api/maker/status", z.object({ claude: State, meshy: State, blender: State }));
const Tested = z.object({ ok: z.boolean(), text: z.string(), model: z.string().optional() });

/** Asks the service itself, for free. "Connected" is only ever said by this. */
function useTest(service: Service | "blender", on: boolean) {
  return useQuery({ queryKey: ["maker", "test", service], enabled: on, staleTime: 60_000, retry: false,
    queryFn: async () => Tested.parse(await api("/api/maker/test", { service })) });
}

/** Which Claude is answering, in the corner of a chat. */
export function Using() {
  const { data } = useTest("claude", true);
  return data?.model ? <small className="soft">{data.model}</small> : null;
}

function Health({ test }: { test: ReturnType<typeof useTest> }) {
  const { data, error, isFetching } = test;
  if (isFetching) return <small className="health" role="status"><CircleNotch className="spin" size={18} aria-hidden />Testing</small>;
  const ok = data?.ok;
  return <small className={`health ${ok ? "good" : "bad"}`} role="status">{ok ? <CheckCircle size={18} weight="fill" aria-hidden /> : <WarningCircle size={18} weight="fill" aria-hidden />}{data?.text ?? error?.message}</small>;
}

const Out = ({ href, children }: { href: string; children: ReactNode }) => <a className="btn quiet" href={href} target="_blank" rel="noreferrer"><ArrowSquareOut size={20} aria-hidden /><span>{children}</span></a>;

/** `only` keeps the first visit to the one thing that is needed. */
export function Connect({ only, done }: { only?: Service; done?: () => void }) {
  const { data, refetch } = useQuery(status);
  const reload = async () => { await refetch(); };
  if (!data) return null;
  if (only) return <One s={only} on={data[only].connected} reload={async () => { await reload(); done?.(); }} start />;
  return (
    <section className="card">
      <h2>Design help</h2>
      {(Object.keys(SERVICES) as Service[]).map((s) => <One key={s + data[s].connected} s={s} on={data[s].connected} reload={reload} />)}
      <Blender on={data.blender.connected} reload={reload} />
    </section>
  );
}

function Blender({ on, reload }: { on: boolean; reload: () => Promise<void> }) {
  const test = useTest("blender", on);
  const turn = useAction(async (v: boolean) => { await api("/api/maker/blender", { on: v }); await reload(); if (v) await test.refetch(); });
  return (
    <div className="stack">
      <Switch label="Blender" help={on ? <Health test={test} /> : "Optional. Lets Claude work in Blender on your computer."} checked={on} onChange={(v) => void turn.run(v)} />
      {on && test.data?.ok === false && <div className="row"><Button busy={test.isFetching} onClick={() => void test.refetch()}>Test again</Button><Out href="https://www.mcp-for-blender.com">Get the add-on</Out></div>}
      <ErrorNote>{turn.error}</ErrorNote>
    </div>
  );
}

/** One key, on its own. Setup and Settings show the same box. */
export function Service({ s }: { s: Service }) {
  const { data, refetch } = useQuery(status);
  return data ? <One key={s + data[s].connected} s={s} on={data[s].connected} reload={async () => { await refetch(); }} /> : null;
}

function One({ s, on, reload, start = false }: { s: Service; on: boolean; reload: () => Promise<void>; start?: boolean }) {
  const { name, why, keys } = SERVICES[s];
  const [key, setKey] = useState("");
  const [edit, setEdit] = useState(start);
  const test = useTest(s, on);
  const save = useAction(async () => { await api("/api/maker/keys", { service: s, key: key.trim() }); setKey(""); setEdit(false); if (on) void test.refetch(); await reload(); });
  const remove = useAction(async () => { await api("/api/maker/keys", { service: s, key: "" }); await reload(); });
  return (
    <div className="stack">
      <div className="switch"><span><b>{start ? `Connect ${name} once, then just ask` : name}</b>{on ? <Health test={test} /> : <small>{why}</small>}</span>
        {!edit && <span className="row">{on && <Button kind="quiet" disabled={test.isFetching} onClick={() => void test.refetch()}>Test</Button>}<Button onClick={() => setEdit(true)}>{on ? "Change" : "Connect"}</Button></span>}</div>
      {edit && <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        <Field label={`${name} API key`}>{(id, h) => <input id={id} aria-describedby={h} type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} required />}</Field>
        <ErrorNote>{save.error}</ErrorNote>
        <div className="row"><Button kind="main" type="submit" busy={save.busy}>Test and save</Button><Out href={keys}>{`Get a ${name} key`}</Out>{!start && <Button kind="quiet" onClick={() => setEdit(false)}>Not now</Button>}
          {on && <Button kind="danger" onClick={() => void remove.run()}>Disconnect</Button>}</div>
      </form>}
    </div>
  );
}
