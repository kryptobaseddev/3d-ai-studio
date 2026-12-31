import { ArrowCounterClockwise, BookmarkSimple, ChatCircle, CircleNotch, DownloadSimple, Export, Eye, EyeSlash, PencilSimple, Printer, Star, Trash, UsersThree } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, Navigate, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { useWork } from "../../lib/work";
import { Button, ErrorNote, Page, Skeleton } from "../../ui";
import { Menu } from "../../ui/Menu";
import { ModelPage, type ModelAction } from "../../ui/ModelPage";
import { Controls, filled, start, useLiveWork, type Values } from "./Controls";
import { shelf, useFresh } from "../library/data";
import { DeleteTemplate, EditTemplate, SaveTemplate } from "./Keep";
import { catalogQuery, Picture, useMark, type Catalog, type Tool } from "./catalog";
import "./tools.css";

const Viewer = lazy(() => import("../../ui/Viewer"));

interface Made { name?: string; files?: { stl?: string; "3mf"?: string; step?: string; glb?: string; preview?: string; photo?: string; pieces?: string[] }; steps?: string[]; parts?: { name: string; file: string; color?: string }[]; size_mm?: number[]; notes?: string[]; warnings?: string[]; upload?: string; result?: Record<string, unknown> | string }

export function Tools({ id }: { id: string }) {
  const { data, error } = useQuery(catalogQuery);
  if (id === "add_to_model") return <Navigate to="/add" replace />;           // it has a screen of its own
  if (error) return <Page title="Template"><ErrorNote>{error.message}</ErrorNote></Page>;
  if (!data) return <Page title="Template"><Skeleton rows={4} height={96} /></Page>;
  const tool = data.tools.find((t) => t.id === id);
  return tool ? <OneTool key={`${id} ${tool.seen}`} tool={tool} groups={data.groups} /> : <Page title="Not here any more"><p><Link to="/library" search={{ tab: "templates" }}>Back to the Library</Link></p></Page>;
}

