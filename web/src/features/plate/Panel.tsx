import { AlignCenterHorizontal, AlignCenterVertical, ArrowClockwise, ArrowCounterClockwise, Checks, CirclesThree, CirclesThreePlus, Copy, Eraser, FlipHorizontal, GridNine, LockSimple, LockSimpleOpen, MagicWand, PaintBrushBroad, PaintBucket, PencilSimple, Plus, Prohibit, PuzzlePiece, Scissors, SelectionPlus, SlidersHorizontal, Stack, StackPlus, Trash, Cube } from "@phosphor-icons/react";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useId, useState, type ReactNode } from "react";
import { Quaternion, Vector3 } from "three";
import type { Slot } from "../../lib/schemas";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Sheet, Switch } from "../../ui";
import { Inside, none } from "../prints/Tune";
import { along, dims, MARKED } from "./shapes";
import type { Hold } from "./state";
import type { Brush, Cut, Layer, PaintSet, PlateColor, Thing, Tool } from "./types";

interface Props { hold: Hold; one: Thing | undefined; chosen: Thing[]; several: boolean; choose: (ids: string[], on: boolean) => void; copy: (all: Thing[]) => void; tool: Tool; pick: (id: string | null) => void; paint: PaintSet; setPaint: (p: PaintSet) => void; cut: Cut | null; setCut: (c: Cut | null) => void; loaded: Slot[]; add: () => void }
const round = (n: number, k = 1) => Math.round(n * 10 ** k) / 10 ** k;

export function Panel(p: Props) {
  if (p.tool === "paint") return <Paint {...p} />;
  if (p.several) return <Several {...p} />;
  if (!p.one) return <Everything {...p} />;
  if (p.tool === "turn") return <Turn {...p} one={p.one} />;
  if (p.tool === "size") return <Size {...p} one={p.one} />;
  if (p.tool === "lay") return <Lay {...p} one={p.one} />;
  if (p.tool === "cut") return <CutIt {...p} one={p.one} />;
  return <One {...p} one={p.one} />;
}

/** A number to type. It takes effect when you leave it or press Enter. */
function Num({ label, unit, value, digits = 1, set, min = -9999, max = 9999 }: { label: string; unit?: string; value: number; digits?: number; set: (n: number) => void; min?: number; max?: number }) {
  const id = useId(), [text, setText] = useState<string>();
  const done = () => { const n = Number(text?.replace(",", ".")); if (text?.trim() && Number.isFinite(n) && n !== round(value, digits)) set(Math.min(max, Math.max(min, n))); setText(undefined); };
  return <label className="num" htmlFor={id}><span>{label}</span><input id={id} type="text" inputMode="decimal" value={text ?? String(round(value, digits))} onFocus={(e) => e.target.select()} onChange={(e) => setText(e.target.value)} onBlur={done}
    onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") { e.stopPropagation(); setText(undefined); } }} />{unit && <i>{unit}</i>}</label>;
}
const Act = ({ icon, children, ...p }: { icon: ReactNode; children: string; busy?: boolean; disabled?: boolean; danger?: boolean; pressed?: boolean; onClick: () => void }) => (
  <button type="button" className={p.danger ? "act bad" : "act"} disabled={p.disabled || p.busy} aria-pressed={p.pressed} onClick={p.onClick}>{icon}<span>{children}</span></button>);

