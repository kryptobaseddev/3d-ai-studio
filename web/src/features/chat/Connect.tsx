import { ArrowSquareOut, CheckCircle, CircleNotch, WarningCircle } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { z } from "zod";
import { api, load } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { home, slicer } from "../../lib/schemas";
import { Button, ErrorNote, Field, Switch } from "../../ui";

const SERVICES = {
  claude: { name: "Claude", keys: "https://platform.claude.com/keys/api-keys" },
  meshy: { name: "Meshy", keys: "https://www.meshy.ai/developers/keys" },
} as const;
type Service = keyof typeof SERVICES;

const State = z.object({ connected: z.boolean(), needs: z.string().nullish() });
const Engine = z.object({ ready: z.boolean(), possible: z.boolean(), version: z.string().nullable(), state: z.string(), text: z.string() });
export const status = load("/api/maker/status", z.object({ claude: State, meshy: State, blender: State.extend({ engine: Engine, app: z.boolean() }) }));
const Tested = z.object({ ok: z.boolean(), text: z.string(), model: z.string().optional() });
const Said = z.object({ said: Tested.optional() });

/** Asks the service itself, for free. "Connected" is only ever said by this. */
function useTest(service: Service | "blender", on: boolean) {
  return useQuery({ queryKey: ["maker", "test", service], enabled: on, staleTime: 60_000, retry: false,
    queryFn: async () => Tested.parse(await api("/api/maker/test", { service })) });
}

/** Which Claude is answering, in the corner of a chat. */
export function Using() {
  const { data } = useTest("claude", useMay()("admin"));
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
      <Modeller engine={data.blender.engine} reload={reload} />
      {(data.blender.app || data.blender.connected) && <Blender on={data.blender.connected} reload={reload} />}
    </section>
  );
}

/** Blender without its window. The app fetches it and sets it up. */
function Modeller({ engine, reload }: { engine: z.infer<typeof Engine>; reload: () => Promise<void> }) {
  useQuery({ ...status, refetchInterval: 1500, enabled: engine.state === "working" });
  if (!engine.possible) return null;
  return <Fetched name="Blender" engine={engine} facts="Free, uses about 1 GB" turn={async (on) => { await api("/api/maker/engine", { on }); await reload(); }} />;
}

/** What makes the final print file. Bambu Studio comes with the app; OrcaSlicer is set up by a person's press. */
export function Slicers() {
  const qc = useQueryClient();
  const { data } = useQuery(slicer);
  const o = data?.orcaslicer;
  useQuery({ ...slicer, refetchInterval: 1500, enabled: o?.state === "working" });
  if (!data || !o || (!data.ready && !o.ready && !o.possible)) return null;
  return (
    <section className="card">
      <h2>Slicers</h2>
      {data.ready && <div className="switch"><span><b>Bambu Studio</b><Ready>{`Ready${data.version ? `, version ${data.version}` : ""}`}</Ready></span></div>}
      {(o.ready || o.possible) && <Fetched name="OrcaSlicer" engine={o} facts={`Free, uses about 650 MB, for the ${o.printers.join(" and ")}`} keep={o.ready && !o.ours}
        turn={async (on) => { await api("/api/slicer/orcaslicer", { on }); await Promise.all([slicer, home].map((q) => qc.invalidateQueries({ queryKey: q.queryKey }))); }} />}
    </section>
  );
}

const Ready = ({ children }: { children: ReactNode }) => <small className="health good" role="status"><CheckCircle size={18} weight="fill" aria-hidden />{children}</small>;

/** A program the app downloads and sets up by itself. `keep`: it was here already, so it isn't the app's to remove. */
function Fetched({ name, engine, facts, keep, turn }: { name: string; engine: { ready: boolean; version?: string | null; state: string; text: string }; facts: string; keep?: boolean; turn: (on: boolean) => Promise<void> }) {
  const going = engine.state === "working";
  const set = useAction(turn);
  return (
    <div className="stack">
      <div className="switch"><span><b>{name}</b>
        {going ? <small className="health" role="status"><CircleNotch className="spin" size={18} aria-hidden />{engine.text}</small>
          : engine.ready ? <Ready>{`Ready${engine.version ? `, version ${engine.version}` : ""}`}</Ready>
          : engine.state === "failed" ? <small className="health bad" role="status"><WarningCircle size={18} weight="fill" aria-hidden />{engine.text}</small>
          : <small className="soft">{facts}</small>}</span>
        {!going && !keep && (engine.ready ? <Button kind="quiet" busy={set.busy} onClick={() => void set.run(false)}>Remove</Button>
          : <Button busy={set.busy} onClick={() => void set.run(true)}>{engine.state === "failed" ? "Try again" : "Set up"}</Button>)}</div>
      <ErrorNote>{set.error}</ErrorNote>
    </div>
  );
}

/** The person's own Blender, with its window open. Switching this on puts the add-on in by itself. */
function Blender({ on, reload }: { on: boolean; reload: () => Promise<void> }) {
  const test = useTest("blender", on);
  const [said, setSaid] = useState<z.infer<typeof Tested>>();
  const turn = useAction(async (v: boolean) => { setSaid(undefined); setSaid(Said.parse(await api("/api/maker/blender", { on: v })).said); await reload(); if (v) await test.refetch(); });
  return (
    <div className="stack">
      <Switch label="Work in my open Blender" help="Claude can also change what is open in your own Blender. The app adds what Blender needs, and asks you before the first change." checked={on} onChange={(v) => void turn.run(v)} />
      {turn.busy ? <small className="health" role="status"><CircleNotch className="spin" size={18} aria-hidden />Setting up</small> : on ? <Health test={test} /> : said && !said.ok && <small className="health bad" role="status"><WarningCircle size={18} weight="fill" aria-hidden />{said.text}</small>}
      {on && test.data?.ok === false && <div className="row"><Button busy={test.isFetching} onClick={() => void test.refetch()}>Test again</Button></div>}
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
  const { name, keys } = SERVICES[s];
  const [key, setKey] = useState("");
  const [edit, setEdit] = useState(start);
  const test = useTest(s, on);
  const save = useAction(async () => { await api("/api/maker/keys", { service: s, key: key.trim() }); setKey(""); setEdit(false); if (on) void test.refetch(); await reload(); });
  const remove = useAction(async () => { await api("/api/maker/keys", { service: s, key: "" }); await reload(); });
  return (
    <div className="stack">
      <div className="switch"><span><b>{start ? `Connect ${name} once, then just ask` : name}</b>{on && <Health test={test} />}</span>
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
