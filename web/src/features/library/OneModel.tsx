import { ChatCircle, CopySimple, DownloadSimple, Eye, EyeSlash, PaintBrush, PencilSimple, Printer, Star, TextT, Trash, UsersThree } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useState } from "react";
import { z } from "zod";
import { api, call } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Uploaded } from "../../lib/schemas";
import { Button, ErrorNote, Field, Page, Sheet, Skeleton } from "../../ui";
import { Kind } from "../../ui/Kind";
import { Menu } from "../../ui/Menu";
import { ModelPage, type ModelAction } from "../../ui/ModelPage";
import { shelf, useFresh, useShelfMark, type Item } from "./data";
import "../tools/tools.css";
import "./library.css";

const Viewer = lazy(() => import("../../ui/Viewer"));
const BACK = { to: "/library", label: "Library" } as const;

export function OneModel({ id }: { id: string }) {
  const { data, error } = useQuery(shelf);
  const m = data?.models.find((x) => x.id === id);
  if (!data) return <Page title="Model">{error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton />}</Page>;
  if (!m) return <Page title="Not here any more"><p><Link to="/library">Back to the Library</Link></p></Page>;
  return <Shown key={id} m={m} admin={data.admin} />;
}

function Shown({ m, admin }: { m: Item; admin: boolean }) {
  const [sheet, setSheet] = useState<"edit" | "delete">();
  const navigate = useNavigate();
  const fresh = useFresh();
  const mark = useShelfMark();
  const share = useAction(async () => { await api("/api/shelf/share", { id: m.id, on: !m.shared }); await fresh(); });
  const copy = useAction(async () => { const r = await call(z.object({ id: z.string() }), "/api/shelf/copy", { id: m.id }); await fresh(); await navigate({ to: "/library/$id", params: { id: r.id } }); });
  const upload = async () => (await call(Uploaded, "/api/shelf/use", { id: m.id })).upload;
  const go = useAction(async (where: "print" | "add" | "plate" | "ask") => {
    const u = await upload();
    if (where === "print") return navigate({ to: "/print", search: { upload: u } });
    if (where === "add") return navigate({ to: "/add", search: { from: `file:${u}` } });
    if (where === "plate") return navigate({ to: "/plate", search: { from: `file:${u}` } });
    const r = await api<{ chat: string }>("/api/maker/open", { from: `file:${u}` });
    return navigate({ to: "/chat/$chatId", params: { chatId: r.chat } });
  });
  const may = useMay();
  const icon = { size: 20, "aria-hidden": true } as const;
  const actions: ModelAction[] = [
    ...(m.mine ? [{ label: "Edit", icon: <PencilSimple {...icon} />, run: () => setSheet("edit") }] : []),
    { label: m.hide ? "Show" : "Hide", icon: m.hide ? <Eye {...icon} /> : <EyeSlash {...icon} />, run: () => void mark.run(m.id, { hide: !m.hide }) },
    ...(m.mine || admin ? [{ label: "Delete", icon: <Trash {...icon} />, danger: true, run: () => setSheet("delete") }] : []),
    { label: "Star", icon: <Star size={20} weight={m.star ? "fill" : "regular"} aria-hidden />, pressed: m.star, run: () => void mark.run(m.id, { star: !m.star }) },
    ...(m.mine ? !m.shared && !may("share") ? [] : [{ label: m.shared ? "Shared" : "Share", icon: <UsersThree size={20} weight={m.shared ? "fill" : "regular"} aria-hidden />, pressed: m.shared, busy: share.busy, run: () => void share.run() }]
      : [...(admin ? [{ label: "Stop sharing", icon: <UsersThree {...icon} />, busy: share.busy, run: () => void share.run() }] : []), { label: "Save a copy", icon: <CopySimple {...icon} />, busy: copy.busy, run: () => void copy.run() }])];
  const facts: [string, React.ReactNode][] = [
    ["Kind", <Kind adjustable={m.adjustable} />], ...(m.size_mm ? [["Size", `${m.size_mm.map((n) => Math.round(n * 10) / 10).join(" x ")} mm`] as [string, string]] : []),
    ...(m.collection ? [["Collection", m.collection] as [string, string]] : []), ...(!m.mine && m.creator ? [["Shared by", m.creator] as [string, string]] : []),
    ...(m.by ? [["Made by", m.page ? <a href={m.page} target="_blank" rel="noreferrer">{m.by}</a> : m.by] as [string, React.ReactNode]] : []), ...(m.licence ? [["License", m.licence.name] as [string, string]] : [])];
  const file = `/api/shelf/file?id=${m.id}`;
  return (
    <ModelPage back={BACK} name={m.name} note={m.note || undefined} actions={actions}
      view={/^(stl|3mf|glb)$/.test(m.type ?? "") && <Suspense fallback={<div className="viewer-wait" />}><Viewer url={file} kind={m.type as "stl"} /></Suspense>}>
      <section className="card">
        <dl className="chosen">{facts.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
        {m.licence && <p className="soft">{m.licence.plain}</p>}
        {m.notes.length > 0 && <ul className="notes">{m.notes.map((x) => <li key={x}>{x}</li>)}</ul>}
      </section>
      <ErrorNote>{go.error ?? share.error ?? copy.error ?? mark.error}</ErrorNote>
      <div className="model-bar">
        <Button kind="main" icon={<Printer {...icon} />} busy={go.busy} onClick={() => void go.run("print")}>Print this</Button>
        <Button icon={<ChatCircle {...icon} />} disabled={go.busy} onClick={() => void go.run("ask")}>Ask</Button>
        <Menu label="More" items={[
          { label: "Add text or an image", icon: <TextT {...icon} />, run: () => void go.run("add") },
          { label: "Paint and arrange", icon: <PaintBrush {...icon} />, run: () => void go.run("plate") },
          { label: `Download ${m.type?.toUpperCase()}`, icon: <DownloadSimple {...icon} />, run: () => location.assign(`${file}&save=1`) }]} />
      </div>
      {sheet === "edit" && <EditModel m={m} onClose={() => setSheet(undefined)} />}
      {sheet === "delete" && <DeleteItems ids={[m.id]} what={m.name} onClose={() => setSheet(undefined)} onGone={() => navigate({ to: "/library" })} />}
    </ModelPage>
  );
}

function EditModel({ m, onClose }: { m: Item; onClose: () => void }) {
  const fresh = useFresh();
  const { data } = useQuery(shelf);
  const [d, setD] = useState({ name: m.name, collection: m.collection, note: m.note });
  const save = useAction(async () => { await api("/api/shelf/edit", { id: m.id, ...d }); await fresh(); onClose(); });
  return (
    <Sheet title="Edit" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        <Field label="Name">{(id) => <input id={id} type="text" required maxLength={80} value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} />}</Field>
        <CollectionField value={d.collection} known={data?.models ?? []} onChange={(collection) => setD({ ...d, collection })} />
        <Field label="Note">{(id) => <textarea id={id} rows={3} maxLength={400} value={d.note} onChange={(e) => setD({ ...d, note: e.target.value })} />}</Field>
        <ErrorNote>{save.error}</ErrorNote>
        <Button kind="main" type="submit" busy={save.busy}>Save</Button>
      </form>
    </Sheet>
  );
}