function Everything({ hold, pick, add, loaded, choose }: Props) {
  const { plate, run, busy } = hold, go = useNavigate();
  const drop = useAction(async () => { await api("/api/plates/delete", { id: plate.id }); await go({ to: "/plate/$id", params: { id: plate.plates!.find((p) => p.id !== plate.id)!.id }, replace: true }); });
  return <>
    <div className="acts">
      <Act icon={<Plus size={20} aria-hidden />} onClick={add}>Add</Act>
      <Act icon={<GridNine size={20} aria-hidden />} busy={busy} disabled={!plate.objects.length} onClick={() => void run({ do: "arrange", more_plates: true })}>Arrange</Act>
      <Act icon={<StackPlus size={20} aria-hidden />} busy={busy} onClick={() => void run({ do: "plate" }).then((p) => { const last = p?.plates?.at(-1); if (last) void go({ to: "/plate/$id", params: { id: last.id } }); })}>New plate</Act>
      {!plate.objects.length && (plate.plates?.length ?? 0) > 1 && <Act icon={<Trash size={20} aria-hidden />} danger busy={drop.busy} onClick={() => void drop.run()}>Remove plate</Act>}
      {plate.objects.length > 1 && <Act icon={<SelectionPlus size={20} aria-hidden />} onClick={() => choose([], true)}>Pick several</Act>}
    </div>
    <ul className="things" aria-label="On the plate">{plate.objects.map((o) => <li key={o.id}><button type="button" onClick={() => pick(o.id)}><span className="dots" aria-hidden>{[...new Set(o.parts.map((q) => q.color))].slice(0, 4).map((c) => <i key={c} className="swatch" style={{ background: plate.colors[c - 1]?.color }} />)}</span><b>{o.name}</b><small>{dims(o).map((n) => Math.round(n)).join(" x ")}</small></button></li>)}</ul>
    {plate.objects.length > 0 && <Colors hold={hold} loaded={loaded} />}
  </>;
}

/** Print a color with another filament, everywhere on the plate. */
function Colors({ hold: { plate, change }, loaded }: { hold: Hold; loaded: Slot[] }) {
  const [at, setAt] = useState<number>();
  return <><h2 className="small">Colors</h2><div className="palette">{plate.colors.map((c, i) => <Swatch key={i} c={c} onClick={() => setAt(i)} />)}</div>
    {at !== undefined && <Sheet title="Print this color with" onClose={() => setAt(undefined)}><Choose now={plate.colors[at]} loaded={loaded} done={(c) => { change((p) => ({ ...p, colors: p.colors.map((x, i) => (i === at ? c : x)) })); setAt(undefined); }} /></Sheet>}</>;
}
const ofSlot = (s: Slot): PlateColor => ({ color: (s.color ?? "#888888").slice(0, 7).toLowerCase(), material: s.material?.toUpperCase() ?? "PLA", filament: s.filament ?? s.name ?? null, slot: [s.unit, s.slot], label: s.label });
function Choose({ now, loaded, done }: { now: PlateColor; loaded: Slot[]; done: (c: PlateColor) => void }) {
  const [own, setOwn] = useState(now.color);
  return <div className="stack">
    {loaded.map((s) => <button key={`${s.unit}-${s.slot}`} type="button" className="found" onClick={() => done(ofSlot(s))}><i className="swatch" style={{ background: s.color ?? undefined }} /><span><b>{s.filament ?? s.name ?? s.material}</b><small>{s.label}</small></span></button>)}
    <div className="row"><input type="color" aria-label="Another color" value={own} onChange={(e) => setOwn(e.target.value)} /><Button onClick={() => done({ ...now, color: own, slot: null, filament: null, label: null })}>Use another color</Button></div>
  </div>;
}
const Swatch = ({ c, on, onClick }: { c: PlateColor; on?: boolean; onClick: () => void }) => {
  const name = [c.filament ?? c.material, c.label].filter(Boolean).join(", ") + ` ${c.color}`;
  return <button type="button" className="pot" aria-pressed={on} aria-label={name} title={name} onClick={onClick}><i style={{ background: c.color }} />{c.slot ? <small>{c.label?.replace(/^Slot /, "") ?? ""}</small> : null}</button>;
};

