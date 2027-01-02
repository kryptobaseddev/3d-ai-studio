import { Minus, PencilSimple, Plus, Sliders } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState, type FormEvent } from "react";
import { renderSVG } from "uqr";
import { api, call } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, ErrorNote, Field, Sheet } from "../../ui";
import { SpoolForm } from "./Form";
import { Left, Reel, SpoolRow } from "./parts";
import { ago, grams, History, isIn, many, others, placeOf, printText, states, titleOf, type Data, type Spool, type Stock } from "./types";

type Act = (action: string, body: Record<string, unknown>, said?: string) => Promise<unknown>;
type Tag = { url: string; json: object };
declare global { interface Window { NDEFReader?: new () => { write(m: object): Promise<void> } } }

export const qr = (url: string) => `data:image/svg+xml,${encodeURIComponent(renderSVG(url, { ecc: "M", border: 3 }))}`;

/** "32:4" here is "32-4" in an address, and the holder outside is "ext:254". */
const slotOf = (s: string) => (s.startsWith("ext:") ? `${s.slice(4)}-0` : s.replace(":", "-"));

function Amount({ title, label, help, onSave }: { title: string; label: string; help?: string; onSave: (g: number) => Promise<unknown> }) {
  const save = useAction(onSave);
  const send = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    void save.run(Number(new FormData(e.currentTarget).get("g")));
  };
  return (
    <details><summary>{title}</summary>
      <form className="stack" onSubmit={send}>
        <Field label={label} help={help}>{(id, h) => <input id={id} aria-describedby={h} name="g" type="number" inputMode="decimal" min={0} max={20000} step="any" required />}</Field>
        <ErrorNote>{save.error}</ErrorNote>
        <div><Button type="submit" busy={save.busy}>Save</Button></div>
      </form>
    </details>
  );
}

export function Address({ onSaved }: { onSaved: () => Promise<unknown> }) {
  const here = /^(localhost|127\.)/.test(location.hostname) ? "" : location.origin;
  const save = useAction(async (address: string) => { await api("/api/spools/address", { address }); await onSaved(); });
  return (
    <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(String(new FormData(e.currentTarget).get("a"))); }}>
      <Field label="Address a phone should open" help="This computer's name or address on your network. It is printed on every label, so pick one that will not change.">
        {(id, h) => <input id={id} aria-describedby={h} name="a" type="url" defaultValue={here} placeholder="http://my-mac.local:8765" required />}</Field>
      <ErrorNote>{save.error}</ErrorNote>
      <div><Button type="submit" busy={save.busy}>Save address</Button></div>
    </form>
  );
}

function Label({ s, address, reload }: { s: Spool; address: string | null; reload: () => Promise<unknown> }) {
  const [said, say] = useState("");
  const write = useAction(async () => {
    const t = await api<Tag>("/api/spools/tag", { spool: s.id });
    say("Hold a blank tag against the back of the phone.");
    try {
      await new window.NDEFReader!().write({ records: [{ recordType: "url", data: t.url },
        { recordType: "mime", mediaType: "application/json", data: new TextEncoder().encode(JSON.stringify(t.json)) }] });
      say("Tag written. Stick it on the spool.");
    } catch (e) { say(""); throw new Error(`The tag was not written. ${(e as Error).message}`); }
  });
  if (!address) return <Address onSaved={reload} />;
  const url = `${address}/s/${s.key}`;
  const copy = () => navigator.clipboard ? navigator.clipboard.writeText(url).then(() => say("Copied."), () => say("Press and hold the link to copy it.")) : say("Press and hold the link to copy it.");
  return (
    <div className="stack">
      <div className="qr"><img src={qr(url)} alt={`QR code for spool ${s.id}`} /></div>
      <code>{url}</code>
      <div className="row"><Button onClick={() => void copy()}>Copy link</Button>
        {window.NDEFReader && <Button onClick={() => void write.run()} busy={write.busy}>Write an NFC tag</Button>}</div>
      <p role="status">{said}</p><ErrorNote>{write.error}</ErrorNote>
      {!window.NDEFReader && <details><summary>Make an NFC tag</summary><p>Copy the link and write it to an NTAG215 sticker with an app such as NFC Tools.</p></details>}
    </div>
  );
}

