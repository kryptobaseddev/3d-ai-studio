import { ArrowsOutLineVertical, ArrowLeft, ArrowUUpLeft, ArrowUUpRight, ArrowsClockwise, ArrowsOutCardinal, BoundingBox, CornersOut, CubeTransparent, Eye, PaintBrush, Printer, Resize, Ruler, Scissors, SquareHalfBottom, TextT } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useMemo, useState, type ReactNode } from "react";
import { z } from "zod";
import { call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { useWork, work } from "../../lib/work";
import { home, jobs, Uploaded, type Changes } from "../../lib/schemas";
import { Button, ErrorNote, Options, Page, Sheet, Skeleton } from "../../ui";
import { canOrca, SliceWith } from "../prints/SliceWith";
import { useLive } from "../printers/live";
import { Tune } from "../prints/Tune";
import { AddSheet } from "./Add";
import { Panel } from "./Panel";
import { clashes, dims, shape, tower } from "./shapes";
import { usePlate, type Hold } from "./state";
import { Plate, type Cut, type PaintSet, type Thing, type Tool } from "./types";
import type { V3 } from "./Stage";
import "./plate.css";

const Stage = lazy(() => import("./Stage"));
const TOOLS: { id: Tool; name: string; key: string; icon: ReactNode }[] = [
  { id: "move", name: "Move", key: "m", icon: <ArrowsOutCardinal size={22} aria-hidden /> }, { id: "turn", name: "Turn", key: "r", icon: <ArrowsClockwise size={22} aria-hidden /> },
  { id: "size", name: "Size", key: "s", icon: <Resize size={22} aria-hidden /> }, { id: "lay", name: "Lay flat", key: "f", icon: <SquareHalfBottom size={22} aria-hidden /> },
  { id: "cut", name: "Cut", key: "c", icon: <Scissors size={22} aria-hidden /> }, { id: "paint", name: "Paint", key: "n", icon: <PaintBrush size={22} aria-hidden /> }];

export function PlatePage({ id }: { id: string }) {
  const { data, error } = useQuery({ queryKey: ["/api/plates/one", id], queryFn: async () => {
    const p = await call(Plate, `/api/plates/one?id=${encodeURIComponent(id)}`);
    await Promise.all(p.objects.flatMap((o) => o.parts.map((q) => shape(q.shape))));
    return p;
  }, gcTime: 0, staleTime: Infinity, refetchOnWindowFocus: false });
  if (!data) return <Page title="Plate">{error ? <><ErrorNote>{error.message}</ErrorNote><p><Link to="/plate">All plates</Link></p></> : <Skeleton rows={1} height={420} />}</Page>;
  return <Editor key={id} first={data} />;
}

function Editor({ first }: { first: Plate }) {
  const base = usePlate(first), { plate } = base, navigate = useNavigate();
  const [tool, setTool] = useWork<Tool>(`plate-tool:${first.id}`, () => "move", 1);
  const [picks, show] = useState<string[]>(() => { const was = work.read<string>(`plate-pick:${first.id}`), o = first.objects.find((o) => o.id === was || first.objects.length === 1); return o ? [o.id] : []; });
  const [several, setSeveral] = useState(false);
  const pick = (id: string | null, more = several) => {
    if (!id && several) return;                    // a tap beside the models doesn't undo a long choice
    const next = !id ? [] : !more ? [id] : picks.includes(id) ? picks.filter((x) => x !== id) : [...picks, id];
    show(next); if (next.length === 1) work.save(`plate-pick:${first.id}`, next[0], 1); else work.drop(`plate-pick:${first.id}`);
  };
  const choose = (ids: string[], on: boolean) => { show(ids); setSeveral(on); };
  const [paint, setPaint] = useWork<PaintSet>(`plate-brush:${first.id}`, () => ({ brush: "brush", color: Math.min(2, first.colors.length), radius: 3, degrees: 30, through: false, layer: "paint", mark: 1 }), 1);
  const [cut, setCut] = useState<Cut | null>(null), [look, setLook] = useState<{ to: "all" | "plate" | "top"; n: number }>({ to: "all", n: 0 });
  const [sheet, setSheet] = useState<"add" | "print">();
  const { live } = useLive(plate.printer.name ?? undefined);
  const loaded = (live?.filaments ?? []).filter((s) => s.loaded && s.color);
  const chosen = plate.objects.filter((o) => picks.includes(o.id)), one = chosen.length === 1 && !several ? chosen[0] : undefined;
  const [inside, setInside] = useState<number | null>(null), [apart, setApart] = useState(0), [ruler, setRuler] = useState<V3[] | null>(null);
  const tall = Math.max(1, ...plate.objects.map((o) => dims(o)[2]));
  const far = ruler?.length === 2 ? Math.hypot(...ruler[0].map((n, k) => n - ruler[1][k])) : null;
  const [tip, setTip] = useState(false), [full, setFull] = useState(false);
  const [bad, setBad] = useState(new Set<string>()), [ready, setReady] = useState(0);
  useEffect(() => { void Promise.all(plate.objects.flatMap((o) => o.parts.map((q) => shape(q.shape)))).then(() => setReady((n) => n + 1), () => {}); }, [plate.objects]);
  useEffect(() => { const t = setTimeout(() => { setBad(clashes(plate)); setFull(tower(plate) === null); }, 120); return () => clearTimeout(t); }, [plate.objects, ready]);         // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (paint.color > plate.colors.length) setPaint({ ...paint, color: Math.min(1, plate.colors.length) }); }, [plate.colors.length, paint]);
  useEffect(() => { if (!tip) return; const t = setTimeout(() => setTip(false), 6000); return () => clearTimeout(t); }, [tip]);
  const turn = (to: "all" | "plate" | "top") => setLook((l) => ({ to, n: l.n + 1 }));
  const run: Hold["run"] = async (...ops) => {
    const p = await base.run(...ops), did = ops.map((o) => o.do as string);
    if (p && did.some((d) => ["add", "copy", "fill", "arrange", "cut", "split"].includes(d))) turn("all");
    if (p && did.includes("cut")) setTool("move");
    return p;
  };
  const hold: Hold = { ...base, run };
  const write = useAction(async () => {
    if (!one) return;
    await hold.save();
    sessionStorage.setItem("plate-away", plate.id);
    const { upload } = await call(Uploaded, "/api/plates/upload", { id: plate.id, object: one.id });
    location.assign(`/add?from=${encodeURIComponent(`file:${upload}`)}&back=${encodeURIComponent(`plate:${plate.id}:${one.id}`)}`);
  });
  const gone = () => { const out = new Set(chosen.filter((o) => !o.locked).map((o) => o.id)); if (out.size) { hold.change((p) => ({ ...p, objects: p.objects.filter((o) => !out.has(o.id)) })); choose([], false); } };
  const copy = (all: Thing[]) => void run(...all.map((o) => ({ do: "copy", object: o.id })));
  const keys = (e: KeyboardEvent) => {
    if (e.defaultPrevented || (e.target as Element).closest?.("input:not([type=range],[type=radio],[type=checkbox]), textarea, dialog, .dock, select")) return;
    const k = e.key.toLowerCase(), mod = e.ctrlKey || e.metaKey;
    const act = mod && k === "z" ? (e.shiftKey ? hold.redo : hold.undo) : mod && k === "y" ? hold.redo : mod && k === "d" && chosen.length ? () => copy(chosen) : mod && k === "a" ? () => choose(plate.objects.map((o) => o.id), plate.objects.length > 1)
      : mod || e.altKey ? undefined : k === "delete" || k === "backspace" ? gone : k === "escape" ? () => (ruler ? setRuler(null) : tool === "move" ? choose([], false) : setTool("move")) : k === "a" ? () => void run({ do: "arrange" })
      : tool === "paint" && /^[0-9]$/.test(k) && +k <= (paint.layer === "paint" ? plate.colors.length : 2) ? () => setPaint({ ...paint, [paint.layer === "paint" ? "color" : "mark"]: +k })
      : k.startsWith("arrow") && chosen.length && tool === "move" && !(e.target as Element).closest?.("input") ? () => { const d = e.shiftKey ? 10 : 1, [x, y] = { arrowleft: [-d, 0], arrowright: [d, 0], arrowup: [0, d], arrowdown: [0, -d] }[k]!; hold.edit((o) => (picks.includes(o.id) && !o.locked ? { ...o, at: [o.at[0] + x, o.at[1] + y] } : o)); }
      : TOOLS.some((t) => t.key === k) ? () => setTool(TOOLS.find((t) => t.key === k)!.id) : undefined;
    if (act) { e.preventDefault(); act(); }
  };
  useEffect(() => { addEventListener("keydown", keys); return () => removeEventListener("keydown", keys); });
  const wrong = [...bad].map((i) => plate.objects.find((o) => o.id === i)?.name).filter(Boolean);

  return (
    <div className="plate-page">
      <header>
        <Link className="btn quiet" to={plate.job ? "/prints/$job" : "/plate"} params={{ job: plate.job ?? "" }} aria-label="Back"><ArrowLeft size={22} aria-hidden /></Link>
        <div><h1>{plate.name}</h1><small>{plate.printer.name ?? plate.printer.model}</small></div>
        <button type="button" className="btn quiet" aria-label="Undo" title="Undo" disabled={!hold.undo || hold.busy} onClick={hold.undo}><ArrowUUpLeft size={22} aria-hidden /></button>
        <button type="button" className="btn quiet" aria-label="Redo" title="Redo" disabled={!hold.redo || hold.busy} onClick={hold.redo}><ArrowUUpRight size={22} aria-hidden /></button>
        <Button kind="main" icon={<Printer size={20} aria-hidden />} disabled={!plate.objects.length} onClick={() => setSheet("print")}>Print</Button>
      </header>
      <div className="plate-view">
        <Suspense fallback={<div className="plate-stage" />}><Stage plate={plate} tool={tool} picks={picks} inside={inside} apart={tool === "move" ? apart : 0} ruler={ruler} measure={(at) => setRuler((r) => (r?.length === 1 ? [...r, at] : [at]))} paint={paint} cut={cut} bad={bad} pick={pick} ask={() => setTip(true)} edit={hold.edit} look={look} /></Suspense>
        {(plate.plates?.length ?? 0) > 1 && <nav className="pages" aria-label="Plates">{plate.plates!.map((p) => <Link key={p.id} to="/plate/$id" params={{ id: p.id }} replace aria-current={p.id === plate.id ? "page" : undefined} aria-label={`Plate ${p.number}`} title={`Plate ${p.number}`}>{p.number}</Link>)}</nav>}
        <div className="views"><button type="button" aria-label="Show the models" title="Show the models" onClick={() => turn("all")}><CornersOut size={20} aria-hidden /></button><button type="button" aria-label="Show the whole plate" title="Show the whole plate" onClick={() => turn("plate")}><BoundingBox size={20} aria-hidden /></button><button type="button" aria-label="Look from above" title="Look from above" onClick={() => turn("top")}><Eye size={20} aria-hidden /></button>
          <button type="button" aria-label="See inside" title="See inside" aria-pressed={inside !== null} onClick={() => { setApart(0); setInside(inside === null ? tall / 2 : null); }}><CubeTransparent size={20} aria-hidden /></button>{plate.objects.some((o) => o.parts.length > 1) && <button type="button" aria-label="Take the parts apart" title="Take the parts apart" aria-pressed={apart > 0 && tool === "move"} onClick={() => { setInside(null); setTool("move"); setApart(apart > 0 && tool === "move" ? 0 : 0.5); }}><ArrowsOutLineVertical size={20} aria-hidden /></button>}<button type="button" aria-label="Measure" title="Measure" aria-pressed={!!ruler} onClick={() => setRuler(ruler ? null : [])}><Ruler size={20} aria-hidden /></button></div>
        {inside !== null && <input className="plate-inside" type="range" aria-label="Show up to this height" min={0} max={tall} step={0.1} value={Math.min(inside, tall)} onChange={(e) => setInside(+e.target.value)} />}
        {apart > 0 && tool === "move" && <input className="plate-inside" type="range" aria-label="How far apart" min={0.05} max={1} step={0.05} value={apart} onChange={(e) => setApart(+e.target.value)} />}
        {ruler && <p className="plate-note plain" role="status">{far !== null ? <><b>{far.toFixed(1)} mm</b> ({ruler[0].map((n, k) => Math.abs(n - ruler[1][k]).toFixed(1)).join(" x ")})</> : ruler.length ? "Tap the second point" : "Tap two points on a model"}</p>}
        {tip && !ruler && <p className="plate-note plain" role="status">The printer builds this tower to keep the colors clean</p>}
        {!tip && !ruler && (wrong.length > 0 || full || hold.error || write.error) && <p className="plate-note" role="status">{hold.error ?? write.error ?? (wrong.length === 0 ? "No room for the tower that keeps colors clean" : wrong.length === 1 ? `${wrong[0]} doesn't fit there` : `${wrong.slice(0, 2).join(" and ")} are in each other's way`)}</p>}
      </div>
      <nav className="plate-tools" aria-label="Tools">{TOOLS.map((t) => <button key={t.id} type="button" aria-pressed={tool === t.id} title={`${t.name} (${t.key.toUpperCase()})`} onClick={() => setTool(t.id)}>{t.icon}<span>{t.name}</span></button>)}
        <button type="button" disabled={!one || write.busy} title="Text or image" onClick={() => void write.run()}><TextT size={22} aria-hidden /><span>Text</span></button></nav>
      <section className="plate-panel" aria-label={TOOLS.find((t) => t.id === tool)!.name}><Panel hold={hold} one={one} chosen={chosen} several={several || chosen.length > 1} choose={choose} copy={copy} tool={tool} pick={pick} paint={paint} setPaint={setPaint} cut={cut} setCut={setCut} loaded={loaded} add={() => setSheet("add")} /></section>
      {sheet === "add" && <AddSheet onClose={() => setSheet(undefined)} add={async (source) => { const p = await run({ do: "add", source }); if (p) { setSheet(undefined); pick(p.objects.at(-1)!.id); } }} busy={hold.busy} error={hold.error} />}
      {sheet === "print" && <Ready hold={hold} onClose={() => setSheet(undefined)} wrong={wrong.length > 0 ? "Some models overlap or hang over the edge. Move them first, or use Arrange." : full ? "Leave a free spot of about 4 x 4 cm for the tower that keeps the colors clean." : null} done={(job) => void navigate({ to: "/prints/$job", params: { job } })} />}
    </div>
  );
}

const blank = { process: {}, filament: {}, fins: {} };
function Ready({ hold, onClose, done, wrong }: { hold: Hold; onClose: () => void; done: (job: string) => void; wrong: string | null }) {
  const { data } = useQuery(home), qc = useQueryClient(), was = useQuery({ ...jobs, enabled: !!hold.plate.job }).data?.jobs.find((j) => j.job === hold.plate.job);
  const [own, setGoal] = useState<string>(), goal = own ?? was?.goal ?? "everyday", [new_, setChanges] = useState<Changes>(), changes = new_ ?? was?.changes ?? blank, [by, setBy] = useState("bambustudio"), main = hold.plate.colors[(hold.plate.objects[0]?.parts[0]?.color ?? 1) - 1];
  const make = useAction(async () => { await hold.save(); const { job } = await call(z.object({ job: z.string() }), "/api/plates/ready", { id: hold.plate.id, goal, changes, slicer: canOrca(data?.slicer, hold.plate.printer.model) ? by : "bambustudio" }); await qc.invalidateQueries({ queryKey: jobs.queryKey }); done(job); });
  const goals = useMemo(() => Object.entries(data?.goals ?? {}).map(([value, g]) => ({ value, ...g })), [data]);
  return <Sheet title="Get it ready" onClose={onClose} foot={<Button kind="main" busy={make.busy} disabled={!!wrong} onClick={() => void make.run()}>{make.busy ? "Getting it ready" : "Get it ready"}</Button>}>
    <div className="stack"><ErrorNote>{wrong}</ErrorNote>
      <Options tight label="What matters most?" value={goal} onChange={setGoal} options={goals} />
      <Tune setup={{ printer: hold.plate.printer.model, material: main?.material ?? "PLA", goal, brand: main?.filament ?? null }} changes={changes} onChange={(c, from) => { setChanges(c); if (from) setGoal(from.goal); }} />
      <SliceWith has={data?.slicer} printer={hold.plate.printer.model} value={by} onChange={setBy} /><ErrorNote>{make.error}</ErrorNote></div>
  </Sheet>;
}
