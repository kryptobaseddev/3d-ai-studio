import { ArrowLeft, BookmarkSimple, DownloadSimple, MagnifyingGlass, Plus, Printer, SlidersHorizontal, Star, Wrench } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, Empty, ErrorNote, Field, Page, Skeleton, Switch } from "../../ui";
import { ScrollRow } from "../../ui/ScrollRow";
import { AddTemplate, SaveTemplate } from "./Keep";
import { catalogQuery, Picture, useMark, type Catalog, type Param, type Tool } from "./catalog";
import "./tools.css";

const Viewer = lazy(() => import("../../ui/Viewer"));

interface Made { name?: string; files?: { stl?: string; "3mf"?: string; glb?: string; preview?: string; photo?: string; pieces?: string[] }; steps?: string[]; parts?: { name: string; file: string; color?: string }[]; size_mm?: number[]; notes?: string[]; warnings?: string[]; upload?: string; result?: Record<string, unknown> | string }

export function Tools({ id }: { id?: string }) {
  const { data, error } = useQuery(catalogQuery);
  if (error) return <Page title="Templates"><ErrorNote>{error.message}</ErrorNote></Page>;
  if (!data) return <Page title="Templates"><Skeleton rows={4} height={96} /></Page>;
  const tool = data.tools.find((t) => t.id === id);
  return tool ? <OneTool key={id} tool={tool} /> : <Browse catalog={data} />;
}

function Browse({ catalog }: { catalog: Catalog }) {
  const [q, setQ] = useState("");
  const [group, setGroup] = useState("");
  const [adding, setAdding] = useState(false);
  const mark = useMark();
  const words = useDeferredValue(q).toLowerCase().split(/\s+/).filter(Boolean);
  const shown = catalog.tools.filter((t) => !t.hide);
  const inGroup = (t: Tool) => !group || (group === "star" ? t.star : group === "mine" ? t.mine : t.group === group);
  const hits = useMemo(() => shown.filter((t) => {
    const hay = `${t.name} ${t.blurb} ${(t.keywords ?? []).join(" ")}`.toLowerCase();
    return words.length ? words.every((w) => hay.includes(w)) : inGroup(t);
  }), [catalog, words.join(" "), group]);
  const kinds = [{ id: "", name: "All" }, ...(shown.some((t) => t.star) ? [{ id: "star", name: "Starred" }] : []), ...(shown.some((t) => t.mine) ? [{ id: "mine", name: "Mine" }] : []),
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
            <Link to="/tools/$id" params={{ id: t.id }}><Picture tool={t} /><b>{t.name}</b><span>{t.blurb}</span></Link>
            <button type="button" className="star" aria-pressed={!!t.star} aria-label={`Star ${t.name}`} onClick={() => void mark.run(t.id, { star: !t.star })}><Star size={20} weight={t.star ? "fill" : "regular"} aria-hidden /></button>
          </li>)}</ul>
        </section>))}
      {adding && <AddTemplate onClose={() => setAdding(false)} onAdded={() => { setQ(""); setGroup("mine"); }} />}
    </Page>
  );
}

const start = (t: Tool) => Object.fromEntries(t.params.map((p) => [p.name, p.type === "list" && Array.isArray(p.default) ? p.default.join("\n") : p.default ?? (p.type === "bool" ? false : "")]));

