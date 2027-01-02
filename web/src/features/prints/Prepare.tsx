import { TextT, UploadSimple } from "@phosphor-icons/react";
import { useForm, useStore } from "@tanstack/react-form";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useState } from "react";
import { z } from "zod";
import { ApiError, call } from "../../lib/api";
import { look } from "../../lib/reach";
import { useAction } from "../../lib/hooks";
import { home, Job, jobs, type Changes, Uploaded, type PrintSearch, type Slot } from "../../lib/schemas";
import { nice } from "../../lib/text";
import { work } from "../../lib/work";
import { ModelInput } from "../../lib/upload";
import { Button, ErrorNote, Field, Options, Page, Skeleton, Switch } from "../../ui";
import { ModelPage } from "../../ui/ModelPage";
import { useLive } from "../printers/live";
import { Suits } from "../know/Suits";
import { PickModel } from "../library";
import { SaveToLibrary } from "../library/Save";
import { Library } from "./Library";
import { canOrca, SliceWith } from "./SliceWith";
import { none, Tune } from "./Tune";
import { useUpload } from "./upload";

const Viewer = lazy(() => import("../../ui/Viewer"));
type Search = z.infer<typeof PrintSearch>;
const PULLS = { "": "Work it out for me", "1,0,0": "Left to right", "0,1,0": "Front to back", "0,0,1": "Up and down" };
const ABOUT: Record<string, string> = { PLA: "Easiest to print. For things that stay indoors.", PETG: "Tougher. Copes with heat, water and knocks." };
const KEY = "print-choices";
const last = (): Partial<Record<"goal" | "on" | "material", string>> => { try { return JSON.parse(localStorage.getItem(KEY) ?? "{}"); } catch { return {}; } };
const slotId = (s: Slot) => `${s.unit}-${s.slot}`;

/** The choices on this page. `doing` is the work the app was already asked for. */
interface Picks { on: string; spool: string; material: string; goal: string; brand: string; fins: boolean; pull: string; slicer?: string }
interface Doing { id: string; at: number; body: Record<string, unknown> }
interface Begun { v: Picks; changes: Changes; doing?: Doing }

const Made = Job.pick({ job: true });
const How = z.object({ state: z.enum(["unknown", "working", "done", "failed"]), job: z.string().nullish(), error: z.string().nullish() });
/** Getting it ready can take minutes. The app keeps the work under its own id, so after a dropped connection or a restart this asks how
 * it went instead of starting over. Sending it again with the same id is safe: it is only ever done once. */
async function prepare(body: Record<string, unknown>, id: string, begun: boolean): Promise<z.infer<typeof Made>> {
  const post = () => call(Made, "/api/prepare", { ...body, work: id });
  const lost = (e: unknown) => e instanceof ApiError && [0, 502, 503, 504].includes(e.status);
  if (!begun) try { return await post(); } catch (e) { if (!lost(e)) throw e; }
  for (let i = 0; i < 300; i++) {
    if (i || !begun) await new Promise((r) => setTimeout(r, 2000));
    if (!(await look())) continue;
    try {
      const h = await call(How, `/api/prepare?work=${id}`);
      if (h.state === "done" && h.job) return { job: h.job };
      if (h.state === "failed") throw new ApiError(h.error || "It couldn't be made ready.", 400);
      if (h.state === "unknown") return await post();
    } catch (e) { if (!lost(e)) throw e; }
  }
  throw new ApiError("It took too long. Look in My prints.", 0);
}

export function Prepare({ search }: { search: Search }) {
  const { data, error } = useQuery(home);
  const before = useQuery({ ...jobs, enabled: !!search.job });
  const again = before.data?.jobs.find((j) => j.job === search.job);
  if (!search.job && !search.upload && !search.download) return <Pick downloads={data?.downloads ?? []} />;
  if (!data || (search.job && before.isPending)) return <Page title="Get it ready">{error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />}</Page>;
  if (search.job && !again) return <Page title="Not here any more"><p><Link to="/prints">Back to My prints</Link></p></Page>;
  return <Choose key={search.job ?? search.upload ?? search.download} search={again ? { ...search, printer: again.printer, material: again.material, goal: again.goal } : search} home={data} again={again} />;
}

