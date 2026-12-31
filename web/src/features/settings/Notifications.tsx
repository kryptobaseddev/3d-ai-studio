import { ArrowLeft, Bell, BellSlash, CheckCircle, SlidersHorizontal } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useRouteContext } from "@tanstack/react-router";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { z } from "zod";
import { api, brand, call, load } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { ALL, has, isLimit, KINDS, LIMITS, type Choices as Chosen, type Kind, type Limit } from "../../lib/kinds";
import { here, state, tryOut, turnOff, turnOn } from "../../lib/notify";
import { installed } from "../../lib/place";
import { queue } from "../../lib/queue";
import { useReach } from "../../lib/reach";
import { printers } from "../../lib/schemas";
import { Button, Choices, Empty, ErrorNote, Field, Page, Skeleton, Switch } from "../../ui";
import "./notifications.css";

const KEY = ["notify-here"];
function useNotify() {
  const { me } = useRouteContext({ from: "/_app" });
  const qc = useQueryClient(), look = () => Promise.all([qc.invalidateQueries({ queryKey: KEY }), qc.invalidateQueries({ queryKey: CHOICES })]);
  const { data } = useQuery({ queryKey: [...KEY, me.id], queryFn: () => state(me.id), networkMode: "always", staleTime: 0, enabled: typeof window !== "undefined" });
  const set = useAction(async (on: boolean, ends?: boolean) => { try { await (on ? turnOn(me.id) : turnOff()); if (on && ends) await api("/api/notify", { do: "kind", kind: "finished", on: true }); } finally { await look(); } });
  return { how: data, set };
}

const apple = () => /iPhone|iPad/.test(navigator.userAgent) || (/Mac/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);

/** On or off for this device, and a test. The card in Settings, with a way to the rest, and the top of the page itself. */
export function Notifications({ title = "Notifications", more = true }: { title?: string; more?: boolean }) {
  const { how, set } = useNotify();
  const test = useAction(tryOut);
  const [tried, setTried] = useState(false);
  useEffect(() => { if (how !== "on") setTried(false); }, [how]);
  if (!how) return null;
  const link = more && <Link to="/notifications" className="btn"><SlidersHorizontal size={20} aria-hidden /><span>Choose which</span></Link>;
  return (
    <section className="card">
      <h2>{title}</h2>
      {how === "unable" ? <p>{!isSecureContext ? "These need an https address." : apple() && !installed() ? `Add ${brand.name} to the Home Screen first, then open it from there.` : "This browser can't show them."}</p>
        : how === "blocked" ? <p>{apple() ? `Turned off on this device. Open its Settings, then Notifications, then ${brand.name}.` : "Blocked in this browser. Allow them for this address in its settings."}</p>
        : <>
          <Switch label={more ? "On this device" : "Notifications"} checked={how === "on"} onChange={(on) => void set.run(on)} />
          <ErrorNote>{set.error ?? test.error}</ErrorNote>
        </>}
      {(link || how === "on") && <div className="row">{link}
        {how === "on" && <Button busy={test.busy} onClick={() => { setTried(false); void test.run().then(() => setTried(true)); }}>Send a test</Button>}
        {how === "on" && tried && !test.busy && !test.error && <span className="health good" role="status"><CheckCircle size={18} weight="fill" aria-hidden />Sent</span>}</div>}
    </section>
  );
}

/** Beside a running print, until it is on. */
export function TellMe() {
  const { how, set } = useNotify();
  const may = useMay()("prints");
  const [was, setWas] = useState(false);
  if (!may || (how !== "off" && !was)) return null;
  return <>
    <ErrorNote>{set.error}</ErrorNote>
    <div>{how === "on" ? <span className="health good" role="status"><CheckCircle size={18} weight="fill" aria-hidden />You'll be notified</span>
      : how === "off" && <Button icon={<Bell size={20} />} busy={set.busy} onClick={() => { setWas(true); void set.run(true, true); }}>Notify me when it ends</Button>}</div>
  </>;
}

// ---- the page

