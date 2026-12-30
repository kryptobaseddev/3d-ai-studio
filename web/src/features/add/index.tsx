import { ArrowCounterClockwise, CopySimple, Cube, Image as Photo, TextT, Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ComponentProps, type KeyboardEvent } from "react";
import { z } from "zod";
import { call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { work } from "../../lib/work";
import { jobs, Uploaded } from "../../lib/schemas";
import { ModelInput, sendModel } from "../../lib/upload";
import { Button, Empty, ErrorNote, Page, Skeleton } from "../../ui";
import { ModelPage } from "../../ui/ModelPage";
import { ScrollRow } from "../../ui/ScrollRow";
import { Controls, useLiveWork } from "../tools/Controls";
import { catalogQuery, type Param } from "../tools/catalog";
import { frame, plain, shapes, type Item, type P3 } from "./shape";
import type { Drawn, StageHandle } from "./Stage";
import "../tools/tools.css";
import "./add.css";

const Stage = lazy(() => import("./Stage"));
const Start = z.object({ base: z.string(), name: z.string(), color: z.string(), size_mm: z.array(z.number()), notes: z.array(z.string()), items: z.array(z.record(z.string(), z.unknown())) });
const Done = z.object({ upload: z.string(), made: z.string().optional(), job: z.string().optional(), warnings: z.array(z.string()) });
type Start = z.infer<typeof Start>;
const PICTURES = ".png,.jpg,.jpeg,.webp,.bmp,.svg";
const icon = { size: 20, "aria-hidden": true } as const;
let n = 0;
const newId = () => `i${++n}`;

/** Words and pictures on a finished model. `from` is print:JOB, design:NAME or file:UPLOAD.
 * With `back`, plate:ID:OBJECT, Done goes to /plate?at=ID:OBJECT&upload=FILE&made=RESULT instead of remaking a print. */
export function Add({ from, back }: { from?: string; back?: string }) {
  const { data, error } = useQuery({ queryKey: ["/api/add/open", from], enabled: !!from, staleTime: Infinity, gcTime: 0, refetchOnWindowFocus: false, retry: false, queryFn: () => call(Start, "/api/add/open", { from }) });
  if (!from) return <Pick />;
  if (!data) return <Page title="Add text or an image">{error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />}</Page>;
  return <Editor from={from} start={data} plate={back?.slice(6)} />;
}

function Pick() {
  const navigate = useNavigate();
  const up = useAction(async (f: File | undefined) => { if (f) await navigate({ to: "/add", search: { from: `file:${await sendModel(f)}` } }); });
  return <Page title="Add text or an image"><Empty icon={<Cube />} title="Which model?" action={
    <label className="btn main">{up.busy ? "Opening it" : "Choose a file"}<ModelInput run={up.run} disabled={up.busy} /></label>} />
    <ErrorNote>{up.error}</ErrorNote></Page>;
}

const STYLE: Param = { name: "style", type: "choice", label: "Style", choices: [{ value: "raised", label: "Raised" }, { value: "cut", label: "Cut in" }] } as Param;
const num = (name: string, label: string, min: number, max: number, unit: string, step: number) => ({ name, type: "number", label, min, max, unit, step }) as Param;

function Editor({ from, start, plate }: { from: string; start: Start; plate?: string }) {
  const navigate = useNavigate();
  const qc = useQueryClient();
  const big = Math.max(...start.size_mm);
  const { data: base, error: lost } = useQuery({ queryKey: ["/api/add/model", start.base], staleTime: Infinity, gcTime: 0, retry: false, queryFn: async ({ signal }) => (await shapes(`/api/add/model?base=${start.base}`, undefined, signal)).shapes.model });
  const fonts = useQuery(catalogQuery).data?.tools.find((t) => t.id === "add_text")?.params.find((p) => p.name === "font");
  // what was not finished last time, as long as the model still has on it what it had then
  const key = `add:${from}:${plate ?? ""}`, on = JSON.stringify(start.items);
  const [first] = useState(() => { const own = (l: unknown[]) => l.map((x) => ({ ...(x as object), id: newId() }) as Item), was = work.read<{ on: string; items: Item[] }>(key); return { usual: own(start.items), was: was?.on === on ? own(was.items) : null }; });
  const [items, setItems] = useState<Item[]>(first.was ?? first.usual);
  const [picked, setPicked] = useState<string | undefined>(() => items[0]?.id);
  const [drawn, setDrawn] = useState<Drawn>();
  const past = useRef<{ items: Item[]; why: string; t: number }[]>(first.was ? [{ items: first.usual, why: "", t: 0 }] : []);
  const stage = useRef<StageHandle>(null);
  const words = useRef<HTMLDivElement>(null);
  const live = useLiveWork(async ({ items, moving }: { items: Item[]; moving: boolean }) => {
    const seen = await shapes("/api/add/look", { base: start.base, items: plain(items), moving });
    setDrawn((old) => { if (old) for (const g of Object.values(old.seen.shapes)) g.dispose(); return { seen, items }; });
  });
  useEffect(() => { if (items.length) live.push({ items, moving: false }, 0); }, []);       // eslint-disable-line react-hooks/exhaustive-deps

  const put = (next: Item[], moving = false, wait = 30) => { setItems(next); work.save(key, { on, items: next }); live.push({ items: next, moving }, moving ? 0 : wait); };
  /** Remember how it was, once for each run of the same change. */
  const note = (why: string) => {
    const t = Date.now(), last = past.current.at(-1);
    if (last?.why === why && t - last.t < 900) last.t = t;
    else past.current = [...past.current.slice(-49), { items, why, t }];
  };
  const change = (id: string, c: Partial<Item>, done = true, why = "place") => { note(why + id); put(items.map((x) => (x.id === id ? { ...x, ...c } : x)), !done); };
  const undo = () => { const was = past.current.pop(); if (!was) return; put(was.items); if (!was.items.some((x) => x.id === picked)) setPicked(was.items.at(-1)?.id); };
  const add = (x: Partial<Item>) => {
    const spot = stage.current?.middle(), id = newId();
    note("add" + id);
    put([...items, { id, size: 10, depth: 1, turn: 0, style: "raised", color: "#023047", ...(spot ?? { side: "front" }), ...x }]);
    setPicked(id);
    return id;
  };
  const addWords = () => { add({ text: "Text", font: "bold", size: Math.max(4, Math.round(big * 0.12)) }); requestAnimationFrame(() => { const el = words.current?.querySelector<HTMLInputElement>("input[type=text]"); el?.focus({ preventScroll: true }); el?.select(); }); };
  const addPicture = useAction(async (f: File | undefined) => { if (f) add({ picture: (await call(Uploaded, "/api/tools/upload", f)).upload, look: "dark", size: Math.max(8, Math.round(big * 0.35)) }); });
  const now = items.find((x) => x.id === picked);
  const at = drawn?.items.findIndex((x) => x.id === picked) ?? -1, told = at < 0 ? undefined : drawn!.seen.items[at];
  const copy = () => {
    if (!now) return;
    const { id: _, ...x } = now, f = told?.frame;
    // below the first one, by its own height
    const tall = f && told?.outline ? Math.hypot(...told.outline[24].map((v, i) => v - told.outline![32][i])) * 1.15 : 0;
    add({ ...x, ...(told?.at && f ? { at: told.at.map((v, i) => v - f[1][i] * tall) as P3, out: f[2], side: undefined, across: undefined, up: undefined } : {}) });
  };
  const remove = () => { if (!now) return; note("remove" + now.id); const left = items.filter((x) => x.id !== now.id); put(left); setPicked(left.at(-1)?.id); };
  const nudge = (e: KeyboardEvent) => {
    const by = ({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] } as Record<string, number[]>)[e.key];
    if (e.key === "Delete" || e.key === "Backspace") return remove();
    if (!by || !now || !told?.at || !told.frame) return;
    e.preventDefault();
    const [r, u] = frame(told.frame[2], 0), k = e.shiftKey ? 5 : 1, from = now.at ?? told.at;
    change(now.id, { at: from.map((v, i) => v + (r.getComponent(i) * by[0] + u.getComponent(i) * by[1]) * k) as P3, out: told.frame[2], side: undefined, across: undefined, up: undefined });
  };

  const finish = async () => call(Done, "/api/add/done", { from, base: start.base, items: plain(items), color: start.color, new_file: !!plate });
  const done = useAction(async () => {
    const r = await finish();
    work.drop(key);
    if (plate) return navigate({ href: `/plate?${new URLSearchParams({ at: plate, upload: r.upload, ...(r.made && { made: r.made }) })}` });
    if (!r.job) return navigate({ to: "/print", search: { upload: r.upload } });
    await qc.invalidateQueries({ queryKey: jobs.queryKey });
    await navigate({ to: "/prints/$job", params: { job: r.job } });
  });
  const params = useMemo<Param[]>(() => {
    if (!now) return [];
    const sizes = [num("size", now.text != null ? "Letter height" : "Width", 1, Math.max(20, Math.round(big)), "mm", 0.5), num("depth", now.style === "cut" ? "Depth" : "Height", 0.2, Math.max(5, now.depth), "mm", 0.2), num("turn", "Turn", -180, 180, "°", 1)];
    const color = now.style === "cut" ? [] : [{ name: "color", type: "color", label: "Color" } as Param];
    const style = now.style === "level" ? { ...STYLE, choices: [...STYLE.choices!, { value: "level", label: "Level" }] } : STYLE;
    if (now.text != null) return [{ name: "text", type: "text", label: "Words", max: 200 } as Param, ...(fonts ? [{ ...fonts, label: "Lettering", help: undefined }] : []), style, ...sizes, ...color];
    const photo = !now.picture?.toLowerCase().endsWith(".svg");
    return [style, ...(photo ? [{ name: "look", type: "choice", label: "Use", choices: [{ value: "dark", label: "Dark parts" }, { value: "shape", label: "Outline" }, { value: "relief", label: "Photo relief" }] } as Param, { name: "invert", type: "bool", label: "Swap dark and light" } as Param] : []), ...sizes, ...color];
  }, [now?.id, now?.style, now?.text != null, now?.depth, fonts, big]);      // eslint-disable-line react-hooks/exhaustive-deps
  const back: ComponentProps<typeof ModelPage>["back"] = plate ? { to: "/plate" as "/", label: "Plate" } : from.startsWith("print:") ? { to: "/prints/$job", params: { job: from.slice(6) }, label: "Print" } : { to: "/prints", label: "My prints" };
  const wrong = told?.error ? [told.error] : told?.warnings ?? [];
  return (
    <ModelPage back={back} name={start.name} fit view={
      <div className="live"><div className="job-view"><div className="viewer add-stage" role="application" tabIndex={0} onKeyDown={nudge} aria-label="The model. Arrow keys move the picked item.">
        {base && <Suspense fallback={null}><Stage ref={stage} base={base} tint={start.color} items={items} drawn={drawn} picked={picked} onPick={setPicked} onChange={(id, c, done) => change(id, c, done)} /></Suspense>}
      </div></div>
      <div className="add-note" role="status">{wrong.map((w) => <p key={w}>{w[0].toUpperCase() + w.slice(1)}</p>)}</div></div>}>
      <form className="card add-panel" onSubmit={(e) => { e.preventDefault(); (document.activeElement as HTMLElement | null)?.blur(); }}>
        <div className="add-items">
          <Button aria-label="Add text" icon={<TextT {...icon} />} disabled={!base} onClick={addWords}>Text</Button>
          <label className="btn"><Photo {...icon} /><span>{addPicture.busy ? "Loading" : "Image"}</span><input type="file" aria-label="Add an image" accept={PICTURES} disabled={!base || addPicture.busy} onChange={(e) => { void addPicture.run(e.target.files?.[0]); e.target.value = ""; }} /></label>
          {items.length > 1 && <ScrollRow label="On this model">{items.map((x) => <button key={x.id} type="button" aria-pressed={x.id === picked} onClick={() => setPicked(x.id)}>{x.text != null ? x.text.replace(/\|/g, " ") || "Text" : <><Photo size={16} aria-hidden />Image</>}</button>)}</ScrollRow>}
        </div>
        {now && <div ref={words} key={now.id} className="add-set"><Controls params={params} value={now as unknown as Record<string, unknown>} onChange={(k, x) => {
          const v = params.find((p) => p.name === k)?.type === "number" ? Number(x) : x;
          change(now.id, { [k]: v }, true, k);
        }} /></div>}
        <ErrorNote>{lost?.message ?? live.error ?? addPicture.error ?? done.error}</ErrorNote>
      </form>
      <div className="model-bar">
        <Button kind="main" busy={done.busy} disabled={!base || live.busy || (!items.length && !start.items.length) || drawn?.seen.items.some((t) => t.error)} onClick={() => void done.run()}>{done.busy ? "Joining it up" : "Done"}</Button>
        <Button aria-label="Undo" title="Undo" icon={<ArrowCounterClockwise {...icon} />} disabled={!past.current.length} onClick={undo} />
        <Button aria-label="Copy" title="Copy" icon={<CopySimple {...icon} />} disabled={!now} onClick={copy} />
        <Button aria-label="Remove" title="Remove" icon={<Trash {...icon} />} disabled={!now} onClick={remove} />
      </div>
    </ModelPage>
  );
}