function OneTool({ tool }: { tool: Tool }) {
  const [v, setV] = useState<Record<string, unknown>>(() => start(tool));
  const [made, setMade] = useState<Made | null>(null);
  const [n, setN] = useState(0);
  const out = useRef<HTMLDivElement>(null);
  const [saving, setSaving] = useState(false);
  const mark = useMark();
  const filled = () => {
    const params: Record<string, unknown> = {};
    for (const p of tool.params) {
      const x = v[p.name];
      if (x === "" || x == null) { if (p.required) throw Error(`Fill in ${p.label}.`); if (p.type === "text" && p.default) params[p.name] = ""; continue; }
      params[p.name] = p.type === "number" || p.type === "integer" ? Number(x) : p.type === "list" ? String(x).split("\n").map((s) => s.trim()).filter(Boolean) : x;
    }
    return params;
  };
  const make = useAction(async () => {
    const params = filled();
    setMade(await api<Made>("/api/tools/make", { tool: tool.id, params, name: tool.id })); setN((i) => i + 1);
    if (matchMedia("(max-width: 899px)").matches) out.current?.scrollIntoView({ block: "start" });
  });
  const navigate = useNavigate();
  const piece = useAction(async (file: string) => navigate({ to: "/print", search: { upload: (await api<{ upload: string }>("/api/tools/piece", { name: made?.name, file })).upload } }));
  const used = tool.params.filter((p) => Object.entries(p.show_if ?? {}).every(([k, ok]) => ok.includes(v[k])));
  const main = used.filter((p) => !p.advanced), more = used.filter((p) => p.advanced);
  const pieces = made?.files?.pieces ?? [];
  const show = (p: Param) => <Control key={p.name} p={p} value={v[p.name]} set={(x) => setV((o) => ({ ...o, [p.name]: x }))} />;
  const url = (f: string) => `/api/tools/file?name=${encodeURIComponent(made?.name ?? "")}&file=${encodeURIComponent(f)}&v=${n}`;
  return (
    <Page title={tool.name} intro={tool.blurb} action={<div className="row">
      <Link className="btn quiet" to="/tools"><ArrowLeft size={20} />All templates</Link>
      <Button kind="quiet" aria-pressed={!!tool.star} aria-label="Star" icon={<Star size={20} weight={tool.star ? "fill" : "regular"} aria-hidden />} onClick={() => void mark.run(tool.id, { star: !tool.star })} /></div>}>
      <div className="split">
        <form className="card" onSubmit={(e) => { e.preventDefault(); void make.run(); }}>
          {main.map(show)}
          {more.length > 0 && <details><summary>More choices</summary><div className="stack">{more.map(show)}</div></details>}
          <ErrorNote>{make.error}</ErrorNote>
          <Button kind="main" type="submit" busy={make.busy}>{made ? "Make it again" : "Make it"}</Button>
          {tool.makes === "model" && <Button icon={<BookmarkSimple size={20} aria-hidden />} onClick={() => setSaving(true)}>Save as my template</Button>}
        </form>
        <div className="stack tool-out" ref={out} aria-live="polite">
          {!made && <div className="empty"><Wrench aria-hidden /><p>Your model shows up here. Turn it around, then print it.</p></div>}
          {made?.files?.stl && <div className="job-view"><Suspense fallback={<div className="viewer-wait" />}><Viewer key={n} url={url(made.files.glb ?? made.files.stl)} glb={!!made.files.glb} /></Suspense></div>}
          {made?.result != null && <section className="card"><h2>Answer</h2>{typeof made.result === "string" ? <p>{made.result}</p>
            : <dl className="stats">{Object.entries(made.result).map(([k, x]) => <div key={k}><dt>{k.replace(/_/g, " ")}</dt><dd>{typeof x === "object" ? JSON.stringify(x) : String(x)}</dd></div>)}</dl>}</section>}
          {made?.files?.photo && <img className="tool-photo" src={url(made.files.photo)} alt="Your finished photo" />}
          {!!made?.steps?.length && <ol className="notes">{made.steps.map((x) => <li key={x}>{x}</li>)}</ol>}
          {made && [...(made.warnings ?? []), ...(made.notes ?? [])].length > 0 && <ul className="notes">{[...(made.warnings ?? []), ...(made.notes ?? [])].map((x) => <li key={x}>{x}</li>)}</ul>}
          {made?.files && <div className="row">
            {made.upload && <Link className="btn main" to="/print" search={{ upload: made.upload }}><Printer size={20} />Print this</Link>}
            {(["3mf", "stl"] as const).map((k) => made.files![k] && <a key={k} className="btn" href={url(made.files![k])} download><DownloadSimple size={20} />{k.toUpperCase()}</a>)}
            {made.files.photo && <a className="btn main" href={`${url(made.files.photo)}&save=1`} download><DownloadSimple size={20} />Save the photo</a>}
          </div>}
          {pieces.length > 1 && <details><summary>Print one piece at a time</summary><div className="row">
            {pieces.map((f) => <Button key={f} busy={piece.busy} onClick={() => void piece.run(f)}>{f.replace(/^parts\/\d+-|\.stl$/g, "").replace(/-/g, " ")}</Button>)}
          </div><ErrorNote>{piece.error}</ErrorNote></details>}
        </div>
      </div>
      {saving && <SaveTemplate tool={tool} filled={filled} onClose={() => setSaving(false)} />}
    </Page>
  );
}

function Control({ p, value, set }: { p: Param; value: unknown; set: (v: unknown) => void }) {
  const up = useAction(async (f: File | undefined) => {
    if (!f) return;
    set((await api<{ upload: string }>(p.type === "model" ? "/api/upload" : "/api/tools/upload", f)).upload);
  });
  if (p.type === "bool") return <Switch label={p.label} help={p.help} checked={!!value} onChange={set} />;
  const number = p.type === "number" || p.type === "integer";
  const step = p.step ?? (p.type === "integer" ? 1 : undefined);
  const slider = number && p.min != null && p.max != null;
  return (
    <Field label={p.unit ? `${p.label} (${p.unit})` : p.label} help={p.help}>
      {(id, h) => {
        const common = { id, "aria-describedby": h, required: p.required };
        if (p.type === "choice") return <select {...common} value={String(value)} onChange={(e) => set(p.choices!.find((c) => String(c.value) === e.target.value)?.value)}>{p.choices?.map((c) => <option key={String(c.value)} value={String(c.value)}>{c.label}</option>)}</select>;
        if (p.type === "list") return <textarea {...common} rows={3} placeholder="One per line" value={String(value)} onChange={(e) => set(e.target.value)} />;
        if (p.type === "color") return <input {...common} type="color" value={String(value || "#ff6b35")} onChange={(e) => set(e.target.value)} />;
        if (["image", "model", "svg", "audio"].includes(p.type)) return <>
          <label className="btn">{up.busy ? "Loading" : value ? "Change the file" : "Choose a file"}<input id={id} aria-describedby={h} type="file" accept={p.accept ?? undefined} onChange={(e) => void up.run(e.target.files?.[0])} /></label>
          {!!value && <p className="help">{String(value)}</p>}<ErrorNote>{up.error}</ErrorNote></>;
        if (slider) return <div className="slide"><input type="range" tabIndex={-1} aria-hidden min={p.min!} max={p.max!} step={step ?? "any"} value={Number(value)} onChange={(e) => set(e.target.value)} />
          <input {...common} type="number" inputMode="decimal" min={p.min!} max={p.max!} step={p.type === "integer" ? 1 : "any"} value={String(value)} onChange={(e) => set(e.target.value)} /></div>;
        return <input {...common} type={number ? "number" : "text"} step={number ? (p.type === "integer" ? 1 : "any") : undefined} min={p.min ?? undefined} max={p.max ?? undefined} value={String(value ?? "")} onChange={(e) => set(e.target.value)} />;
      }}
    </Field>
  );
}