const SAID: Record<string, string> = { added: "Added", placed: "Put in", "taken out": "Taken out", used: "Used", weighed: "Amount set", dried: "Dried", archived: "Finished", restored: "Back on the list" };
function Past({ s }: { s: Spool }) {
  const { data, error } = useQuery({ queryKey: ["spool-history", s.id, s.left_g, JSON.stringify(s.in_printer), s.location], queryFn: () => call(History, "/api/spools/get", { spool: s.id }) });
  if (error) return <ErrorNote>{error.message}</ErrorNote>;
  return <ul className="past">{data?.history.map((e, i) => <li key={i}><span>{SAID[e.kind] ?? e.kind}{e.kind === "used" ? ` ${grams(e.grams ?? 0)}` : ""}{e.note && `, ${e.note}`}{e.kind !== "used" && e.grams !== null && `, ${grams(e.grams)} left`}</span><small className="soft">{ago(e.at)}</small></li>)}</ul>;
}

/** Places to tap. Before there are any of their own, a few usual ones. */
export function Homes({ d, value, busy, onPick }: { d: Data; value?: string | null; busy: boolean; onPick: (x: string) => void }) {
  const all = d.places.length ? d.places : others([]).slice(0, 5);
  return <div className="slot-picks">{all.map((x) => <Button key={x} disabled={busy} aria-pressed={value === x} onClick={() => onPick(x)}>{x}</Button>)}</div>;
}

function Unopened({ s, n, act }: { s: Spool; n: number; act: Act }) {
  const set = useAction((sealed: number) => act("count", { spool: s.id, sealed }));
  return (
    <div className="stack tight"><div className="stepper"><span>Unopened</span>
      <Button aria-label="One fewer" disabled={!n} busy={set.busy} icon={<Minus size={18} aria-hidden />} onClick={() => void set.run(n - 1)} /><b role="status">{n}</b>
      <Button aria-label="One more" busy={set.busy} icon={<Plus size={18} aria-hidden />} onClick={() => void set.run(n + 1)} /></div><ErrorNote>{set.error}</ErrorNote></div>
  );
}

/** Everything there is of one filament. */
export function StockSheet({ g, d, act, open, onClose }: { g: Stock; d: Data; act: Act; open: (s: Spool) => void; onClose: () => void }) {
  const may = useMay()("filament");
  const [editing, edit] = useState(false);
  const mine = g.spools.flatMap((id) => d.spools.find((s) => s.id === id) ?? []), s = mine[0]!;
  const started = mine.filter((x) => isIn(x) || !x.sealed), full = mine.filter((x) => !started.includes(x));
  const move = useAction((location: string) => act("count", { spool: s.id, location }));
  const at = [...new Set(full.map((x) => x.location))];
  if (editing) return <SpoolForm sheet={{ title: "Edit filament", onClose: () => edit(false) }} start={full[0] ?? s} mode="edit" whole submit="Save" own={d.spools} places={d.places} onSubmit={async (b) => { await act("update", { ...b, spool: (full[0] ?? s).id }); edit(false); }} />;
  return (
    <Sheet title={titleOf(s)} onClose={onClose}>
      <div className="spool-top"><Reel of={s} size={104} /><div><b>{many(mine.length)}, {grams(g.left_g)} left</b><p className="soft">{states(g, d)}.</p>{printText(s.print) && <p className="soft">{printText(s.print)}</p>}</div></div>
      {may && <><div><Button kind="main" icon={<PencilSimple size={20} aria-hidden />} onClick={() => edit(true)}>Edit</Button></div>
        <Unopened s={s} n={g.sealed} act={act} /></>}
      {may && full.length > 0 && <div className="stack tight"><h3>Unopened ones are kept in</h3><Homes d={d} value={at.length === 1 ? at[0] : null} busy={move.busy} onPick={(x) => void move.run(x)} /><ErrorNote>{move.error}</ErrorNote></div>}
      {started.length > 0 && <div className="stack"><h3>Opened</h3>{started.map((x) => <SpoolRow key={x.id} s={x} d={d} onClick={() => open(x)} />)}</div>}
      {full.length > 0 && <details><summary>Unopened, one by one</summary><div className="stack">{full.map((x) => <SpoolRow key={x.id} s={x} d={d} onClick={() => open(x)} />)}</div></details>}
    </Sheet>
  );
}