/** Settings that only hold for these models. */
const HEIGHTS = [["even", "Even"], ["smooth", "Smoother slopes"], ["quick", "Quicker walls"], ["both", "Both"]] as const;
function Own({ hold: { plate, edit }, all, onClose }: { hold: Hold; all: Thing[]; onClose: () => void }) {
  const c = plate.colors[(all[0].parts[0]?.color ?? 1) - 1], ids = new Set(all.map((o) => o.id));
  return <Sheet wide title={all.length > 1 ? `Settings for ${all.length} models` : `Settings for ${all[0].name}`} onClose={onClose}>
    <div className="choices small" role="group" aria-label="Layer heights"><b>Layer heights</b><div>{HEIGHTS.map(([k, l]) => <label key={k}><input type="radio" name="layers" checked={(all[0].layers ?? "even") === k} onChange={() => edit((o) => (ids.has(o.id) ? { ...o, layers: k === "even" ? undefined : k } : o))} /><span>{l}</span></label>)}</div></div>
    <Inside each setup={{ printer: plate.printer.model, material: c?.material ?? "PLA", goal: "everyday", brand: c?.filament ?? null }} changes={{ ...none, process: all[0].settings ?? {} }}
      onChange={({ process }) => edit((o) => (ids.has(o.id) ? { ...o, settings: process } : o))} /></Sheet>;
}
const Settings = ({ hold, all }: { hold: Hold; all: Thing[] }) => {
  const [open, setOpen] = useState(false), n = Object.keys(all[0]?.settings ?? {}).length + (all[0]?.layers ? 1 : 0);
  return <><Act icon={<SlidersHorizontal size={20} aria-hidden />} disabled={!all.length} pressed={n > 0} onClick={() => setOpen(true)}>{n ? `${n} changed` : "Settings"}</Act>{open && <Own hold={hold} all={all} onClose={() => setOpen(false)} />}</>;
};

/** Several models at once. Tapping one adds it or takes it out. */
function Several({ hold, chosen: all, choose, copy, pick }: Props) {
  const { edit, change, run, busy, plate } = hold, ids = new Set(all.map((o) => o.id)), few = all.length < 2;
  const line = (k: 0 | 1) => { const mid = all.reduce((n, o) => n + o.at[k], 0) / all.length; edit((o) => (ids.has(o.id) && !o.locked ? { ...o, at: k ? [o.at[0], mid] : [mid, o.at[1]] } : o)); };
  const locked = all.length > 0 && all.every((o) => o.locked);
  return <>
    <div className="who"><b role="status">{all.length} picked</b><span className="row"><Button kind="quiet" icon={<Checks size={20} aria-hidden />} onClick={() => choose(plate.objects.map((o) => o.id), true)}>All</Button><Button onClick={() => choose([], false)}>Done</Button></span></div>
    <div className="acts">
      <Act icon={<Copy size={20} aria-hidden />} busy={busy} disabled={!all.length} onClick={() => copy(all)}>Copy</Act>
      <Settings hold={hold} all={all} />
      <Send hold={hold} ids={[...ids]} done={() => choose([], false)} />
      <Act icon={<AlignCenterVertical size={20} aria-hidden />} disabled={few} onClick={() => line(0)}>In a column</Act>
      <Act icon={<AlignCenterHorizontal size={20} aria-hidden />} disabled={few} onClick={() => line(1)}>In a row</Act>
      <Act icon={<PuzzlePiece size={20} aria-hidden />} busy={busy} disabled={few} onClick={() => void run({ do: "join", objects: [...ids] }).then((p) => { if (p) choose([], false); })}>Join</Act>
      <Act icon={locked ? <LockSimple size={20} aria-hidden /> : <LockSimpleOpen size={20} aria-hidden />} pressed={locked} disabled={!all.length} onClick={() => edit((o) => (ids.has(o.id) ? { ...o, locked: !locked } : o))}>Lock</Act>
      <Act icon={<Trash size={20} aria-hidden />} danger disabled={!all.length} onClick={() => { change((p) => ({ ...p, objects: p.objects.filter((o) => !ids.has(o.id)) })); choose([], false); }}>Remove</Act>
    </div>
    <ul className="things" aria-label="On the plate">{plate.objects.map((o) => <li key={o.id}><button type="button" aria-pressed={ids.has(o.id)} onClick={() => pick(o.id)}><b>{o.name}</b><small>{dims(o).map((n) => Math.round(n)).join(" x ")}</small></button></li>)}</ul>
  </>;
}