export function CollectionField({ value, known, onChange }: { value: string; known: { collection?: string; mine?: boolean }[]; onChange: (v: string) => void }) {
  return <Field label="Collection">{(id) => <><input id={id} type="text" maxLength={120} list={`${id}l`} value={value} onChange={(e) => onChange(e.target.value)} />
    <datalist id={`${id}l`}>{[...new Set(known.filter((k) => k.mine).map((k) => k.collection).filter(Boolean))].sort().map((c) => <option key={c} value={c} />)}</datalist></>}</Field>;
}

export function DeleteItems({ ids, what, onClose, onGone }: { ids: string[]; what: string; onClose: () => void; onGone: () => unknown }) {
  const fresh = useFresh();
  const del = useAction(async () => { await api("/api/shelf/delete", { ids }); await onGone(); await fresh(); onClose(); });
  return (
    <Sheet title={`Delete ${what}?`} onClose={onClose}>
      <p>This can't be undone. Prints made from {ids.length === 1 ? "it" : "them"} stay.</p>
      <ErrorNote>{del.error}</ErrorNote>
      <div className="row"><Button kind="danger" icon={<Trash size={20} />} busy={del.busy} onClick={() => void del.run()}>Delete</Button><Button kind="quiet" onClick={onClose}>Keep</Button></div>
    </Sheet>
  );
}