function OneTool({ tool, groups }: { tool: Tool; groups: Catalog["groups"] }) {
  const [kept, setV, dropWork] = useWork<Values>(`tool:${tool.id} ${tool.seen ?? 0}`, () => start(tool.params));
  const usual = useMemo(() => start(tool.params), [tool.params]), v = useMemo(() => ({ ...usual, ...kept }), [usual, kept]);
  const begun = tool.params.some((p) => JSON.stringify(v[p.name]) !== JSON.stringify(usual[p.name]));
  const [made, setMade] = useState<Made | null>(null);
  const [n, setN] = useState(0);
  const [sheet, setSheet] = useState<"save" | "edit" | "delete" | null>(null);
  const mark = useMark();
  const { data: lib } = useQuery(shelf);
  const may = useMay();
  const fresh = useFresh();
  const navigate = useNavigate();
  const tab = tool.from !== "app" && !tool.adjustable ? "models" as const : "templates" as const;
  const share = useAction(async () => { await api("/api/shelf/share", { id: tool.id, on: !tool.shared }); await fresh(); });
  const make = (now: Values, look: boolean) => api<Made>("/api/tools/make", { tool: tool.id, params: filled(tool.params, now), name: tool.id, look });
  const live = useLiveWork(async (now: Values) => { setMade(await make(now, true)); setN((i) => i + 1); });
  const ok = (now: Values) => tool.params.every((p) => !p.required || now[p.name]);
  const change = (k: string, x: unknown) => { const now = { ...v, [k]: x }; setV(now); if (ok(now)) live.push(now, 50); else live.drop(); };
  useEffect(() => { if (ok(v)) live.push(v, 0); }, []);
  const again = () => { setV(usual); dropWork(); if (ok(usual)) live.push(usual, 0); else { live.drop(); setMade(null); } };
  // Parts that have a setting for where they are can be dragged in the picture too.
  const places = tool.params.filter((p) => p.moves);
  const move = (part: string, dx: number, dy: number) => {
    const now = { ...v };
    for (const p of places) if (p.moves![0] === part) now[p.name] = Math.round(Math.min(p.max!, Math.max(p.min!, Number(now[p.name] ?? 0) + (p.moves![1] === "x" ? dx : dy))));
    setV(now); live.push(now, 0);
  };
  const url = (f: string, at: string | number = n) => `/api/tools/file?name=${encodeURIComponent(made?.name ?? "")}&file=${encodeURIComponent(f)}&v=${at}`;
  // What follows someone's hand is only the shape to look at. The files to print are written when they are wanted.
  const done = useRef<{ of: Values; files: Made } | null>(null);
  const ready = async () => { if (done.current?.of !== v) done.current = { of: v, files: await make(v, false) }; return done.current.files; };
  const print = useAction(async () => {
    const f = await ready();
    // several colors go to the plate, which keeps them; a model in one color goes straight to getting it ready
    if (new Set(f.parts?.map((p) => p.color)).size > 1) return navigate({ to: "/plate", search: { from: `design:${f.name}` } });
    return navigate({ to: "/print", search: { upload: f.upload } });
  });
  const save = useAction(async (k: "3mf" | "stl" | "step") => { const f = (await ready()).files?.[k]; if (!f) throw new Error("This one can't be saved as STEP. Use the 3MF or STL."); location.assign(url(f, `${k}${n}`)); });
  const piece = useAction(async (file: string) => { await ready(); await navigate({ to: "/print", search: { upload: (await api<{ upload: string }>("/api/tools/piece", { name: made?.name, file })).upload } }); });
  const talk = useAction(async () => {
    const r = await api<{ chat: string }>("/api/maker/open", { from: `template:${tool.id}`, params: filled(tool.params, v) });
    await navigate({ to: "/chat/$chatId", params: { chatId: r.chat } });
  });
  const pieces = made?.files?.pieces ?? [];
  const model = tool.makes === "model";
  const icon = { size: 20, "aria-hidden": true } as const;
  const actions: ModelAction[] = [
    ...(tool.mine ? [{ label: "Edit", icon: <PencilSimple {...icon} />, run: () => setSheet("edit") }] : []),
    { label: tool.hide ? "Show" : "Hide", icon: tool.hide ? <Eye {...icon} /> : <EyeSlash {...icon} />, run: () => void mark.run(tool.id, { hide: !tool.hide }) },
    ...(tool.mine || (tool.from === "shared" && lib?.admin) ? [{ label: "Delete", icon: <Trash {...icon} />, danger: true, run: () => setSheet("delete") }] : []),
    { label: "Star", icon: <Star size={20} weight={tool.star ? "fill" : "regular"} aria-hidden />, pressed: !!tool.star, run: () => void mark.run(tool.id, { star: !tool.star }) },
    ...(tool.mine ? !tool.shared && !may("share") ? [] : [{ label: tool.shared ? "Shared" : "Share", icon: <UsersThree size={20} weight={tool.shared ? "fill" : "regular"} aria-hidden />, pressed: !!tool.shared, busy: share.busy, run: () => void share.run() }]
      : tool.from === "shared" && lib?.admin ? [{ label: "Stop sharing", icon: <UsersThree {...icon} />, busy: share.busy, run: () => void share.run() }] : []),
    ...(begun ? [{ label: "Start over", icon: <ArrowCounterClockwise {...icon} />, run: again }] : [])];
  const notes = made ? [...(made.warnings ?? []), ...(made.notes ?? [])] : [];
  return (
    <ModelPage back={{ to: "/library", search: { tab }, label: "Library" }} name={tool.name} note={tool.from === "shared" ? `From ${tool.creator || "someone here"}` : undefined} actions={actions} fit view={
      <div className="live" aria-busy={live.busy}>
        {live.busy && <span className="pill"><CircleNotch className="spin" size={16} aria-hidden />Updating</span>}
        {!made && tool.picture && <div className="tool-picture"><Picture tool={tool} /></div>}
        {made?.files?.glb && <div className="job-view"><Suspense fallback={<div className="viewer-wait" />}><Viewer url={url(made.files.glb)} glb parts={places.map((p) => p.moves![0])} onMove={move} /></Suspense></div>}
        {made?.files?.photo && <img className="tool-photo" src={url(made.files.photo)} alt="Your finished photo" />}
        {made?.result != null && <section className="card"><h2>Answer</h2>{typeof made.result === "string" ? <p>{made.result}</p>
          : <dl className="stats">{Object.entries(made.result).map(([k, x]) => <div key={k}><dt>{k.replace(/_/g, " ")}</dt><dd>{typeof x === "object" ? JSON.stringify(x) : String(x)}</dd></div>)}</dl>}</section>}
      </div>}>
      <form className="card" onSubmit={(e) => { e.preventDefault(); if (ok(v)) live.push(v, 0); }}>
        <Controls params={tool.params} value={v} onChange={change} />
        <ErrorNote>{live.error ?? talk.error ?? mark.error ?? share.error}</ErrorNote>
      </form>
      {!!made?.steps?.length && <ol className="notes">{made.steps.map((x) => <li key={x}>{x}</li>)}</ol>}
      {notes.length > 0 && <ul className="notes">{notes.map((x) => <li key={x}>{x}</li>)}</ul>}
      <ErrorNote>{print.error ?? save.error}</ErrorNote>
      {pieces.length > 1 && <details><summary>Print one piece at a time</summary><div className="row">
        {pieces.map((f) => <Button key={f} disabled={!!live.error} busy={piece.busy} onClick={() => void piece.run(f)}>{f.replace(/^parts\/\d+-|\.stl$/g, "").replace(/-/g, " ")}</Button>)}
      </div><ErrorNote>{piece.error}</ErrorNote></details>}
      {(model || made?.files?.photo) && <div className="model-bar">
        {model && <><Button kind="main" icon={<Printer {...icon} />} disabled={!made || !!live.error} busy={print.busy} onClick={() => void print.run()}>Print this</Button>
          <Button aria-label="Ask for a change" title="Ask for a change" icon={<ChatCircle {...icon} />} busy={talk.busy} onClick={() => void talk.run()}>Ask</Button>
          <Button aria-label="Save as my template" title="Save as my template" icon={<BookmarkSimple {...icon} />} onClick={() => setSheet("save")}>Save</Button>
          <Menu label="Download" items={[...([["3mf", "Download 3MF, with colors"], ["stl", "Download STL"], ...(made?.files?.step ? [["step", "Download STEP, for CAD programs"] as const] : [])] as const).map(([k, label]) => ({ label, icon: <DownloadSimple {...icon} />, run: () => void save.run(k) })), ...(tool.mine ? [{ label: "Download the template", icon: <Export {...icon} />, run: () => location.assign(`/api/templates/share?ids=${tool.id}`) }] : [])]} /></>}
        {made?.files?.photo && <a className="btn main" href={`${url(made.files.photo)}&save=1`} download><DownloadSimple {...icon} />Save the photo</a>}
      </div>}
      {sheet === "save" && <SaveTemplate tool={tool} filled={() => filled(tool.params, v)} onClose={() => setSheet(null)} />}
      {sheet === "edit" && <EditTemplate tool={tool} groups={groups} onClose={() => setSheet(null)} />}
      {sheet === "delete" && <DeleteTemplate tool={tool} onClose={() => setSheet(null)} onGone={() => navigate({ to: "/library", search: { tab } })} />}
    </ModelPage>
  );
}
