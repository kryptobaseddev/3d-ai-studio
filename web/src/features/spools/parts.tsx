import { useState, type FormEvent, type ReactNode } from "react";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field, Switch } from "../../ui";
import { grams, placeOf, titleOf, type Data, type Slot, type Spool } from "./types";

export function Reel({ of, size = 48 }: { of: { color: string | null; more_colors?: string[]; clear?: boolean }; size?: number }) {
  const c = [of.color ?? "#8b919b", ...(of.more_colors ?? [])];
  const paint = c.length > 1 ? `conic-gradient(${c.map((x, i) => `${x} ${(i / c.length) * 100}% ${((i + 1) / c.length) * 100}%`).join(",")})` : `linear-gradient(${c[0]},${c[0]})`;
  return <span className={of.clear ? "reel clear" : "reel"} aria-hidden style={{ width: size, height: size, "--paint": paint } as React.CSSProperties} />;
}

export function Left({ s }: { s: Spool }) {
  return <span className={s.low ? "left low" : "left"} aria-hidden><i style={{ width: `${Math.min(100, (s.left_g / s.net_g) * 100)}%` }} /></span>;
}

export function SpoolRow({ s, d, onClick }: { s: Spool; d: Data; onClick: () => void }) {
  return (
    <button type="button" className="spool" onClick={onClick}>
      <Reel of={s} />
      <span className="about"><b>{titleOf(s)}</b>
        <span className={s.low ? "low" : ""}>{grams(s.left_g)} left{s.low && ", running low"}</span>
        <span>No. {s.id}. {placeOf(s, d)}</span></span>
      <Left s={s} />
    </button>
  );
}

const MATERIALS = ["PLA", "PETG", "ABS", "ASA", "TPU", "PLA-CF", "PETG-CF", "PC", "PA", "PVA"];
type Start = Partial<Spool> | Slot;

/** Details of a spool. `mode` decides what else is asked: how much is left, and how many. */
export function SpoolForm({ start, mode, brands, submit, onSubmit }: { start: Start; mode: "many" | "one" | "edit"; brands: string[]; submit: string; onSubmit: (d: Record<string, unknown>) => Promise<unknown> }) {
  const s = start as Partial<Spool>;
  const [two, setTwo] = useState(!!s.more_colors?.length);
  const [clear, setClear] = useState(!!s.clear);
  const save = useAction(onSubmit);
  const send = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const { second, ...d } = Object.fromEntries(new FormData(e.currentTarget)) as Record<string, string>;
    void save.run({ ...d, clear, more_colors: two ? [second, ...(s.more_colors ?? []).slice(1)] : [] });
  };
  const text = (label: string, name: string, p: React.InputHTMLAttributes<HTMLInputElement> = {}, help?: ReactNode) =>
    <Field label={label} help={help}>{(id, h) => <input id={id} aria-describedby={h} name={name} autoComplete="off" {...p} />}</Field>;
  const number = { type: "number", inputMode: "decimal", min: 0, max: 20000, step: "any" } as const;
  return (
    <form className="stack" onSubmit={send}>
      <datalist id="spool-brands">{[...new Set(["Bambu Lab", "ELEGOO", "SUNLU", ...brands])].map((b) => <option key={b} value={b} />)}</datalist>
      <datalist id="spool-materials">{MATERIALS.map((m) => <option key={m} value={m} />)}</datalist>
      <div className="pair">
        {text("Material", "material", { list: "spool-materials", defaultValue: s.material ?? "", required: true })}
        {text("Brand", "brand", { list: "spool-brands", defaultValue: s.brand ?? "", placeholder: "Leave blank if unknown" })}
      </div>
      <div className="pair">
        <Field label="Colour">{(id) => <input id={id} name="color" type="color" defaultValue={(s.color ?? "#808080").toLowerCase()} />}</Field>
        {two && <Field label="Second colour">{(id) => <input id={id} name="second" type="color" defaultValue={(s.more_colors?.[0] ?? "#ffffff").toLowerCase()} />}</Field>}
      </div>
      <Switch label="Mixed colours" checked={two} onChange={setTwo} />
      <Switch label="See-through" checked={clear} onChange={setClear} />
      <div className="pair">
        {mode === "many" && text("How many the same", "count", { type: "number", inputMode: "numeric", min: 1, max: 50, defaultValue: 1 })}
        {mode !== "edit" && text("Grams left", "left_g", { ...number, placeholder: "Blank if new" })}
      </div>
      <details><summary>More details</summary>
        <div className="stack">
          {text("Name on the box", "name", { defaultValue: s.name ?? "" })}
          {text("Where you keep it", "location", { defaultValue: s.location ?? "", placeholder: "Shelf, dry box" })}
          <div className="pair">
            {text("Grams on a full spool", "net_g", { ...number, min: 1, defaultValue: s.net_g ?? 1000 })}
            {mode === "edit" && text("Empty spool weighs, grams", "empty_g", { ...number, defaultValue: s.empty_guessed ? "" : s.empty_g, placeholder: "About 250" })}
          </div>
        </div>
      </details>
      <ErrorNote>{save.error}</ErrorNote>
      <Button kind="main" type="submit" busy={save.busy}>{submit}</Button>
    </form>
  );
}
