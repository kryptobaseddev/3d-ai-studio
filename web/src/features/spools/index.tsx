import { Disc, PencilSimple, Plus } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useState, type FormEvent } from "react";
import { api, call, load } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, Choices, Empty, ErrorNote, Field, Page, Sheet, Skeleton } from "../../ui";
import { Address, Detail, Homes, qr, StockSheet } from "./Detail";
import { SpoolForm } from "./Form";
import { Left, Reel, SpoolRow } from "./parts";
import "./spools.css";
import { All, Places } from "./All";
import { ago, colorWords, grams, isIn, kindOf, nameOf, titleOf, Data, Spool, type PrinterView, type Question, type Slot, type Unclaimed } from "./types";

type Result = { id?: number; added?: number[]; warning?: string; owed?: number };
type Synced = { refreshed: { which_spool_is_in: string[] }[]; problems: { printer: string; problem: string }[] };

function SlotCard({ p, x, d, pick }: { p: PrinterView; x: Slot; d: Data; pick: () => void }) {
  const navigate = useNavigate();
  const s = d.spools.find((o) => o.id === x.spool);
  if (!x.present) return <div className="slot none"><span>{x.label}</span><span className="soft">Empty</span></div>;
  return (
    <button type="button" className={s ? "slot" : "slot ask"} onClick={() => (s ? void navigate({ to: "/spools/$ref", params: { ref: String(s.id) } }) : pick())} aria-label={`${p.name}, ${x.label}: ${s ? `${titleOf(s)}, ${grams(s.left_g)} left` : `${colorWords(x)} ${x.material ?? ""}, which spool is this?`}`}>
      <span className="slot-head"><span>{x.label}</span><Reel of={s ?? x} size={44} /></span>
      <b>{s ? nameOf(s) : colorWords(x)}</b>
      <span className="soft">{s ? kindOf(s) : x.name ?? x.material ?? "Unknown material"}</span>
      {s ? <><span className={s.low ? "low" : "soft"}>{grams(s.left_g)} left</span><Left s={s} /></> : x.owed.length > 0 && <span className="soft">{grams(x.owed.reduce((n, o) => n + o.grams, 0))} not counted yet</span>}
      <span className="which">{s ? x.guess ? "Probably. Check" : <><PencilSimple size={16} aria-hidden />Edit</> : "Add details"}</span>
    </button>
  );
}

function PrinterSlots({ p, d, pick }: { p: PrinterView; d: Data; pick: (x: Slot) => void }) {
  const wet = [...new Set(p.slots.map((x) => x.humidity).filter((h) => h !== null))];
  return (
    <section className="stack"><h2>{p.name}</h2>
      <div className="slots">{p.slots.map((x) => <SlotCard key={x.slot} p={p} x={x} d={d} pick={() => pick(x)} />)}</div>
      {wet.length > 0 && <p className="soft">Humidity {wet.join("% and ")}%</p>}
    </section>
  );
}

/** Likely ones first, and just one of identical unopened ones. */
const apart = (list: Spool[], likely: number[]) => {
  const all = [...list].sort((a, b) => Number(likely.includes(b.id)) - Number(likely.includes(a.id)));
  return all.filter((s, i) => !s.sealed || all.findIndex((o) => o.sealed && o.stock === s.stock) === i);
};

