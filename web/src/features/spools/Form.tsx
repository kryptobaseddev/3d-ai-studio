import { useQuery } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type FormEvent, type InputHTMLAttributes, type ReactNode } from "react";
import { load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { work } from "../../lib/work";
import { Button, ErrorNote, Field, Sheet, Skeleton, Switch } from "../../ui";
import { Reel } from "./parts";
import { Scan } from "./Scan";
import { Catalog, FINISH, FINISHES, near, others, printText, same, type Finish, type Found, type Print, type Slot, type Spool } from "./types";

type Mode = "many" | "one" | "edit";
type Props = { start: Partial<Spool> | Slot; mode: Mode; own: Spool[]; places: string[]; /** What identical spools have in common, for all of them at once. */ whole?: boolean; submit: string; onSubmit: (d: Record<string, unknown>) => Promise<unknown>; onOwn?: (id: number) => void; /** Its own pop-up, with the main button always in view. */ sheet?: { title: string; onClose: () => void } };

const OTHER = "\0other";
const MATERIALS = ["PLA", "PETG", "ABS", "ASA", "TPU", "PLA-CF", "PETG-CF", "PC", "PA", "PVA"];
const SIZES = [250, 500, 750, 1000, 2000, 3000, 5000];
const sizeName = (g: number) => (g < 1000 ? `${g} g` : `${g / 1000} kg`);
const number = { type: "number", inputMode: "decimal", step: "any" } as const;

/** Temperatures as text boxes; what differs from the catalog is what the box says. */
const boxes = (p: Print | null | undefined) => ({
  nozzle: (p?.nozzle?.length ? p.nozzle : [null]).map((n) => [n?.c[0], n?.c[1], n?.speed?.[0], n?.speed?.[1]].map((x) => String(x ?? ""))),
  bed: [0, 1].map((i) => String(p?.bed_c?.[i] ?? "")), dry: [String(p?.dry?.temp_c ?? ""), String(p?.dry?.hours ?? "")],
});
const pair = (a: string | undefined, b: string | undefined) => (a || b ? [a || b, b || a] : null);
const unbox = (b: ReturnType<typeof boxes>) => ({
  nozzle: b.nozzle.filter((n) => n[0] || n[1]).map((n) => ({ c: pair(n[0], n[1]), speed: pair(n[2], n[3]) })),
  bed_c: pair(b.bed[0], b.bed[1]), dry: b.dry[0] ? { temp_c: b.dry[0], hours: b.dry[1] || null } : null,
});

const NEW = "new-spools";
interface Begun { brand: string; line: string; material: string; name: string; hex: string[]; finish: Finish; size: string; left: string; code: string; label: ReturnType<typeof boxes> | null; typing: { brand: boolean; line: boolean; size: boolean; place: boolean }; custom: boolean; extra: Record<string, string> }

export function SpoolForm(p: Props) {
  const { data, error } = useQuery({ ...load("/api/spools/catalog", Catalog), staleTime: Infinity });
  if (data) return <Form {...p} catalog={data} />;
  const wait = error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />;
  return p.sheet ? <Sheet {...p.sheet}>{wait}</Sheet> : wait;
}

function Form({ start, mode, own, places, submit, onSubmit, onOwn, sheet, whole, catalog }: Props & { catalog: Catalog }) {
  const s = start as Partial<Spool>;
  // a printer puts Bambu's own type in `name`; on a spool of ours that is `line`
  const first = "slot" in start ? { ...s, line: start.name, brand: start.name ? "Bambu Lab" : null, name: null } : mode === "many" ? { brand: [...own].sort((a, b) => b.id - a.id)[0]?.brand } : s;
  // a form for new spools that was still open when the app was closed
  const was = useState(() => (mode === "many" ? work.read<Begun>(NEW) : null))[0];
  const [brand, setBrand] = useState(was?.brand ?? first.brand ?? "");
  const [line, setLine] = useState(was?.line ?? first.line ?? "");
  const [material, setMaterial] = useState(was?.material ?? s.material ?? "");
  const [name, setName] = useState(was?.name ?? first.name ?? "");
  const [hex, setHex] = useState<string[]>(was?.hex ?? [s.color ?? "#808080", ...(s.more_colors ?? [])]);
  const [finish, setFinish] = useState<Finish>(was?.finish ?? s.finish ?? (s.more_colors?.length ? "split" : "standard"));
  const [size, setSize] = useState(was?.size ?? String(s.net_g ?? 1000));
  const [left, setLeft] = useState(was?.left ?? (mode === "edit" ? String(s.left_g) : size));
  const twins = mode === "edit" ? own.filter((o) => o.stock === s.stock).length : 1;
  const [all, setAll] = useState(true);
  const [empty, setEmpty] = useState(mode === "edit" && s.empty_g && !s.empty_guessed ? String(s.empty_g) : "");
  const [code, setCode] = useState(was?.code ?? "");
  const [label, setLabel] = useState<ReturnType<typeof boxes> | null>(was?.label ?? null);
  const [typing, type] = useState(was?.typing ?? { brand: false, line: false, size: false, place: false });
  const [picking, pick] = useState(false);
  const save = useAction(async (d: Record<string, unknown>) => { await onSubmit(d); if (mode === "many") work.drop(NEW); });
  const formId = useId();

  const B = catalog.brands.find((b) => same(b.brand, brand));
  const L = B?.lines.find((l) => same(l.line, line));
  const mine = own.filter((o) => o.name && same(o.brand, brand) && same(o.line, line)).map((o) => ({ name: o.name!, hex: [o.color, ...o.more_colors], finish: o.finish, old: false }));
  const colors = L ? [...L.colors, ...mine.filter((m, i) => !L.colors.some((c) => same(c.name, m.name)) && mine.findIndex((x) => same(x.name, m.name)) === i)] : [];
  const chosen = colors.find((c) => same(c.name, name));
  const [custom, setCustom] = useState(was?.custom ?? (!!first.name && !chosen));
  const [extra, setExtra] = useState<Record<string, string>>(was?.extra ?? {});
  const now: Begun = { brand, line, material, name, hex, finish, size, left, code, label, typing, custom, extra }, told = JSON.stringify(now), before = useRef(told);
  useEffect(() => { if (mode === "many" && before.current !== told) { before.current = told; work.save(NEW, now); } }, [mode, told]);       // eslint-disable-line react-hooks/exhaustive-deps
  const free = custom || !L;                                        // no list to pick from, or they want their own
  const multi = finish === "split" || finish === "gradient";
  const usual = L?.print;
  const print = label ?? boxes(s.label ? { ...usual, ...s.label } : usual);
  const seen = "slot" in start ? start.color : null;
  const brands = [...new Set([...catalog.brands.map((b) => b.brand), ...own.flatMap((o) => o.brand ?? [])])].filter((b, i, a) => a.findIndex((x) => same(x, b)) === i);
  const kinds = [...new Set((B?.lines ?? []).map((l) => l.material))].sort((a, b) => Number(b === s.material) - Number(a === s.material));

  const toLine = (l: string, b = B) => {
    const x = b?.lines.find((o) => same(o.line, l));
    setLine(l); setLabel(null);
    if (x) { setMaterial(x.material); if (!chosen || !x.colors.some((c) => same(c.name, name))) { setName(""); setFinish(x.finish); pick(true); } setCustom(false); }
  };
  const toBrand = (b: string) => { setBrand(b); setLine(""); setLabel(null); setName(""); setCustom(false); pick(false); };
  const toColor = (c: { name: string; hex: string[]; finish: Finish }) => { setName(c.name); setHex(c.hex); setFinish(c.finish); setCustom(false); pick(false); };
  const toFinish = (f: Finish) => { setFinish(f); setHex((h) => (f === "split" || f === "gradient" ? (h.length > 1 ? h : [...h, "#FFFFFF"]) : h.slice(0, 1))); };
  const toSize = (g: string) => { setSize(g); if (mode !== "edit" || s.sealed) setLeft(g); };
  const fill = (f: Found | null, c: string) => {
    setCode(c);
    if (!f) return;
    const known = catalog.brands.find((b) => same(b.brand, f.brand))?.lines.find((l) => same(l.line, f.line))?.colors.some((x) => same(x.name, f.name));
    setBrand(f.brand ?? ""); setLine(f.line ?? ""); setMaterial(f.material); setName(f.name ?? ""); setHex([f.color, ...f.more_colors]); setFinish(f.finish);
    toSize(String(f.net_g)); setCustom(!known); pick(false); setLabel(f.label ? boxes(f.label) : null); type({ ...typing, brand: false, line: false, size: false });
  };

  const send = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!free && !chosen) return pick(true);
    const extra = Object.fromEntries(new FormData(e.currentTarget)) as Record<string, string>;
    void save.run({
      brand, line, material, name, color: hex[0], more_colors: multi ? hex.slice(1) : [], finish, net_g: size || 1000, empty_g: empty, ...extra, ...(code && { code }),
      ...(mode !== "edit" ? { left_g: left } : { ...(Number(left) !== s.left_g && { left_g: left }), ...((whole || (twins > 1 && all)) && { all: true }) }), ...(label && { label: JSON.stringify(label) === JSON.stringify(boxes(usual)) ? null : unbox(label) }),
    });
  };
  const text = (title: string, props: InputHTMLAttributes<HTMLInputElement>, help?: ReactNode) =>
    <Field label={title} help={help}>{(id, h) => <input id={id} aria-describedby={h} autoComplete="off" {...props} />}</Field>;
  const range = (title: string, v: string[], at: number, set: (v: string[]) => void, max: number) =>
    <Field label={title}>{(id) => <span className="range">{[0, 1].map((i) => <input key={i} id={i ? undefined : id} aria-label={i ? `${title}, up to` : undefined} {...number} min={0} max={max} value={v[at + i]} onChange={(e) => set(v.map((x, j) => (j === at + i ? e.target.value : x)))} />)}</span>}</Field>;

  // new spools usually go where the last ones went
  const home = (mode === "many" ? [...own].sort((a, b) => b.id - a.id)[0]?.location : s.location) ?? "";
  const kept = s.in_printer?.sure ? "Goes back to" : "Kept in", spots = mode === "edit" || own.some((o) => o.spot);
  const go = <Button kind="main" type="submit" form={formId} busy={save.busy}>{submit}</Button>;
  const form = (
    <form id={formId} className="stack spool-form" onSubmit={send} onInput={(e) => setExtra(Object.fromEntries(new FormData(e.currentTarget)) as Record<string, string>)}>
      {mode !== "edit" && <Scan onFound={fill} onOwn={onOwn} />}
      <div className="pair">
        {typing.brand ? text("Brand", { value: brand, onChange: (e) => setBrand(e.target.value), autoFocus: true }) :
          <Field label="Brand">{(id) => <select id={id} value={brands.find((b) => same(b, brand)) ?? brand} onChange={(e) => { const v = e.target.value; toBrand(v === OTHER ? "" : v); type({ ...typing, brand: v === OTHER, line: false }); }}>
            <option value="">Not sure</option>{brands.map((b) => <option key={b}>{b}</option>)}<option value={OTHER}>Another brand</option></select>}</Field>}
        {B && !typing.line ?
          <Field label="Type">{(id) => <select id={id} required value={L?.line ?? line} onChange={(e) => { if (e.target.value === OTHER) { setLine(""); type({ ...typing, line: true }); } else toLine(e.target.value); }}>
            <option value="" disabled>Choose</option>{line && !L && <option>{line}</option>}
            {kinds.map((k) => <optgroup key={k} label={k}>{B.lines.filter((l) => l.material === k).map((l) => <option key={l.line}>{l.line}</option>)}</optgroup>)}
            <option value={OTHER}>Not in this list</option></select>}</Field> :
          <>{text("Material", { list: "spool-materials", value: material, required: true, onChange: (e) => setMaterial(e.target.value.toUpperCase()) })}
            <datalist id="spool-materials">{MATERIALS.map((m) => <option key={m} value={m} />)}</datalist></>}
      </div>
      {typing.line && text("Type on the box", { value: line, onChange: (e) => setLine(e.target.value), placeholder: "Matte, Silk, High Speed" })}

      {!free && <Field label="Color">{(id) => <button type="button" id={id} className="pick" aria-expanded={picking} onClick={() => pick(!picking)}>
        {chosen ? <><Reel of={{ color: hex[0]!, more_colors: hex.slice(1), finish, line }} size={30} /><span>{chosen.name}</span>{finish !== "standard" && <small>{FINISH[finish]}</small>}</> : <span className="soft">Choose a color</span>}</button>}</Field>}
      {!free && picking && <Swatches key={line} line={line} colors={seen ? [...colors].sort((a, b) => near(a.hex[0]!, seen) - near(b.hex[0]!, seen)) : colors} value={chosen?.name} onPick={toColor} onOther={() => { setCustom(true); setName(""); pick(false); }} />}
      {free && (!B || line || typing.line || custom) && <>
        <div className="pair">
          {text("Color name", { value: name, onChange: (e) => setName(e.target.value) })}
          <Field label="Finish">{(id) => <select id={id} value={finish} onChange={(e) => toFinish(e.target.value as Finish)}>{FINISHES.map((f) => <option key={f} value={f}>{FINISH[f]}</option>)}</select>}</Field>
        </div>
        <div className="row hexes">{hex.map((h, i) => <input key={i} type="color" aria-label={i ? `Color ${i + 1}` : "Color"} value={h.toLowerCase()} onChange={(e) => setHex(hex.map((x, j) => (j === i ? e.target.value.toUpperCase() : x)))} />)}
          {multi && hex.length < 6 && <Button kind="quiet" onClick={() => setHex([...hex, "#808080"])}>Add a color</Button>}
          {multi && hex.length > 2 && <Button kind="quiet" onClick={() => setHex(hex.slice(0, -1))}>Remove one</Button>}
          {L && <Button kind="quiet" onClick={() => { setCustom(false); setName(""); pick(true); }}>Back to the list</Button>}</div>
      </>}

      <div className={mode === "many" ? "trio" : "pair"}>
        {typing.size ? text("Full spool, grams", { ...number, min: 1, max: 20000, value: size, required: true, onChange: (e) => toSize(e.target.value) }) :
          <Field label="Full spool">{(id) => <select id={id} value={size} onChange={(e) => (e.target.value === OTHER ? type({ ...typing, size: true }) : toSize(e.target.value))}>
            {[...new Set([...SIZES, Number(size)])].sort((a, b) => a - b).map((g) => <option key={g} value={g}>{sizeName(g)}</option>)}<option value={OTHER}>Other</option></select>}</Field>}
        {whole ? text("Empty spool, grams", { ...number, min: 0, max: 20000, value: empty, placeholder: String(L?.empty_g ?? s.empty_g ?? 250), onChange: (e) => setEmpty(e.target.value) }) : text("Grams left", { ...number, min: 0, max: 20000, value: left, required: true, onChange: (e) => setLeft(e.target.value) })}
        {mode === "many" && text("How many", { name: "count", type: "number", inputMode: "numeric", min: 1, max: 50, defaultValue: extra.count ?? 1 })}
      </div>
      {mode !== "one" && !whole && <div className={spots ? "pair" : undefined}>
        {typing.place ? text(kept, { name: "location", maxLength: 40, autoFocus: true, defaultValue: extra.location === OTHER ? "" : extra.location, placeholder: "Bedroom shelf" }) :
          <Field label={kept}>{(id) => <select id={id} name="location" defaultValue={extra.location ?? home} onChange={(e) => { if (e.target.value === OTHER) type({ ...typing, place: true }); }}>
            <option value="">Not said</option>{[...new Set([...places, ...(home ? [home] : [])])].map((x) => <option key={x}>{x}</option>)}
            {others(places).length > 0 && <optgroup label="Common places">{others(places).filter((x) => x !== home).map((x) => <option key={x}>{x}</option>)}</optgroup>}<option value={OTHER}>Another place</option></select>}</Field>}
        {spots && text("Exact spot", { name: "spot", maxLength: 40, defaultValue: extra.spot ?? s.spot ?? "", placeholder: "Not needed" })}</div>}
      {mode === "edit" && !whole && <div className="pair">{text("Empty spool, grams", { ...number, min: 0, max: 20000, value: empty, placeholder: String(L?.empty_g ?? s.empty_g ?? 250), onChange: (e) => setEmpty(e.target.value) })}
        {text("Notes", { name: "notes", maxLength: 500, defaultValue: extra.notes ?? s.notes ?? "" })}</div>}
      {twins > 1 && !whole && <Switch label={`Change all ${twins} of these`} help="Brand, type, color, size and print settings. What is left, the place and the notes are only for this spool." checked={all} onChange={setAll} />}

      <details><summary>Print settings<small className="soft">{printText(label ? unbox(label) : { ...usual, ...s.label })}</small></summary>
        <div className="stack">
          {print.nozzle.map((n, i) => { const set = (v: string[]) => setLabel({ ...print, nozzle: print.nozzle.map((x, j) => (j === i ? v : x)) });
            return <div className="pair" key={i}>{range("Nozzle °C", n, 0, set, 450)}{range("At mm/s", n, 2, set, 2000)}</div>; })}
          {print.nozzle.length < 4 && <div><Button kind="quiet" onClick={() => setLabel({ ...print, nozzle: [...print.nozzle, ["", "", "", ""]] })}>Add another speed</Button></div>}
          <div className="pair">{range("Bed °C", print.bed, 0, (bed) => setLabel({ ...print, bed }), 150)}
            <Field label="Dry at °C, hours">{(id) => <span className="range">{[0, 1].map((i) => <input key={i} id={i ? undefined : id} aria-label={i ? "Drying hours" : undefined} {...number} min={0} max={i ? 72 : 150} value={print.dry[i]} onChange={(e) => setLabel({ ...print, dry: print.dry.map((x, j) => (j === i ? e.target.value : x)) })} />)}</span>}</Field></div>
        </div>
      </details>
      {!sheet && <ErrorNote>{save.error}</ErrorNote>}
      {!sheet && go}
    </form>
  );
  return sheet ? <Sheet {...sheet} onClose={() => { if (mode === "many") work.drop(NEW); sheet.onClose(); }} foot={<>{save.error && <ErrorNote>{save.error}</ErrorNote>}{go}</>}>{form}</Sheet> : form;
}

