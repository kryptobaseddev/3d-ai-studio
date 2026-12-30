import { ArrowLeft, Calculator, DownloadSimple, MagnifyingGlass, Printer, Wrench } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useDeferredValue, useMemo, useRef, useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, Empty, ErrorNote, Field, Page, Skeleton, Switch } from "../../ui";
import "./tools.css";

const Viewer = lazy(() => import("../../ui/Viewer"));

interface Param {
  name: string; label: string; type: "number" | "integer" | "text" | "bool" | "choice" | "color" | "image" | "model" | "svg" | "audio" | "list";
  default?: unknown; min?: number | null; max?: number | null; step?: number | null; unit?: string | null; choices?: { value: string; label: string }[] | null;
  accept?: string | null; help?: string | null; advanced?: boolean; required?: boolean; show_if?: Record<string, unknown[]>;
}
interface Tool { id: string; name: string; group: string; blurb: string; keywords?: string[]; picture?: boolean; params: Param[] }
interface Catalog { groups: { id: string; name: string }[]; tools: Tool[] }
interface Made { name?: string; files?: { stl?: string; "3mf"?: string; glb?: string; preview?: string; photo?: string; pieces?: string[] }; steps?: string[]; parts?: { name: string; file: string; color?: string }[]; size_mm?: number[]; notes?: string[]; warnings?: string[]; upload?: string; result?: Record<string, unknown> | string }

export function Tools({ id }: { id?: string }) {
  const { data, error } = useQuery({ queryKey: ["/api/tools"], queryFn: () => api<Catalog>("/api/tools"), staleTime: Infinity });
  if (error) return <Page title="Templates"><ErrorNote>{error.message}</ErrorNote></Page>;
  if (!data) return <Page title="Templates"><Skeleton rows={4} height={96} /></Page>;
  const tool = data.tools.find((t) => t.id === id);
  return tool ? <OneTool key={id} tool={tool} /> : <Browse catalog={data} />;
}

function Browse({ catalog }: { catalog: Catalog }) {
  const [q, setQ] = useState("");
  const [group, setGroup] = useState("");
  const words = useDeferredValue(q).toLowerCase().split(/\s+/).filter(Boolean);
  const hits = useMemo(() => catalog.tools.filter((t) => {
    const hay = `${t.name} ${t.blurb} ${(t.keywords ?? []).join(" ")}`.toLowerCase();
    return (!group || t.group === group || words.length > 0) && words.every((w) => hay.includes(w));
  }), [catalog, words.join(" "), group]);
  const groups = catalog.groups.filter((g) => hits.some((t) => t.group === g.id));
  return (
    <Page title="Templates" intro="Pick one, fill in your sizes and words, print it.">
      <div className="search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search templates" placeholder="Box, name tag, gear" value={q} onChange={(e) => setQ(e.target.value)} /></div>
      {!words.length && <div className="chips" role="group" aria-label="Kinds of template">
        {[{ id: "", name: "All" }, ...catalog.groups].map((g) => <button key={g.id} type="button" aria-pressed={group === g.id} onClick={() => setGroup(g.id)}>{g.name}</button>)}
      </div>}
      {!hits.length && <Empty icon={<Wrench />} title="No template for that yet">Ask for it in <Link to="/" search={{ say: q }}>Home</Link> instead. It can design things from words.</Empty>}
      {groups.map((g) => (
        <section key={g.id} className="stack"><h2>{g.name}</h2>
          <div className="tool-list">{hits.filter((t) => t.group === g.id).map((t) => <Link key={t.id} to="/tools/$id" params={{ id: t.id }}>{t.picture ? <img src={`/api/tools/picture?id=${t.id}`} alt="" loading="lazy" width={96} height={72} /> : <i aria-hidden><Calculator size={28} /></i>}<b>{t.name}</b><span>{t.blurb}</span></Link>)}</div>
        </section>))}
    </Page>
  );
}

const start = (t: Tool) => Object.fromEntries(t.params.map((p) => [p.name, p.type === "list" && Array.isArray(p.default) ? p.default.join("\n") : p.default ?? (p.type === "bool" ? false : "")]));

function OneTool({ tool }: { tool: Tool }) {
  const [v, setV] = useState<Record<string, unknown>>(() => start(tool));
  const [made, setMade] = useState<Made | null>(null);
  const [n, setN] = useState(0);
  const out = useRef<HTMLDivElement>(null);
  const make = useAction(async () => {
    const params: Record<string, unknown> = {};
    for (const p of tool.params) {
      const x = v[p.name];
      if (x === "" || x == null) { if (p.required) throw Error(`Fill in ${p.label}.`); continue; }
      params[p.name] = p.type === "number" || p.type === "integer" ? Number(x) : p.type === "list" ? String(x).split("\n").map((s) => s.trim()).filter(Boolean) : x;
    }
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
    <Page title={tool.name} intro={tool.blurb} action={<Link className="btn quiet" to="/tools"><ArrowLeft size={20} />All templates</Link>}>
      <div className="split">
        <form className="card" onSubmit={(e) => { e.preventDefault(); void make.run(); }}>
          {main.map(show)}
          {more.length > 0 && <details><summary>More choices</summary><div className="stack">{more.map(show)}</div></details>}
          <ErrorNote>{make.error}</ErrorNote>
          <Button kind="main" type="submit" busy={make.busy}>{made ? "Make it again" : "Make it"}</Button>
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