/** To another plate of the same thing. */
function Send({ hold: { plate, run, busy, error }, ids, done }: { hold: Hold; ids: string[]; done: () => void }) {
  const [open, setOpen] = useState(false), others = plate.plates?.filter((p) => p.id !== plate.id) ?? [];
  const go = (to: number | "new") => void run({ do: "send", objects: ids, to }).then((p) => { if (p) { setOpen(false); done(); } });
  return <><Act icon={<StackPlus size={20} aria-hidden />} disabled={!ids.length} onClick={() => setOpen(true)}>To plate</Act>
    {open && <Sheet title="Move to" onClose={() => setOpen(false)}><div className="stack">
      {others.map((p) => <button key={p.id} type="button" className="found" disabled={busy} onClick={() => go(p.number)}><GridNine size={24} aria-hidden /><span><b>Plate {p.number}</b><small>{p.models} {p.models === 1 ? "model" : "models"}</small></span></button>)}
      <button type="button" className="found" disabled={busy} onClick={() => go("new")}><Plus size={24} aria-hidden /><span><b>A new plate</b></span></button><ErrorNote>{error}</ErrorNote></div></Sheet>}</>;
}

function One({ hold, one: o, pick, choose }: Props & { one: Thing }) {
  const { edit, run, change, busy } = hold, me = o.id;
  const set = (f: (x: Thing) => Thing) => edit((x) => (x.id === me ? f(x) : x));
  const [naming, setNaming] = useState(false);
  return <>
    <div className="who">{naming ? <input type="text" autoFocus defaultValue={o.name} maxLength={60} aria-label="Name" onBlur={(e) => { const name = e.target.value.trim(); if (name) set((x) => ({ ...x, name })); setNaming(false); }} onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }} />
      : <button type="button" onClick={() => setNaming(true)} title="Rename"><b>{o.name}</b><PencilSimple size={16} aria-hidden /></button>}<small>{dims(o).map((n) => round(n)).join(" x ")} mm</small></div>
    <div className="nums"><Num label="X" unit="mm" value={o.at[0]} set={(n) => set((x) => ({ ...x, at: [n, x.at[1]] }))} /><Num label="Y" unit="mm" value={o.at[1]} set={(n) => set((x) => ({ ...x, at: [x.at[0], n] }))} /></div>
    <div className="acts">
      <Act icon={<Copy size={20} aria-hidden />} busy={busy} onClick={() => void run({ do: "copy", object: me })}>Copy</Act>
      <Act icon={<CirclesThreePlus size={20} aria-hidden />} busy={busy} onClick={() => void run({ do: "fill", object: me })}>Fill plate</Act>
      <Act icon={<FlipHorizontal size={20} aria-hidden />} busy={busy} onClick={() => void run({ do: "mirror", object: me, axis: "x" })}>Mirror</Act>
      <Act icon={<PuzzlePiece size={20} aria-hidden />} busy={busy} onClick={() => void run({ do: "split", object: me })}>Split</Act>
      <Act icon={o.locked ? <LockSimple size={20} aria-hidden /> : <LockSimpleOpen size={20} aria-hidden />} pressed={!!o.locked} onClick={() => set((x) => ({ ...x, locked: !x.locked }))}>Lock</Act>
      <Settings hold={hold} all={[o]} />
      <Send hold={hold} ids={[me]} done={() => pick(null)} />
      {hold.plate.objects.length > 1 && <Act icon={<SelectionPlus size={20} aria-hidden />} onClick={() => choose([me], true)}>Pick more</Act>}
      <Act icon={<Trash size={20} aria-hidden />} danger onClick={() => { change((p) => ({ ...p, objects: p.objects.filter((x) => x.id !== me) })); pick(null); }}>Remove</Act>
    </div>
  </>;
}

