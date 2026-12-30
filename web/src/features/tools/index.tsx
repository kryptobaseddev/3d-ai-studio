import { BookmarkSimple, ChatCircle, CircleNotch, DownloadSimple, Eye, EyeSlash, MagnifyingGlass, PencilSimple, Plus, Printer, SlidersHorizontal, Star, Trash, Wrench } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, Navigate, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, Empty, ErrorNote, Page, Skeleton } from "../../ui";
import { Kind, KIND } from "../../ui/Kind";
import { Menu } from "../../ui/Menu";
import { ModelPage, type ModelAction } from "../../ui/ModelPage";
import { ScrollRow } from "../../ui/ScrollRow";
import { Controls, filled, start, useLiveWork, type Values } from "./Controls";
import { AddTemplate, DeleteTemplate, EditTemplate, SaveTemplate } from "./Keep";
import { catalogQuery, Picture, useMark, type Catalog, type Tool } from "./catalog";
import "./tools.css";

const Viewer = lazy(() => import("../../ui/Viewer"));

interface Made { name?: string; files?: { stl?: string; "3mf"?: string; step?: string; glb?: string; preview?: string; photo?: string; pieces?: string[] }; steps?: string[]; parts?: { name: string; file: string; color?: string }[]; size_mm?: number[]; notes?: string[]; warnings?: string[]; upload?: string; result?: Record<string, unknown> | string }

export function Tools({ id }: { id?: string }) {
  const { data, error } = useQuery(catalogQuery);
  if (id === "add_to_model") return <Navigate to="/add" replace />;           // it has a screen of its own
  if (error) return <Page title="Templates"><ErrorNote>{error.message}</ErrorNote></Page>;
  if (!data) return <Page title="Templates"><Skeleton rows={4} height={96} /></Page>;
  const tool = data.tools.find((t) => t.id === id);
  return tool ? <OneTool key={`${id} ${tool.seen}`} tool={tool} groups={data.groups} /> : <Browse catalog={data} />;
}

function Browse({ catalog }: { catalog: Catalog }) {
  const [q, setQ] = useState("");
  const [group, setGroup] = useState("");
  const [adding, setAdding] = useState(false);
  const mark = useMark();
  const words = useDeferredValue(q).toLowerCase().split(/\s+/).filter(Boolean);
  const shown = catalog.tools.filter((t) => !t.hide);
  const inGroup = (t: Tool) => !group || (group === "star" ? t.star : group === "mine" ? t.mine : group === "fixed" ? t.mine && !t.adjustable : t.group === group);
  const hits = useMemo(() => shown.filter((t) => {
    const hay = `${t.name} ${t.blurb} ${(t.keywords ?? []).join(" ")}`.toLowerCase();
    return words.length ? words.every((w) => hay.includes(w)) : inGroup(t);
  }), [catalog, words.join(" "), group]);
  const kinds = [{ id: "", name: "All" }, ...(shown.some((t) => t.star) ? [{ id: "star", name: "Starred" }] : []), ...(shown.some((t) => t.mine) ? [{ id: "mine", name: "Mine" }] : []),
    ...(shown.some((t) => t.mine && !t.adjustable) ? [{ id: "fixed", name: KIND.fixed }] : []),
    ...catalog.groups.filter((g) => shown.some((t) => t.group === g.id))];
  useEffect(() => { if (!kinds.some((k) => k.id === group)) setGroup(""); });       // the last star was taken off
  return (
    <Page title="Templates" action={<div className="row">
      <Link className="btn quiet" to="/tools/manage"><SlidersHorizontal size={20} aria-hidden />Manage</Link>
      <Button icon={<Plus size={20} aria-hidden />} onClick={() => setAdding(true)}>Add</Button></div>}>
      <div className="search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search templates" placeholder="Box, name tag, gear" value={q} onChange={(e) => setQ(e.target.value)} /></div>
      {!words.length && <ScrollRow label="Kinds of template">
        {kinds.map((g) => <button key={g.id} type="button" aria-pressed={group === g.id} onClick={() => setGroup(g.id)}>{g.id === "star" && <Star size={16} weight="fill" aria-hidden />}{g.name}</button>)}
      </ScrollRow>}
      <ErrorNote>{mark.error}</ErrorNote>
      {!hits.length && <Empty icon={<Wrench />} title="No template for that yet" action={<Link className="btn" to="/" search={{ say: q }}>Ask for it</Link>} />}
      {catalog.groups.filter((g) => hits.some((t) => t.group === g.id)).map((g) => (
        <section key={g.id} className="stack"><h2>{g.name}</h2>
          <ul className="tool-list">{hits.filter((t) => t.group === g.id).map((t) => <li key={t.id}>
            <Link to="/tools/$id" params={{ id: t.id }}><Picture tool={t} /><b>{t.name}</b><span>{t.mine && !t.adjustable ? <Kind /> : t.blurb}</span></Link>
            <button type="button" className="star" aria-pressed={!!t.star} aria-label={`Star ${t.name}`} onClick={() => void mark.run(t.id, { star: !t.star })}><Star size={20} weight={t.star ? "fill" : "regular"} aria-hidden /></button>
          </li>)}</ul>
        </section>))}
      {adding && <AddTemplate onClose={() => setAdding(false)} onAdded={() => { setQ(""); setGroup("mine"); }} />}
    </Page>
  );
}