export function Detail({ s, d, act, reload, onClose, onOther, note }: { s: Spool; d: Data; act: Act; reload: () => Promise<unknown>; onClose: () => void; /** It is another spool in this slot. */ onOther?: (printer: string, slot: string) => void; note?: string }) {
  const inside = isIn(s), may = useMay();
  const [editing, edit] = useState(false);
  const [sure, setSure] = useState(false);
  const quick = useAction((action: string, body: Record<string, unknown>) => act(action, { spool: s.id, ...body }));
  const drop = useAction(async () => { onClose(); await act("remove", { spool: s.id }, "Deleted."); });
  const slots = d.printers.flatMap((p) => p.slots.filter((x) => !x.uuid && !(inside?.printer === p.name && inside.slot === x.slot)).map((x) => ({ p, x })));
  const g = d.stock.find((x) => x.stock === s.stock);
  if (editing) return <SpoolForm sheet={{ title: "Edit spool", onClose: () => edit(false) }} start={s} mode="edit" submit="Save" own={d.spools} places={d.places} onSubmit={async (b) => { await act("update", { ...b, spool: s.id }); edit(false); }} />;
  return (
    <Sheet title={titleOf(s)} onClose={onClose}>
      <div className="spool-top"><Reel of={s} size={104} /><div><b>{grams(s.left_g)} left of {grams(s.net_g)}</b>
        <p className="soft">No. {s.id}. {placeOf(s, d)}.</p><p className="soft">{s.sealed ? "Unopened." : s.dried_at ? `Dried ${ago(s.dried_at)}.` : "Not marked as dried."}</p>{printText(s.print) && <p className="soft">{printText(s.print)}</p>}{s.notes && <p>{s.notes}</p>}</div><Left s={s} /></div>
      {note && <p className="note" role="status">{note}</p>}
      <ErrorNote>{quick.error}</ErrorNote>
      {!may("filament") ? null : s.archived ? <div><Button onClick={() => void quick.run("restore", {})}>Put it back on the list</Button></div> : <>
        {inside && s.guess && <div className="card"><b>This is probably the spool in {placeOf(s, d)}.</b><div className="row"><Button kind="main" disabled={quick.busy} onClick={() => void quick.run("place", { printer: inside.printer, slot: inside.slot })}>Yes, it is</Button><Button onClick={() => onOther?.(inside.printer, inside.slot)}>Another spool</Button></div></div>}
        <div className="row"><Button kind={s.guess ? "plain" : "main"} icon={<PencilSimple size={20} aria-hidden />} onClick={() => edit(true)}>Edit</Button>
          {inside && !s.guess && !s.bambu_tag && <Button onClick={() => onOther?.(inside.printer, inside.slot)}>Another spool is in</Button>}
          {inside && !s.guess && may("settings") && <Link to="/optimize" search={{ printer: inside.printer, what: "filament", slot: slotOf(inside.slot) }} className="btn plain"><Sliders size={20} aria-hidden /><span>Optimize</span></Link>}
          <Button disabled={quick.busy} onClick={() => void quick.run("dried", {})}>I dried it</Button></div>
        {!s.bambu_tag && slots.length > 0 && <div className="stack"><h3>{inside ? "Move it to" : "Put it in"}</h3>
          {d.printers.map((p) => { const mine = slots.filter((o) => o.p === p); return mine.length > 0 && <div key={p.name} className="stack tight">
            {d.printers.length > 1 && <span className="soft">{p.name}</span>}
            <div className="slot-picks">{mine.map(({ x }) => <Button key={x.slot} disabled={quick.busy} aria-label={`${p.name}, ${x.label}`} onClick={() => void quick.run("place", { printer: p.name, slot: x.slot })}>{x.label.replace(/^Slot /, "")}</Button>)}</div></div>; })}</div>}
        <div className="stack"><h3>{inside ? "Take it out and keep it in" : "Keep it in"}</h3><Homes d={d} value={inside ? null : s.location} busy={quick.busy} onPick={(x) => void quick.run(inside ? "take-out" : "update", { location: x })} /></div>
        {g && <Unopened s={s} n={g.sealed} act={act} />}
        <div>
          <Amount title="Weigh it" label="Grams on a kitchen scale, spool and all" onSave={(g) => act("weigh", { spool: s.id, scale_g: g })}
            help={`${s.empty_g} g comes off for the empty spool${s.empty_guessed ? ". That is a guess for this brand; set the real weight under Edit" : ""}.`} />
          <Amount title="Take off filament I used" label="Grams used" onSave={(g) => act("use", { spool: s.id, grams: g })} />
          <details><summary>History</summary><Past s={s} /></details>
          <details><summary>Label and NFC tag</summary><Label s={s} address={d.address} reload={reload} /></details>
        </div>
        <div className="row"><Button disabled={quick.busy} onClick={() => void quick.run("archive", {})}>It is finished</Button>
          <Button kind="danger" busy={drop.busy} onClick={() => (sure ? void drop.run() : setSure(true))}>{sure ? "Delete it and its history?" : "Delete"}</Button></div></>}
    </Sheet>
  );
}