function Which({ p, x, d, act, onClose }: { p: PrinterView; x: Slot; d: Data; act: (a: string, b: Record<string, unknown>) => Promise<unknown>; onClose: () => void }) {
  const put = useAction((id: number) => act("place", { spool: id, printer: p.name, slot: x.slot }));
  const likely = x.maybe.flatMap((id) => d.spools.find((s) => s.id === id) ?? []);
  const rest = apart(d.spools.filter((s) => !s.bambu_tag && !isIn(s)), x.maybe).filter((s) => !x.maybe.includes(s.id));
  const list = (l: Spool[]) => <div className="stack">{l.map((s) => <SpoolRow key={s.id} s={s} d={d} onClick={() => void put.run(s.id)} />)}</div>;
  return (
    <Sheet title={`Which spool is in ${x.label.toLowerCase()}?`} onClose={onClose}>
      <p className="soft">{p.name} says it holds {x.material ? `${colorWords(x).toLowerCase()} ${x.material}` : "a filament nobody has named"}.</p>
      {x.owed.length > 0 && <p className="soft">{x.owed.map((o) => `${grams(o.grams)}${o.title ? ` for "${o.title}"` : ""}`).join(" and ")} will come off.</p>}
      <ErrorNote>{put.error}</ErrorNote>
      {likely.length > 0 && <><h3>Most likely</h3>{list(likely)}</>}
      {rest.length > 0 && <details><summary>Another spool on my list</summary>{list(rest)}</details>}
      {(likely.length > 0 || rest.length > 0) && <h3>New on my list</h3>}
      <SpoolForm start={x} mode="one" submit="Add it" own={d.spools} places={d.places} onOwn={(id) => void put.run(id)} onSubmit={(b) => act("adopt", { ...b, printer: p.name, slot: x.slot })} />
    </Sheet>
  );
}

function Ask({ q, d, act }: { q: Question; d: Data; act: (a: string, b: Record<string, unknown>) => Promise<unknown> }) {
  const save = useAction((g?: Record<string, string>) => act("print-used", { print: q.print, ...(g && { grams: g }) }));
  const send = (e: FormEvent<HTMLFormElement>) => { e.preventDefault(); void save.run(Object.fromEntries(new FormData(e.currentTarget)) as Record<string, string>); };
  return (
    <form className="card" onSubmit={send}>
      <div><h3>How much filament did "{q.title}" use?</h3><p className="soft">It {q.done < 1 ? `stopped at ${Math.round(q.done * 100)}%` : "finished"} on {q.printer} {ago(q.at)}.</p></div>
      {q.spools.map((id) => { const s = d.spools.find((o) => o.id === id); return s && <label key={id} className="ask-row"><Reel of={s} size={32} /><span>{titleOf(s)}, no. {id}</span>
        <input name={String(id)} type="number" inputMode="decimal" min={0} max={20000} step="any" required placeholder="Grams" /></label>; })}
      <ErrorNote>{save.error}</ErrorNote>
      <div className="row"><Button type="submit" busy={save.busy}>Save</Button><Button kind="quiet" onClick={() => void save.run()}>Skip</Button></div>
    </form>
  );
}

/** It came out of a printer by itself, so far as we know. One tap says where it went. */
function CameOut({ s, d, act }: { s: Spool; d: Data; act: (a: string, b: Record<string, unknown>) => Promise<unknown> }) {
  const go = useAction((a: string, b: Record<string, unknown>) => act(a, { spool: s.id, ...b }));
  const empty = s.left_g < 30;
  return (
    <div className="card came-out"><div className="ask-row two"><Reel of={s} size={44} /><div><b>{titleOf(s)} came out</b><p className="soft">{`About ${grams(s.left_g)} left, ${ago(s.out_at!)}.`}{!empty && " Where is it now?"}</p></div></div>
      {empty ? <div className="row"><Button kind="main" busy={go.busy} onClick={() => void go.run("archive", {})}>It is finished</Button><Button busy={go.busy} onClick={() => void go.run("update", { location: s.location })}>Keep it</Button></div>
        : <Homes d={d} value={s.location} busy={go.busy} onPick={(location) => void go.run("update", { location })} />}
      <ErrorNote>{go.error}</ErrorNote></div>
  );
}

