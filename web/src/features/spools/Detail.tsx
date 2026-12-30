import { useState, type FormEvent } from "react";
import { renderSVG } from "uqr";
import { api } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, ErrorNote, Field, Sheet } from "../../ui";
import { SpoolForm } from "./Form";
import { Left, Reel } from "./parts";
import { ago, grams, isIn, placeOf, printText, titleOf, type Data, type Spool } from "./types";

type Act = (action: string, body: Record<string, unknown>, said?: string) => Promise<unknown>;
type Tag = { url: string; json: object };
declare global { interface Window { NDEFReader?: new () => { write(m: object): Promise<void> } } }

export const qr = (url: string) => `data:image/svg+xml,${encodeURIComponent(renderSVG(url, { ecc: "M", border: 3 }))}`;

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

export function Detail({ s, d, act, reload, onClose, note }: { s: Spool; d: Data; act: Act; reload: () => Promise<unknown>; onClose: () => void; note?: string }) {
  const inside = isIn(s), may = useMay();
  const quick = useAction((action: string, body: Record<string, unknown>) => act(action, { spool: s.id, ...body }));
  const slots = d.printers.flatMap((p) => p.slots.filter((x) => !x.uuid && !(inside?.printer === p.name && inside.slot === x.slot)).map((x) => ({ p, x })));
  return (
    <Sheet title={titleOf(s)} onClose={onClose}>
      <div className="spool-top"><Reel of={s} size={104} /><div><b>{grams(s.left_g)} left of {grams(s.net_g)}</b>
        <p className="soft">No. {s.id}. {placeOf(s, d)}.</p><p className="soft">{s.dried_at ? `Dried ${ago(s.dried_at)}.` : "Not marked as dried."}</p>{printText(s.print) && <p className="soft">{printText(s.print)}</p>}</div><Left s={s} /></div>
      {note && <p className="note" role="status">{note}</p>}
      <ErrorNote>{quick.error}</ErrorNote>
      {!may("prints") ? null : s.archived ? <div><Button onClick={() => void quick.run("restore", {})}>Put it back on the list</Button></div> : <>
        {!s.bambu_tag && slots.length > 0 && <div className="stack"><h3>{inside ? "Move it to" : "Put it in"}</h3>
          {d.printers.map((p) => { const mine = slots.filter((o) => o.p === p); return mine.length > 0 && <div key={p.name} className="stack tight">
            {d.printers.length > 1 && <span className="soft">{p.name}</span>}
            <div className="slot-picks">{mine.map(({ x }) => <Button key={x.slot} disabled={quick.busy} aria-label={`${p.name}, ${x.label}`} onClick={() => void quick.run("place", { printer: p.name, slot: x.slot })}>{x.label.replace(/^Slot /, "")}</Button>)}</div></div>; })}</div>}
        {d.places.length > 0 && <div className="stack"><h3>Keep it in</h3><div className="slot-picks">{d.places.map((x) => <Button key={x} disabled={quick.busy} aria-pressed={!inside && s.location === x}
          onClick={() => void quick.run(inside ? "take-out" : "update", { location: x })}>{x}</Button>)}</div></div>}
        <div className="row">{inside && <Button disabled={quick.busy} onClick={() => void quick.run("take-out", {})}>I took it out</Button>}
          <Button disabled={quick.busy} onClick={() => void quick.run("dried", {})}>I dried it</Button></div>
        <div>
          <Amount title="Weigh it" label="Grams on a kitchen scale, spool and all" onSave={(g) => act("weigh", { spool: s.id, scale_g: g })}
            help={`${s.empty_g} g comes off for the empty spool${s.empty_guessed ? ". That is a guess for this brand; set the real weight under Change details" : ""}.`} />
          <Amount title="Take off filament I used" label="Grams used" onSave={(g) => act("use", { spool: s.id, grams: g })} />
          <details><summary>Label and NFC tag</summary><Label s={s} address={d.address} reload={reload} /></details>
          <details><summary>Change details</summary><SpoolForm key={JSON.stringify(s)} start={s} mode="edit" submit="Save" own={d.spools} places={d.places} onSubmit={(b) => act("update", { ...b, spool: s.id })} /></details>
        </div>
        <div><Button kind="danger" disabled={quick.busy} onClick={() => void quick.run("archive", {})}>It is finished</Button></div></>}
    </Sheet>
  );
}