const NOT_ALL = "Some printers don't report this. Then you hear nothing.";
const SAYS: Record<Kind, { label: string; help?: string; unit?: (n: number) => string }> = {
  finished: { label: "Finished" }, stopped: { label: "Stopped early" },
  paused: { label: "Paused by a problem", help: "After two minutes, since some problems clear up by themselves." },
  started: { label: "Started" }, layer: { label: "First layer done", help: `When the second layer begins. It doesn't check if the first one is good. ${NOT_ALL}` },
  percent: { label: "Part of the way", unit: (n) => `At ${n}%`, help: NOT_ALL }, minutes: { label: "Almost done", unit: (n) => `${n} minutes left`, help: `The printer's own estimate. ${NOT_ALL}` },
  lost: { label: "Can't be reached while printing", help: "After a few minutes. The app can't tell a printer that is switched off from a network that is down." },
  problem: { label: "Serious problem", help: "When it isn't printing. A problem that stops a print is told with the print." },
  low: { label: "Filament is low", help: "At 10% for Bambu spools the printer can measure, and under 150 g for spools you count here. Other spools are left out." },
  humidity: { label: "Filament is getting damp", unit: (n) => `Humidity ${n}% or more`, help: NOT_ALL }, dried: { label: "Drying has ended", help: `Also when someone stops it in its last minutes. ${NOT_ALL}` },
  ready: { label: "An answer or a print is ready", help: "Only when you don't have it on screen." }, yes: { label: "Something waits for your yes", help: "A print or a paid step. Only when you don't have it on screen." },
  signin: { label: "New sign-in to your account" }, backup: { label: "Backup failed" }, update: { label: "Update ready" },
};
const GROUPS = [["prints", "Prints"], ["printer", "Printer and filament"], ["own", "Your work"], ["app", "Account and app"]] as const;

const KindName = z.enum(ALL);
const Mine = z.object({
  choices: z.object({ on: z.array(KindName), percent: z.number(), minutes: z.number(), humidity: z.number(), quiet: z.object({ on: z.boolean(), from: z.string(), to: z.string(), urgent: z.boolean() }), zone: z.string(), without: z.array(z.string()) }),
  off: z.array(z.string()), kinds: z.array(KindName),
});
type Mine = z.infer<typeof Mine>;
const CHOICES = ["notify-choices"];

/** What they chose. A change shows at once and is saved in the order it was made (lib/queue.ts). */
function useChoices() {
  const { me } = useRouteContext({ from: "/_app" });
  const qc = useQueryClient(), key = useMemo(() => [...CHOICES, me.id], [me.id]);
  const q = useQuery({ queryKey: key, queryFn: async () => call(Mine, "/api/notify", { do: "read", endpoint: await here() }) });
  const [error, setError] = useState<string | null>(null);
  const add = useMemo(() => queue<Mine>(() => qc.getQueryData(key), (m) => void qc.setQueryData(key, m), () => void qc.invalidateQueries({ queryKey: key })), [qc, key]);
  const save = (next: (m: Mine) => Mine, body: Record<string, unknown>, one?: boolean) => {
    setError(null);
    void add(next, async () => {
      const endpoint = one ? await here() : undefined;
      if (one && !endpoint) throw new Error("This device no longer takes them. Turn them off and on again.");
      await api("/api/notify", { ...body, ...(one && { one, endpoint }) });
    }, (e) => setError(`Not saved. ${e.message}`));
  };
  return { mine: q.data, failed: q.error?.message, again: q.refetch, busy: q.isFetching, error,
    choose: (said: Partial<Omit<Chosen, "on">>) => save((m) => ({ ...m, choices: { ...m.choices, ...said } }), { do: "choose", said }),
    turn: (kind: Kind, on: boolean) => save((m) => ({ ...m, choices: { ...m.choices, on: on ? [...m.choices.on, kind] : m.choices.on.filter((k) => k !== kind) } }), { do: "kind", kind, on }),
    turnHere: (kind: Kind, on: boolean) => save((m) => ({ ...m, off: on ? m.off.filter((k) => k !== kind) : [...m.off, kind] }), { do: "kind", kind, on }, true) };
}
type Use = ReturnType<typeof useChoices>;

export function NotificationsPage() {
  const { how } = useNotify();
  const it = useChoices(), { mine } = it;
  return (
    <Page title="Notifications" action={<Link to="/settings" className="btn quiet"><ArrowLeft size={20} aria-hidden /><span>Settings</span></Link>}>
      <div className="split">
        <div className="stack notify">
          <Notifications title="This device" more={false} />
          <ErrorNote>{it.error ?? it.failed}</ErrorNote>
          {!mine ? it.failed ? <div><Button busy={it.busy} onClick={() => void it.again()}>Try again</Button></div> : <Skeleton /> : <>
            <Kinds it={it} mine={mine} here={how === "on"} />
            <Quiet it={it} c={mine.choices} />
            {mine.kinds.includes("finished") && <Which it={it} c={mine.choices} />}
          </>}
        </div>
        <Sent />
      </div>
    </Page>
  );
}

