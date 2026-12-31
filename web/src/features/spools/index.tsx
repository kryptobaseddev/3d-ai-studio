import { Disc, Plus } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useState, type FormEvent } from "react";
import { api, call, load } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, Choices, Empty, ErrorNote, Page, Sheet, Skeleton } from "../../ui";
import { Address, Detail, qr } from "./Detail";
import { SpoolForm } from "./Form";
import { Left, Reel, SpoolRow } from "./parts";
import "./spools.css";
import { All, Places } from "./All";
import { ago, colorWords, grams, isIn, kindOf, nameOf, titleOf, Data, Spool, type PrinterView, type Question, type Slot } from "./types";

type Result = { id?: number; added?: number[]; warning?: string };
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
      {s ? <><span className={s.low ? "low" : "soft"}>{grams(s.left_g)} left</span><Left s={s} /></> : <span className="which">Choose spool</span>}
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

function Which({ p, x, d, act, onClose }: { p: PrinterView; x: Slot; d: Data; act: (a: string, b: Record<string, unknown>) => Promise<unknown>; onClose: () => void }) {
  const put = useAction((id: number) => act("place", { spool: id, printer: p.name, slot: x.slot }));
  const likely = x.maybe.flatMap((id) => d.spools.find((s) => s.id === id) ?? []);
  const rest = d.spools.filter((s) => !x.maybe.includes(s.id) && !s.bambu_tag && !isIn(s));
  const list = (l: Spool[]) => <div className="stack">{l.map((s) => <SpoolRow key={s.id} s={s} d={d} onClick={() => void put.run(s.id)} />)}</div>;
  return (
    <Sheet title={`Which spool is in ${x.label.toLowerCase()}?`} onClose={onClose}>
      <p className="soft">{p.name} says it holds {x.material ? `${colorWords(x).toLowerCase()} ${x.material}` : "a filament nobody has named"}.</p>
      <ErrorNote>{put.error}</ErrorNote>
      {likely.length > 0 && <><h3>Most likely</h3>{list(likely)}</>}
      {rest.length > 0 && <details><summary>Another spool on my list</summary>{list(rest)}</details>}
      <h3>It is not on my list yet</h3>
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

function Labels({ d, reload }: { d: Data; reload: () => Promise<unknown> }) {
  return (
    <Page title="Spool labels" action={d.address ? <Button kind="main" onClick={() => print()}>Print</Button> : undefined}>
      {d.address ? <div className="labels">{d.spools.map((s) => <div key={s.id}><img src={qr(`${d.address}/s/${s.key}`)} alt="" /><div><b>No. {s.id}</b><span>{titleOf(s)}</span></div><Reel of={s} size={22} /></div>)}</div> : <Address onSaved={reload} />}
    </Page>
  );
}

/** `add` is in the address, so the form is open again when a phone has closed the app in between. */
export function Spools({ spool: ref, add: adding = false }: { spool?: string; add?: boolean }) {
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

  const act = async (action: string, body: Record<string, unknown>) => {
    const r = await api<Result>(`/api/spools/${action}`, body);
    say(r.warning ? `Saved, but ${r.warning}` : "Saved.");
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

  const mine = may("prints");
  const at = d.printers.find((p) => p.name === shownPrinter)?.name ?? (shownPrinter === "*" ? "*" : d.printers[0]?.name);
  const see = (p: string) => { setPrinter(p); localStorage.setItem("spools-printer", p); };
  const open = known ?? (ref ? gone : null);
  const live = slot && d.printers.find((p) => p.name === slot.p);
  const close = () => { say(""); void navigate({ to: "/spools", replace: true }); };
  return (
    <Page title="Filament" action={mine && <span className="row"><Button onClick={() => void check.run()} busy={check.busy}>Refresh</Button><Button kind="main" icon={<Plus size={20} aria-hidden />} onClick={() => { say(""); setAdding(true); }}>Add spools</Button></span>}>
      <ErrorNote>{check.error}</ErrorNote>
      {said && !open && <p className="note" role="status">{said}</p>}
      {mine && d.questions.map((q) => <Ask key={q.print} q={q} d={d} act={act} />)}
      {d.printers.length > 1 && <Choices label="Printer" value={at ?? "*"} onChange={see} options={[...d.printers.map((p) => ({ value: p.name, label: p.name })), { value: "*", label: "All" }]} />}
      {d.printers.filter((p) => at === "*" || p.name === at).map((p) => <PrinterSlots key={p.name} p={p} d={d} pick={(x) => { if (!mine) return; say(""); setSlot({ p: p.name, x }); }} />)}
      {d.spools.length === 0
        ? <Empty icon={<Disc />} title="No spools yet" action={mine && <Button onClick={() => setAdding(true)}>Add spools</Button>} />
        : <All d={d} open={(s) => { say(""); void navigate({ to: "/spools/$ref", params: { ref: String(s.id) } }); }}
          action={<span className="row"><Button kind="quiet" onClick={() => void navigate({ to: "/guide" })}>Guide</Button>{mine && <Button kind="quiet" onClick={() => arrange(true)}>Storage places</Button>}<Button kind="quiet" onClick={() => void navigate({ to: "/spools/$ref", params: { ref: "labels" } })}>Print labels</Button></span>} />}
      {arranging && <Places d={d} act={act} onClose={() => { say(""); arrange(false); }} />}
      {open && <Detail key={open.id} s={open} d={d} act={act} reload={reload} onClose={close} note={said} />}
      {adding && mine && <SpoolForm sheet={{ title: "Add spools", onClose: () => setAdding(false) }} start={{}} mode="many" submit="Add" own={d.spools} places={d.places} onOwn={(id) => { void navigate({ to: "/spools/$ref", params: { ref: String(id) } }); }}
        onSubmit={async (b) => { const r = await act("add", b) as Result; const n = r.added ?? []; setAdding(false);
          say(n.length > 1 ? `Added spools no. ${n[0]} to ${n.at(-1)}. Write each number on its spool, or print labels.` : `Added spool no. ${n[0]}.`); }} />}
      {slot && live && <Which p={live} x={live.slots.find((x) => x.slot === slot.x.slot) ?? slot.x} d={d} onClose={() => setSlot(null)} act={async (a, b) => { await act(a, b); setSlot(null); }} />}
    </Page>
  );
}