function Turn({ hold: { edit }, one: o }: Props & { one: Thing }) {
  const by = (k: number, deg: number) => edit((x) => { if (x.id !== o.id) return x; const way = [0, 0, 0]; way[k] = 1; return { ...x, turn: new Quaternion().setFromAxisAngle(new Vector3(...way), (deg * Math.PI) / 180).multiply(new Quaternion(...x.turn)).normalize().toArray() as Thing["turn"] }; });
  const [deg, setDeg] = useState(90);
  return <>
    <div className="choices small"><div>{[90, 45, 15, 1].map((d) => <label key={d}><input type="radio" name="step" checked={deg === d} onChange={() => setDeg(d)} /><span>{d}°</span></label>)}</div></div>
    <div className="turns">{["Forward or back", "Left or right", "Around"].map((l, k) => <div key={l}><span>{l}</span>
      <button type="button" className="btn" aria-label={`${l}, ${deg} degrees one way`} onClick={() => by(k, -deg)}><ArrowClockwise size={20} aria-hidden /></button>
      <button type="button" className="btn" aria-label={`${l}, ${deg} degrees the other way`} onClick={() => by(k, deg)}><ArrowCounterClockwise size={20} aria-hidden /></button></div>)}</div>
  </>;
}

function Size({ hold: { edit, plate }, one: o }: Props & { one: Thing }) {
  const [even, setEven] = useState(true), now = dims(o), axes = along(o), [shown, setShown] = useState<number>();
  const by = (f: [number, number, number]) => edit((x) => { if (x.id !== o.id) return x; const size = [...x.size] as Thing["size"]; axes.forEach((a, k) => { size[a] *= f[k]; }); return { ...x, size }; });
  const set = (k: number, mm: number) => { const f = Math.max(0.1, mm) / now[k]; by(even ? [f, f, f] : ([0, 1, 2].map((i) => (i === k ? f : 1)) as [number, number, number])); };
  const pct = round(Math.abs(o.size[0]) * 100, 0), most = Math.min(...plate.printer.bed.map((b, k) => b / now[k])) * pct;
  const all = (n: number) => { const f = n / (Math.abs(o.size[0]) * 100); by([f, f, f]); setShown(undefined); };
  return <>
    <div className="nums">{["Width", "Depth", "Height"].map((l, k) => <Num key={l} label={l} unit="mm" min={0.1} value={now[k]} set={(n) => set(k, n)} />)}</div>
    <div className="slide"><input type="range" aria-label="Size in percent" min={5} max={Math.max(200, Math.min(1000, Math.floor(most)))} value={shown ?? pct} onChange={(e) => setShown(+e.target.value)} onPointerUp={(e) => all(+e.currentTarget.value)} onKeyUp={(e) => all(+e.currentTarget.value)} /><Num label="Size" unit="%" digits={0} min={0.1} value={shown ?? pct} set={all} /></div>
    <Switch label="Keep its shape" checked={even} onChange={setEven} />
  </>;
}

function Lay({ hold: { run, busy }, one: o }: Props & { one: Thing }) {
  return <><p role="status">Tap the side that goes on the plate.</p><div className="acts"><Act icon={<MagicWand size={20} aria-hidden />} busy={busy} onClick={() => void run({ do: "lay", object: o.id, side: "best" })}>Best way up</Act></div></>;
}