/** Each kind once for the person, and again for this device, which can only leave some out. */
function Kinds({ it, mine, here: on }: { it: Use; mine: Mine; here: boolean }) {
  const [at, setAt] = useState<"all" | "here">("all");
  const only = on && at === "here", c = mine.choices;
  return <>
    {on && <Choices label="Choose for" value={at} options={[{ value: "all", label: "All my devices" }, { value: "here", label: "This device" }]} onChange={setAt} />}
    {GROUPS.map(([group, name]) => {
      const kinds = mine.kinds.filter((k) => KINDS[k].group === group && (!only || has(c, k)));
      if (!kinds.length) return null;
      const count = kinds.filter((k) => has(c, k) && !(only && mine.off.includes(k))).length;
      return (
        <details key={group} className="card" open={group === "prints" || undefined}>
          <summary><h2>{name}</h2><small className="soft">{count ? `${count} on` : "Off"}</small></summary>
          <div className="stack">{kinds.map((k) => {
            const { label, help, unit } = SAYS[k];
            if (only) return <Switch key={k} label={unit ? `${label}, ${unit(c[k as Limit]).toLowerCase()}` : label} checked={!mine.off.includes(k)} onChange={(v) => it.turnHere(k, v)} />;
            if (!isLimit(k)) return <Switch key={k} label={label} help={help} checked={c.on.includes(k)} onChange={(v) => it.turn(k, v)} />;
            return <Field key={k} label={label} help={help}>{(id, h) => <select id={id} aria-describedby={h} value={c[k]} onChange={(e) => it.choose({ [k]: Number(e.target.value) })}>
              <option value={0}>Off</option>{LIMITS[k].map((n) => <option key={n} value={n}>{unit!(n)}</option>)}</select>}</Field>;
          })}</div>
        </details>);
    })}
  </>;
}

const zoneHere = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
const city = (z: string) => z.replaceAll("_", " ");
function Quiet({ it, c }: { it: Use; c: Chosen }) {
  const q = c.quiet, set = (n: Partial<Chosen["quiet"]>, zone = c.zone) => it.choose({ quiet: { ...q, ...n }, zone });
  const box = (k: "from" | "to", label: string) => <Field label={label}>{(id) => <input id={id} type="time" required value={q[k]} onChange={(e) => e.target.value && set({ [k]: e.target.value })} />}</Field>;
  return (
    <section className="card">
      <Switch label="Quiet hours" help="What happens then is not sent, also not later. You find it under Last 30 days." checked={q.on} onChange={(on) => set({ on }, on ? zoneHere() : c.zone)} />
      {q.on && <>
        <div className="pair">{box("from", "From")}{box("to", "To")}</div>
        {c.zone !== zoneHere() && <div className="stack"><p className="soft">These are times in {city(c.zone)}.</p><div><Button onClick={() => set({}, zoneHere())}>Use {city(zoneHere())}</Button></div></div>}
        <Switch label="Send urgent ones anyway" help="Paused by a problem, stopped early, and can't be reached while printing." checked={q.urgent} onChange={(urgent) => set({ urgent })} />
      </>}
    </section>
  );
}

function Which({ it, c }: { it: Use; c: Chosen }) {
  const { data } = useQuery(printers);
  if (!data || data.printers.length < 2) return null;
  return (
    <section className="card">
      <h2>Printers</h2>
      <div>{data.printers.map((p) => <Switch key={p.name} label={p.name} checked={!c.without.includes(p.name)} onChange={(on) => it.choose({ without: on ? c.without.filter((n) => n !== p.name) : [...c.without, p.name] })} />)}</div>
    </section>
  );
}

const Told = z.object({ id: z.string(), at: z.number(), kind: KindName, title: z.string(), body: z.string(), path: z.string(), how: z.enum(["sent", "quiet", "unsent"]) });
const sent = load("/api/notify?history", z.object({ sent: z.array(Told) }));
const HOW: Record<z.infer<typeof Told>["how"], ReactNode> = { sent: null, quiet: "Quiet hours", unsent: "Not delivered" };
const FIRST = 10;
/** The last 30 days, for this person only. */
function Sent() {
  const { away } = useReach();
  const { data, error } = useQuery({ ...sent, refetchInterval: 30_000 });
  const [all, setAll] = useState(false);
  const list = data?.sent ?? [];
  return (
    <section className="stack">
      <h2>Last 30 days</h2>
      {!away && <ErrorNote>{error?.message}</ErrorNote>}
      {!data ? !error && <Skeleton rows={2} /> : !list.length ? <Empty icon={<BellSlash aria-hidden />} title="Nothing yet" /> : <>
        <ul className="card sent">{(all ? list : list.slice(0, FIRST)).map((n) => (
          <li key={n.id}><Link to={n.path}>{n.title}</Link><p>{n.body}</p>
            <small className="soft"><time dateTime={new Date(n.at).toISOString()}>{new Date(n.at).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })}</time>{HOW[n.how] && <span>{HOW[n.how]}</span>}</small></li>))}</ul>
        {!all && list.length > FIRST && <div><Button onClick={() => setAll(true)}>Show older</Button></div>}
      </>}
    </section>
  );
}