/** A print whose spool had left before anyone named it. */
function Whose({ o, d, act }: { o: Unclaimed; d: Data; act: (a: string, b: Record<string, unknown>) => Promise<unknown> }) {
  const [spool, pick] = useState(String(o.maybe[0] ?? ""));
  const save = useAction((b: Record<string, unknown>) => act("claim", { owed: o.id, ...b }));
  const all = apart(d.spools, o.maybe);
  return (
    <div className="card"><div><h3>Which spool printed {o.title ? `"${o.title}"` : "this"}?</h3><p className="soft">{grams(o.grams)}{o.material && ` of ${o.color ? `${colorWords({ color: o.color }).toLowerCase()} ` : ""}${o.material}`}, {o.printer} {o.label.toLowerCase()}, {ago(o.at)}.</p></div>
      <Field label="Spool">{(id) => <select id={id} value={spool} onChange={(e) => pick(e.target.value)}><option value="">Choose</option>{all.map((s) => <option key={s.id} value={s.id}>{`${titleOf(s)}, no. ${s.id}, ${grams(s.left_g)}`}</option>)}</select>}</Field>
      <ErrorNote>{save.error}</ErrorNote>
      <div className="row"><Button busy={save.busy} disabled={!spool} onClick={() => void save.run({ spool: Number(spool) })}>Save</Button><Button kind="quiet" onClick={() => void save.run({})}>Skip</Button></div></div>
  );
}

function Labels({ d, reload }: { d: Data; reload: () => Promise<unknown> }) {
  return (
    <Page title="Spool labels" action={d.address ? <Button kind="main" onClick={() => print()}>Print</Button> : undefined}>
      {d.address ? <div className="labels">{d.spools.map((s) => <div key={s.id}><img src={qr(`${d.address}/s/${s.key}`)} alt="" /><div><b>No. {s.id}</b><span>{titleOf(s)}</span></div><Reel of={s} size={22} /></div>)}</div> : <Address onSaved={reload} />}
    </Page>
  );
}