const JOINTS = [["none", "Flat cut"], ["pegs", "Loose pegs"], ["snap", "Snap pins"], ["dovetail", "Dovetail"]];
const WAYS = { z: "Level", x: "Left to right", y: "Front to back" } as const;
function CutIt({ hold: { run, busy }, one: o, cut, setCut, pick }: Props & { one: Thing }) {
  const [joint, setJoint] = useState("none"), [keep, setKeep] = useState<"both" | "low" | "high">("both"), size = dims(o), key = o.id + o.turn + o.size;
  useEffect(() => { setCut({ axis: "z", at: round(dims(o)[2] / 2) }); return () => setCut(null); }, [key]);         // eslint-disable-line react-hooks/exhaustive-deps
  if (!cut) return null;
  const most = size["xyz".indexOf(cut.axis)], names = { z: ["bottom", "top"], x: ["left", "right"], y: ["front", "back"] }[cut.axis];
  return <>
    <div className="choices small"><div>{(Object.keys(WAYS) as Cut["axis"][]).map((a) => <label key={a}><input type="radio" name="way" checked={cut.axis === a} onChange={() => setCut({ axis: a, at: round(size["xyz".indexOf(a)] / 2) })} /><span>{WAYS[a]}</span></label>)}</div></div>
    <div className="slide"><input type="range" aria-label="Where to cut" min={0.2} max={round(most - 0.2, 2)} step={0.1} value={cut.at} onChange={(e) => setCut({ ...cut, at: +e.target.value })} /><Num label="At" unit="mm" value={cut.at} min={0.2} max={most - 0.2} set={(at) => setCut({ ...cut, at })} /></div>
    <div className="choices small"><div>{([["both", "Keep both"], ["low", `Only ${names[0]}`], ["high", `Only ${names[1]}`]] as const).map(([k, l]) => <label key={k}><input type="radio" name="keep" checked={keep === k} onChange={() => setKeep(k)} /><span>{l}</span></label>)}</div></div>
    {keep === "both" && <div className="choices small" role="group" aria-label="What holds the halves together"><div>{JOINTS.map(([k, l]) => <label key={k}><input type="radio" name="joint" checked={joint === k} onChange={() => setJoint(k)} /><span>{l}</span></label>)}</div></div>}
    <div><Button kind="main" icon={<Scissors size={20} aria-hidden />} busy={busy} onClick={() => void run({ do: "cut", object: o.id, axis: cut.axis, at: cut.at, keep, joint: keep === "both" ? joint : "none" }).then((p) => { if (p) pick(null); })}>Cut</Button></div>
  </>;
}