function Swatches({ line, colors, value, onPick, onOther }: { line: string; colors: { name: string; hex: string[]; finish: Finish; old: boolean }[]; value?: string; onPick: (c: { name: string; hex: string[]; finish: Finish }) => void; onOther: () => void }) {
  const [q, setQ] = useState("");
  const [old, showOld] = useState(false);
  const fits = colors.filter((c) => c.name.toLowerCase().replace("grey", "gray").includes(q.trim().toLowerCase().replace("grey", "gray")));
  const now = fits.filter((c) => old || !c.old || c.name === value);
  return (
    <div className="swatches">
      {colors.length > 12 && <input type="search" aria-label="Find a color" placeholder="Find a color" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); if (now[0]) onPick(now[0]); } }} />}
      <div className="grid">{now.map((c) => <button type="button" key={c.name} aria-pressed={c.name === value} onClick={() => onPick(c)}><Reel of={{ color: c.hex[0]!, more_colors: c.hex.slice(1), finish: c.finish, line }} size={34} /><span>{c.name}</span></button>)}</div>
      <div className="row">{!old && fits.length > now.length && <Button kind="quiet" onClick={() => showOld(true)}>{`${fits.length - now.length} no longer sold`}</Button>}<Button kind="quiet" onClick={onOther}>Another color</Button></div>
    </div>
  );
}
