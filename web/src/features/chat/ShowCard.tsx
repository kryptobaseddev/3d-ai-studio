import { Link } from "@tanstack/react-router";
import { ArrowRight, DownloadSimple } from "@phosphor-icons/react";
import { useState } from "react";
import { Button, ErrorNote } from "../../ui";
import { Running } from "../printers/Running";
import type { Param as Setting } from "../tools/catalog";
import { Controls, filled, type Values } from "../tools/Controls";
import { Swatches, useLoaded } from "../tools/Swatches";
import type { Chat, Model } from "./chat";
import { Undo } from ".";
import { Pair } from "./Preview";
import { said, type Field, type Show } from "./show";
import { useDials } from "./useDials";

const KINDS = { choice: "choice", number: "number", text: "text", switch: "bool", color: "color" } as const;
const asSetting = (f: Field): Setting => ({ name: f.name, label: f.label, type: KINDS[f.type], default: f.value, min: f.min, max: f.max, unit: f.unit, choices: f.choices });

/** Controls the agent put in its answer. Once the talk has moved on they only show what was offered. */
export function ShowCard({ show, over, chat, models }: { show: Show; over: boolean; chat: Chat; models: Model[] }) {
  const now = models.at(-1);
  const pair = show.compare?.map((n) => models.find((m) => m.version === n));
  return (
    <section className={over ? "card show over" : "card show"} aria-label={show.title ?? "Choices"}>
      {show.title && <h3>{show.title}</h3>}
      {!!show.facts?.length && <dl className="show-facts">{show.facts.map((f, i) => <div key={i}><dt>{f.label}</dt><dd>{f.color && <i style={{ background: f.color }} aria-hidden />}{f.value}</dd></div>)}</dl>}
      {pair?.[0] && pair[1] && <Pair a={pair[0]} b={pair[1]} />}
      {show.printer && !over && <Running name={show.printer} />}
      {!over && <Picks show={show} chat={chat} now={now} />}
    </section>
  );
}

function Picks({ show, chat, now }: { show: Show; chat: Chat; now?: Model }) {
  const fields = show.fields ?? [];
  const [v, setV] = useState<Values>(() => Object.fromEntries(fields.map((f) => [f.name, f.value ?? (f.type === "switch" ? false : f.type === "choice" ? f.choices![0]!.value : f.type === "number" ? f.min ?? 0 : f.type === "color" ? f.choices?.[0]?.value ?? "" : "")])));
  const [error, setError] = useState<string | null>(null);
  const press = (b: NonNullable<Show["buttons"]>[number]) => {
    try {
      const loose = show.live && now ? [] : fields;
      const x = filled(loose.map(asSetting), v);
      setError(null);
      void chat.send(said(b, loose, x), []);
    } catch (e) { setError((e as Error).message); }
  };
  return <>
    {show.live && now ? <Live fields={fields} m={now} chat={chat} /> : fields.map((f) => <One key={f.name} f={f} value={v[f.name]} set={(x) => setV((o) => ({ ...o, [f.name]: x }))} />)}
    <ErrorNote>{error}</ErrorNote>
    {!!show.buttons?.length && <div className="row">{show.buttons.map((b, i) => {
      const file = now?.color_3mf ?? now?.stl;
      if (b.does === "save_file") return file && <a key={i} className="btn" href={file} download><DownloadSimple size={20} aria-hidden /><span>{b.label}</span></a>;
      return <Button key={i} kind={i ? "plain" : "main"} disabled={chat.busy} onClick={() => press(b)}>{b.label}</Button>;
    })}</div>}
  </>;
}

function One({ f, value, set, p = asSetting(f) }: { f: Field; value: unknown; set: (x: unknown) => void; p?: Setting }) {
  const loaded = useLoaded();
  if (f.type === "color") return <Swatches label={f.label} value={String(value ?? "")} options={f.choices ?? loaded} set={set} />;
  return <Controls params={[p]} value={{ [p.name]: value }} onChange={(_, x) => set(x)} />;
}

/** Settings of the model itself: it changes under the person's hand. */
function Live({ fields, m, chat }: { fields: Field[]; m: Model; chat: Chat }) {
  const d = useDials(m, chat);
  const mine = fields.flatMap((f) => { const p = d.params.find((x) => x.name === f.name); return p ? [{ f, p }] : []; });
  if (!mine.length) return <p className="soft">These settings belong to an earlier model.</p>;
  return <fieldset className="bare" disabled={chat.busy}>
    {mine.map(({ f, p }) => <One key={p.name} f={p.type === "color" ? { ...f, type: "color" } : { ...f, type: "text" }} p={{ ...p, label: f.label, advanced: false, show_if: undefined }} value={d.values[p.name]} set={(x) => d.move(p.name, x)} />)}
    <ErrorNote>{d.error}</ErrorNote>
    <Undo d={d} chat={chat} of={mine.map((x) => x.p.name)} />
  </fieldset>;
}

/** Something it will remember in every chat. Settings has the list, where it can be deleted. */
export const Learned = ({ text }: { text: string }) => <p className="learned">I'll remember: {text} <Link to="/settings/$section" params={{ section: "ai" }} hash="memory">Change<ArrowRight size={14} aria-hidden /></Link></p>;