const BRUSHES: [Brush, string, ReactNode][] = [["brush", "Brush", <PaintBrushBroad key="b" size={20} aria-hidden />], ["fill", "Side", <PaintBucket key="f" size={20} aria-hidden />], ["layers", "Layers", <Stack key="l" size={20} aria-hidden />], ["part", "Part", <Cube key="p" size={20} aria-hidden />], ["gaps", "Gaps", <CirclesThree key="g" size={20} aria-hidden />]];
const LAYERS: [Layer, string][] = [["paint", "Colors"], ["supports", "Supports"], ["seam", "Seam"]];
const WHAT = { paint: "", supports: "Paint where supports must go, or never go.", seam: "The seam is the faint line where each layer starts." };
function Paint({ hold: { plate, change }, paint, setPaint, loaded }: Props) {
  const set = (p: Partial<PaintSet>) => setPaint({ ...paint, ...p });
  const more = loaded.map(ofSlot).filter((c) => !plate.colors.some((x) => x.slot?.join() === c.slot!.join() && x.color === c.color));
  const pour = (c: PlateColor) => { change((p) => ({ ...p, colors: [...p.colors, c] })); set({ color: plate.colors.length + 1 }); };
  const [adding, setAdding] = useState(false);
  return <>
    <div className="choices small"><div>{LAYERS.map(([l, name]) => <label key={l}><input type="radio" name="layer" checked={paint.layer === l} onChange={() => set({ layer: l })} /><span>{name}</span></label>)}</div></div>
    {paint.layer !== "paint" ? <div className="acts brushes" role="group" aria-label={WHAT[paint.layer]} title={WHAT[paint.layer]}>
      <Act icon={<i className="swatch" style={{ background: MARKED[1] }} />} pressed={paint.mark === 1} onClick={() => set({ mark: 1 })}>Here</Act>
      <Act icon={<Prohibit size={20} color={MARKED[2]} aria-hidden />} pressed={paint.mark === 2} onClick={() => set({ mark: 2 })}>Never here</Act>
      <Act icon={<Eraser size={20} aria-hidden />} pressed={paint.mark === 0} onClick={() => set({ mark: 0 })}>Erase</Act></div>
    : <div className="palette">
      {plate.colors.map((c, i) => <Swatch key={i} c={c} on={paint.color === i + 1} onClick={() => set({ color: i + 1 })} />)}
      {more.map((c) => <Swatch key={c.slot!.join()} c={c} onClick={() => pour(c)} />)}
      <button type="button" className="pot" aria-label="Another color" title="Another color" onClick={() => setAdding(true)}><i className="plus"><Plus size={18} aria-hidden /></i></button>
      <button type="button" className="pot" aria-pressed={paint.color === 0} aria-label="Take paint off" title="Take paint off" onClick={() => set({ color: 0 })}><i className="plus"><Eraser size={20} aria-hidden /></i></button>
    </div>}
    <div className="acts brushes">{BRUSHES.map(([b, l, icon]) => <Act key={b} icon={icon} pressed={paint.brush === b} onClick={() => set({ brush: b })}>{l}</Act>)}</div>
    {paint.brush === "brush" && <div className="slide"><input type="range" aria-label="Brush size" min={0.5} max={20} step={0.5} value={paint.radius} onChange={(e) => set({ radius: +e.target.value })} /><Num label="Brush" unit="mm" value={paint.radius * 2} min={0.4} max={100} set={(n) => set({ radius: n / 2 })} /></div>}
    {paint.brush === "brush" && <Switch label="Paint through" help="Also paints the other side and inside of thin walls, like a ball." checked={paint.through} onChange={(through) => set({ through })} />}
    {paint.brush === "fill" && <div className="slide"><input type="range" aria-label="Stop at corners sharper than" min={1} max={180} value={paint.degrees} onChange={(e) => set({ degrees: +e.target.value })} /><Num label="Corner" unit="°" digits={0} min={1} max={180} value={paint.degrees} set={(degrees) => set({ degrees })} /></div>}
    {paint.brush === "layers" && <Heights />}
    {paint.brush === "gaps" && <><div className="slide"><input type="range" aria-label="Spots smaller than" min={0.5} max={50} step={0.5} value={paint.gap ?? 4} onChange={(e) => set({ gap: +e.target.value })} /><Num label="Up to" unit="mm²" value={paint.gap ?? 4} min={0.1} max={1000} set={(gap) => set({ gap })} /></div><p className="soft">Tap a model. Small spots take the color around them.</p></>}
    {adding && <Sheet title="Another color" onClose={() => setAdding(false)}><Choose now={{ ...(plate.colors[0] ?? { material: "PLA" }), color: "#2a9d8f", slot: null, filament: null }} loaded={[]} done={(c) => { pour(c); setAdding(false); }} /></Sheet>}
  </>;
}
/** The heights under the finger, while it draws. */
function Heights() {
  const [at, setAt] = useState<[number, number]>();
  useEffect(() => { const el = document.querySelector(".plate-stage"), f = (e: Event) => { const d = (e as CustomEvent).detail; if (d) setAt(d); }; el?.addEventListener("layers", f); return () => el?.removeEventListener("layers", f); }, []);
  return <p className="soft" role="status">{at ? `${at[0].toFixed(1)} to ${at[1].toFixed(1)} mm` : "Drag up or down on a model."}</p>;
}