function Pick({ downloads }: { downloads: { name: string }[] }) {
  const navigate = useNavigate();
  const up = useUpload();
  const pick = useAction(async (id: string) => navigate({ to: "/print", search: { upload: (await call(Uploaded, "/api/shelf/use", { id })).upload } }));
  return (
    <Page title="Which file?">
      <div className="card">
        <label className="btn main wide"><UploadSimple size={20} aria-hidden />{up.busy ? "Opening it" : "Choose a file"}<ModelInput run={up.run} disabled={up.busy} /></label>
        <ErrorNote>{up.error}</ErrorNote>{up.sheet}
        {downloads.length > 0 && <><h2>In your Downloads folder</h2><div className="row">{downloads.slice(0, 8).map((d) => <Button key={d.name} onClick={() => void navigate({ to: "/print", search: { download: d.name } })}>{d.name}</Button>)}</div></>}
      </div>
      <PickModel busy={pick.busy} onPick={(id) => void pick.run(id)} />
      <ErrorNote>{pick.error}</ErrorNote>
      <Library />
    </Page>
  );
}

function Choose({ search, home: h, again }: { again?: Job; search: Search; home: NonNullable<Awaited<ReturnType<NonNullable<typeof home.queryFn>>>> }) {
  const navigate = useNavigate();
  const qc = useQueryClient();
  const old = last(), key = `ready:${again ? `${again.job} ${again.made}` : search.upload ?? search.download}`;
  const [begun] = useState(() => work.read<Begun>(key));             // chosen here before, and not made yet
  // your own printers by name; before any is connected, the models this app knows
  const places = h.printers.length ? h.printers.map((p) => ({ id: p.name, model: p.model.toUpperCase(), saved: true })) : h.models.map((m) => ({ id: m, model: m, saved: false }));
  const first = places.find((p) => search.printer && p.model === search.printer.toUpperCase()) ?? places.find((p) => p.id === old.on) ?? places[0];
  const [changes, setChanges] = useState<Changes>(begun?.changes ?? again?.changes ?? none);
  const brandOf = (b: string, s?: Slot) => b || s?.filament || h.brands.find((x) => s?.name?.toUpperCase().includes(x.toUpperCase())) || null;
  const make = useAction(async (v: Picks, doing?: Doing) => {
    const slot = loaded.find((s) => slotId(s) === v.spool);
    const material = slot ? slot.material!.toUpperCase() : v.material;
    const brand = brandOf(v.brand, slot);
    localStorage.setItem(KEY, JSON.stringify({ goal: v.goal, on: v.on, material }));
    const body = doing?.body ?? { job: again?.job, upload: search.upload, download: search.download, printer: place(v.on).model, material, goal: v.goal, brand, changes, fins: v.fins, pull: v.pull ? v.pull.split(",").map(Number) : null, slicer: canOrca(h.slicer, place(v.on).model) ? v.slicer : "bambustudio" }, id = doing?.id ?? crypto.randomUUID().replaceAll("-", "").slice(0, 20);
    work.save(key, { v, changes, doing: { id, body, at: doing?.at ?? Date.now() } } satisfies Begun);
    let j: z.infer<typeof Made>;
    try { j = await prepare(body, id, !!doing); } catch (e) { work.save(key, { v, changes } satisfies Begun); throw e; }
    work.drop(key);
    await qc.invalidateQueries({ queryKey: jobs.queryKey });
    await navigate({ to: "/prints/$job", params: { job: j.job }, search: { slot: slot ? slotId(slot) : undefined }, replace: true });
  });
  const form = useForm({
    defaultValues: begun && places.some((p) => p.id === begun.v.on) ? begun.v : { on: first.id, spool: "", material: h.materials.find((m) => m === (search.material ?? old.material)?.toUpperCase()) ?? "PLA", goal: search.goal ?? old.goal ?? "everyday", brand: h.brands.find((b) => b === again?.asked?.brand) ?? "", fins: again?.asked?.fins ?? true, pull: again?.asked?.pull?.join(",") ?? "", slicer: again?.asked?.slicer ?? "bambustudio" } as Picks,
    onSubmit: ({ value }) => make.run(value),
  });
  const place = (id: string) => places.find((p) => p.id === id) ?? places[0];
  const v = useStore(form.store, (s) => s.values);
  const at = place(v.on);
  // the app was closed while this was being made: ask how it went, don't start over
  useEffect(() => { if (begun?.doing && Date.now() - begun.doing.at < 3_600_000) void make.run(begun.v, begun.doing); }, []);       // eslint-disable-line react-hooks/exhaustive-deps
  const { live } = useLive(at.saved ? at.id : undefined);
  const loaded = (live?.filaments ?? []).filter((s) => s.loaded && h.materials.includes(s.material?.toUpperCase() ?? ""));
  const [other, setOther] = useState(false), [helping, help] = useState(false);
  const showLoaded = loaded.length > 0 && !other;
  const spool = showLoaded ? loaded.find((s) => slotId(s) === v.spool) ?? loaded.find((s) => s.material?.toUpperCase() === v.material) ?? loaded[0] : undefined;
  // several slots with the same filament are one choice
  const same = [...loaded.reduce((m, s) => { const k = `${s.material} ${s.filament ?? s.name} ${s.color}`; return m.set(k, [...(m.get(k) ?? []), s]); }, new Map<string, Slot[]>()).values()];
  const setup = { printer: at.model, material: spool?.material?.toUpperCase() ?? v.material, goal: v.goal, brand: brandOf(v.brand, spool) };
  const told = JSON.stringify([v, changes]), [before] = useState(told);
  useEffect(() => { if (told !== before && !make.busy) work.save(key, { v: { ...v, material: setup.material }, changes } satisfies Begun); }, [told]);       // eslint-disable-line react-hooks/exhaustive-deps
  // what suits one filament or printer can harm another, so those changes go when it changes
  const [was, setWas] = useState(setup);
  if (was.printer !== setup.printer || was.material !== setup.material) {
    setWas(setup);
    setChanges((c) => was.printer !== setup.printer ? none : { ...c, filament: {} });
  }
  const file = search.upload ?? search.download ?? "";
  const seen = again ? { url: `/files/${again.job}/print.stl?view=${again.made}`, kind: "stl" as const }
    : search.upload && /\.(stl|glb|3mf)$/i.test(file) ? { url: `/api/upload?name=${encodeURIComponent(file)}`, kind: file.split(".").pop()!.toLowerCase() as "stl" } : undefined;
  return (
    <ModelPage name={again?.name ?? nice(file)} back={again ? { to: "/prints/$job", params: { job: again.job }, label: "Back to the print" } : undefined}
      actions={!again && search.upload ? [{ label: "Add text or an image", icon: <TextT size={20} aria-hidden />, run: () => void navigate({ to: "/add", search: { from: `file:${search.upload}` } }) }] : []}
      view={seen && <Suspense fallback={<div className="viewer-wait" />}><Viewer url={seen.url} kind={seen.kind} /></Suspense>}>
        <form className="card prepare" onSubmit={(e) => { e.preventDefault(); form.setFieldValue("spool", spool ? slotId(spool) : ""); void form.handleSubmit(); }}>
          <form.Field name="on">{(f) => <Options tight label="Which printer?" value={f.state.value} onChange={(x) => { f.handleChange(x); form.setFieldValue("spool", ""); setOther(false); }}
            options={places.map((p) => ({ value: p.id, label: p.id, fact: p.saved && p.id !== p.model ? `Bambu Lab ${p.model}` : undefined }))} />}</form.Field>
          {showLoaded ? <div className="stack">
            <Options tight label="Which filament?" value={spool ? slotId(same.find((g) => g.includes(spool))![0]) : null} onChange={(x) => form.setFieldValue("spool", x)}
              options={same.map((g) => ({ value: slotId(g[0]), label: g[0].filament || g[0].name || g[0].material!, fact: g.length > 1 ? `Slots ${g.map((s) => s.label.replace(/^Slot /, "")).join(", ")}` : g[0].label, lead: <i className="swatch" style={{ background: g[0].color ?? undefined }} /> }))} />
            <div className="row"><Button kind="quiet" onClick={() => setOther(true)}>Use another filament</Button><Button kind="quiet" onClick={() => help(true)}>Help me choose</Button></div></div>
            : <div className="stack"><form.Field name="material">{(f) => <Options tight label="Which filament?" value={f.state.value} onChange={f.handleChange} options={h.materials.map((m) => ({ value: m, label: m, about: ABOUT[m] }))} />}</form.Field><div><Button kind="quiet" onClick={() => help(true)}>Help me choose</Button></div></div>}
          <form.Field name="goal">{(f) => <Options tight label="What matters most?" value={f.state.value} onChange={f.handleChange} options={Object.entries(h.goals).map(([value, g]) => ({ value, ...g }))} />}</form.Field>
          <Tune setup={setup} changes={changes} onChange={(c, from) => { setChanges(c); if (from) { form.setFieldValue("goal", from.goal); form.setFieldValue("brand", from.brand ?? ""); } }} />
          <details>
            <summary>More options</summary>
            <div className="stack">
              <form.Field name="fins">{(f) => <Switch label="Snap-off fins" help="Thin walls that hold up overhanging parts while printing. You break them off by hand." checked={f.state.value} onChange={f.handleChange} />}</form.Field>
              <form.Field name="pull">{(f) => <Field label="Pulled or pushed which way?" help="A print is weakest between its layers. This turns the part so the force runs along them.">
                {(id, d) => <select id={id} aria-describedby={d} value={f.state.value} onChange={(e) => f.handleChange(e.target.value)}>{Object.entries(PULLS).map(([k, l]) => <option key={k} value={k}>{l}</option>)}</select>}</Field>}</form.Field>
              {h.brands.length > 0 && <form.Field name="brand">{(f) => <Field label="Filament brand" help="The settings follow what the maker says. A spool the app knows is picked by itself.">
                {(id, d) => <select id={id} aria-describedby={d} value={f.state.value} onChange={(e) => f.handleChange(e.target.value)}><option value="">Any other brand</option>{h.brands.map((b) => <option key={b}>{b}</option>)}</select>}</Field>}</form.Field>}
              <form.Field name="slicer">{(f) => <SliceWith has={h.slicer} printer={at.model} value={f.state.value ?? "bambustudio"} onChange={f.handleChange} />}</form.Field>
            </div>
          </details>
          <ErrorNote>{make.error}</ErrorNote>
          <Button kind="main" type="submit" busy={make.busy}>{make.busy ? "Getting it ready" : "Get it ready"}</Button>
          <p className="sr" role="status">{make.busy ? "Getting it ready" : ""}</p>
        </form>
        {helping && <Suits printer={at.saved ? at.id : undefined} model={at.model} material={setup.material} need={again?.slice.filament_g} onClose={() => help(false)} pick={(x) => {
          const slot = x.spool?.loaded ? loaded.find((s) => s.label === x.spool!.label) : undefined;
          setOther(!slot); form.setFieldValue("spool", slot ? slotId(slot) : ""); form.setFieldValue("material", x.material);
          form.setFieldValue("brand", h.brands.find((b) => b === x.spool?.brand) ?? ""); if (x.goal) form.setFieldValue("goal", x.goal);
          help(false);
        }} />}
        {!again && search.upload && <div className="row"><SaveToLibrary from={`file:${search.upload}`} /></div>}
    </ModelPage>
  );
}