/** `add` is in the address, so the form is open again when a phone has closed the app in between. */
export function Spools({ spool: ref, add: adding = false, of }: { spool?: string; add?: boolean; /** Any spool of the filament whose stock is open. */ of?: number }) {
  const may = useMay();
  const navigate = useNavigate();
  const { data: d, error, refetch: reload } = useQuery({ ...load("/api/spools", Data), refetchInterval: 30_000 });
  const [shownPrinter, setPrinter] = useState(() => (typeof window === "undefined" ? "" : localStorage.getItem("spools-printer") ?? ""));
  const [arranging, arrange] = useState(false);
  const setAdding = (on: boolean) => void navigate({ to: "/spools", search: on ? { add: true } : {}, replace: true, resetScroll: false });
  const [slot, setSlot] = useState<{ p: string; x: Slot } | null>(null);
  const [said, say] = useState("");
  const [gone, setGone] = useState<Spool | null>(null);
  const known = d?.spools.find((s) => ref && (String(s.id) === ref || s.key === ref));

  // a label can outlive its spool on the list
  useEffect(() => {
    setGone(null);
    if (d && ref && ref !== "labels" && !known) call(Spool, "/api/spools/get", { spool: ref }).then(setGone, (e: Error) => { say(e.message); void navigate({ to: "/spools", replace: true }); });
  }, [d, ref, known, navigate]);

  const act = async (action: string, body: Record<string, unknown>, done = "Saved.") => {
    const r = await api<Result>(`/api/spools/${action}`, body);
    say(r.warning ? `Saved, but ${r.warning}` : r.owed ? `Saved. ${grams(r.owed)} from earlier prints came off.` : done);
    await reload();
    return r;
  };
  const check = useAction(async () => {
    const r = await api<Synced>("/api/spools/sync", {});
    await reload();
    const n = r.refreshed.flatMap((x) => x.which_spool_is_in).length;
    if (r.problems.length) throw new Error(r.problems.map((x) => `${x.printer}: ${x.problem}.`).join(" "));
    say(!r.refreshed.length ? "Add a printer first, on the Printers screen." : n ? `${n} ${n > 1 ? "slots need" : "slot needs"} you to say which spool is in.` : "Every slot is accounted for.");
  });
  if (!d) return <Page title="Filament">{error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />}</Page>;
  if (ref === "labels") return <Labels d={d} reload={reload} />;

  const mine = may("filament");
  const at = d.printers.find((p) => p.name === shownPrinter)?.name ?? (shownPrinter === "*" ? "*" : d.printers[0]?.name);
  const see = (p: string) => { setPrinter(p); localStorage.setItem("spools-printer", p); };
  const open = known ?? (ref ? gone : null);
  const live = slot && d.printers.find((p) => p.name === slot.p);
  const pile = d.stock.find((g) => of !== undefined && g.spools.includes(of));
  const toSpool = (s: Spool) => { say(""); void navigate({ to: "/spools/$ref", params: { ref: String(s.id) } }); };
  const close = () => { say(""); void navigate({ to: "/spools", replace: true }); };
  return (
    <Page title="Filament" action={mine && <span className="row"><Button onClick={() => void check.run()} busy={check.busy}>Refresh</Button><Button kind="main" icon={<Plus size={20} aria-hidden />} onClick={() => { say(""); setAdding(true); }}>Add spools</Button></span>}>
      <ErrorNote>{check.error}</ErrorNote>
      {said && !open && <p className="note" role="status">{said}</p>}
      {mine && d.spools.filter((s) => s.out_at && !isIn(s)).map((s) => <CameOut key={s.id} s={s} d={d} act={act} />)}
      {mine && d.unclaimed.map((o) => <Whose key={o.id} o={o} d={d} act={act} />)}
      {mine && d.questions.map((q) => <Ask key={q.print} q={q} d={d} act={act} />)}
      {d.printers.length > 1 && <Choices label="Printer" value={at ?? "*"} onChange={see} options={[...d.printers.map((p) => ({ value: p.name, label: p.name })), { value: "*", label: "All" }]} />}
      {d.printers.filter((p) => at === "*" || p.name === at).map((p) => <PrinterSlots key={p.name} p={p} d={d} pick={(x) => { if (!mine) return; say(""); setSlot({ p: p.name, x }); }} />)}
      {d.spools.length === 0
        ? <Empty icon={<Disc />} title="No spools yet" action={mine && <Button onClick={() => setAdding(true)}>Add spools</Button>} />
        : <All d={d} open={toSpool} openStock={(s) => { say(""); void navigate({ to: "/spools", search: { of: s.id }, resetScroll: false }); }}
          action={<span className="row"><Button kind="quiet" onClick={() => void navigate({ to: "/guide" })}>Guide</Button>{mine && <Button kind="quiet" onClick={() => arrange(true)}>Storage places</Button>}<Button kind="quiet" onClick={() => void navigate({ to: "/spools/$ref", params: { ref: "labels" } })}>Print labels</Button></span>} />}
      {arranging && <Places d={d} act={act} onClose={() => { say(""); arrange(false); }} />}
      {open && !slot && <Detail key={open.id} s={open} d={d} act={act} reload={reload} onClose={close} note={said} onOther={(p, x) => { const at = d.printers.find((o) => o.name === p)?.slots.find((o) => o.slot === x); say(""); if (at) setSlot({ p, x: at }); }} />}
      {pile && !open && !adding && <StockSheet key={pile.stock} g={pile} d={d} act={act} open={toSpool} onClose={close} />}
      {adding && mine && <SpoolForm sheet={{ title: "Add spools", onClose: () => setAdding(false) }} start={{}} mode="many" submit="Add" own={d.spools} places={d.places} onOwn={(id) => { void navigate({ to: "/spools/$ref", params: { ref: String(id) } }); }}
        onSubmit={async (b) => { const r = await act("add", b) as Result; const n = r.added ?? []; setAdding(false);
          say(n.length > 1 ? `Added spools no. ${n[0]} to ${n.at(-1)}. Write each number on its spool, or print labels.` : `Added spool no. ${n[0]}.`); }} />}
      {slot && live && <Which p={live} x={live.slots.find((x) => x.slot === slot.x.slot) ?? slot.x} d={d} onClose={() => setSlot(null)} act={async (a, b) => { await act(a, b); setSlot(null); if (ref) void navigate({ to: "/spools", replace: true }); }} />}
    </Page>
  );
}