function OneTool({ tool, groups }: { tool: Tool; groups: Catalog["groups"] }) {
  const [v, setV] = useState<Values>(() => start(tool.params));
  const [made, setMade] = useState<Made | null>(null);
  const [n, setN] = useState(0);
  const [sheet, setSheet] = useState<"save" | "edit" | "delete" | null>(null);
  const mark = useMark();
  const navigate = useNavigate();
  const make = (now: Values, look: boolean) => api<Made>("/api/tools/make", { tool: tool.id, params: filled(tool.params, now), name: tool.id, look });
  const live = useLiveWork(async (now: Values) => { setMade(await make(now, true)); setN((i) => i + 1); });
  const ok = (now: Values) => tool.params.every((p) => !p.required || now[p.name]);
  const change = (k: string, x: unknown) => { const now = { ...v, [k]: x }; setV(now); if (ok(now)) live.push(now, 50); else live.drop(); };
  useEffect(() => { if (ok(v)) live.push(v, 0); }, []);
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
    ...(tool.mine ? [{ label: "Delete", icon: <Trash {...icon} />, danger: true, run: () => setSheet("delete") }] : []),
    { label: "Star", icon: <Star size={20} weight={tool.star ? "fill" : "regular"} aria-hidden />, pressed: !!tool.star, run: () => void mark.run(tool.id, { star: !tool.star }) }];
  const notes = made ? [...(made.warnings ?? []), ...(made.notes ?? [])] : [];
  return (
    <ModelPage back={{ to: "/tools", label: "Templates" }} name={tool.name} actions={actions} fit view={
      <div className="live" aria-busy={live.busy}>
        {live.busy && <span className="pill"><CircleNotch className="spin" size={16} aria-hidden />Updating</span>}
        {!made && tool.picture && <div className="preview"><Picture tool={tool} /></div>}
        {made?.files?.glb && <div className="job-view"><Suspense fallback={<div className="viewer-wait" />}><Viewer url={url(made.files.glb)} glb /></Suspense></div>}
        {made?.files?.photo && <img className="tool-photo" src={url(made.files.photo)} alt="Your finished photo" />}
        {made?.result != null && <section className="card"><h2>Answer</h2>{typeof made.result === "string" ? <p>{made.result}</p>
          : <dl className="stats">{Object.entries(made.result).map(([k, x]) => <div key={k}><dt>{k.replace(/_/g, " ")}</dt><dd>{typeof x === "object" ? JSON.stringify(x) : String(x)}</dd></div>)}</dl>}</section>}
      </div>}>
      <form className="card" onSubmit={(e) => { e.preventDefault(); if (ok(v)) live.push(v, 0); }}>
        <Controls params={tool.params} value={v} onChange={change} />
        <ErrorNote>{live.error ?? talk.error ?? mark.error}</ErrorNote>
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
          <Menu label="Download" items={([["3mf", "Download 3MF, with colors"], ["stl", "Download STL"], ...(made?.files?.step ? [["step", "Download STEP, for CAD programs"] as const] : [])] as const).map(([k, label]) => ({ label, icon: <DownloadSimple {...icon} />, run: () => void save.run(k) }))} /></>}
        {made?.files?.photo && <a className="btn main" href={`${url(made.files.photo)}&save=1`} download><DownloadSimple {...icon} />Save the photo</a>}
      </div>}
      {sheet === "save" && <SaveTemplate tool={tool} filled={() => filled(tool.params, v)} onClose={() => setSheet(null)} />}
      {sheet === "edit" && <EditTemplate tool={tool} groups={groups} onClose={() => setSheet(null)} />}
      {sheet === "delete" && <DeleteTemplate tool={tool} onClose={() => setSheet(null)} onGone={() => navigate({ to: "/tools" })} />}
    </ModelPage>
  );
}
