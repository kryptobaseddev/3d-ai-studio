import { ArrowDown, ArrowUp, UploadSimple } from "@phosphor-icons/react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useMemo, useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, Choices, ErrorNote, Field, Sheet } from "../../ui";
import { catalogQuery, type Catalog, type Param, type Tool } from "./catalog";

interface Added { added: { id: string; name: string }[]; failed: { name: string; why: string }[] }

/** Bring in a template file, or turn a 3D file into a template. */
export function AddTemplate({ onClose, onAdded }: { onClose: () => void; onAdded: () => void }) {
  const client = useQueryClient();
  const [got, setGot] = useState<Added | null>(null);
  const add = useAction(async (f: File | undefined) => {
    if (!f) return;
    const r = await api<Added>("/api/templates/bring", f);
    await client.invalidateQueries({ queryKey: catalogQuery.queryKey });
    onAdded();
    if (r.failed.length) setGot(r); else onClose();
  });
  return (
    <Sheet title="Add a template" onClose={onClose}>
      <label className="btn main drop" onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); void add.run(e.dataTransfer.files[0]); }}>
        <UploadSimple size={20} aria-hidden />{add.busy ? "Adding" : "Choose a file"}
        <input type="file" accept=".template,.zip,.stl,.3mf,.obj,.ply,.glb" disabled={add.busy} onChange={(e) => { void add.run(e.target.files?.[0]); e.target.value = ""; }} /></label>
      <p className="help">A .template file, STL or 3MF</p>
      <ErrorNote>{add.error}</ErrorNote>
      {got && <><p>Added {got.added.length}. These didn't work:</p><ul className="notes">{got.failed.map((x) => <li key={x.name}><b>{x.name}</b>: {x.why}</li>)}</ul></>}
    </Sheet>
  );
}

/** Which settings sit at the top of a template's form. Tap one to move it. */
function Top({ params, top, values, onChange }: { params: Param[]; top: Set<string>; values?: Record<string, unknown>; onChange: (s: Set<string>) => void }) {
  const move = (name: string) => { const s = new Set(top); if (!s.delete(name)) s.add(name); onChange(s); };
  const said = (p: Param) => {
    const x = values?.[p.name] ?? p.default;
    if (x == null || x === "" || typeof x === "object") return "";
    if (p.type === "bool") return x ? "On" : "Off";
    return p.type === "choice" ? p.choices?.find((c) => c.value === x)?.label ?? "" : `${x}${p.unit ? ` ${p.unit}` : ""}`;
  };
  const list = (title: string, on: boolean) => {
    const these = params.filter((p) => top.has(p.name) === on);
    return <div role="group" aria-label={title}><h3>{title}</h3>
      {!these.length && <p className="soft">None</p>}
      {these.map((p) => <button key={p.name} type="button" onClick={() => move(p.name)} aria-label={`Move ${p.label} ${on ? "under More choices" : "to the top"}`}>
        <span>{p.label}</span>{p.type === "color" ? <i className="swatch" style={{ background: said(p) }} /> : <small>{said(p)}</small>}
        {on ? <ArrowDown size={18} aria-hidden /> : <ArrowUp size={18} aria-hidden />}</button>)}</div>;
  };
  return <details className="tops"><summary>Pick which settings come first</summary>{list("At the top", true)}{list("Under More choices", false)}</details>;
}

const first = (tool: Tool) => new Set(tool.params.filter((p) => !p.advanced).map((p) => p.name));

/** Keep what is filled in as a template of your own. */
export function SaveTemplate({ tool, filled, onClose }: { tool: Tool; filled: () => Record<string, unknown>; onClose: () => void }) {
  const client = useQueryClient();
  const navigate = useNavigate();
  const [name, setName] = useState(tool.mine ? tool.name : "");
  const [how, setHow] = useState<"change" | "new">(tool.mine ? "change" : "new");
  const [top, setTop] = useState(() => first(tool));
  const values = useMemo(() => { try { return filled(); } catch { return undefined; } }, []);
  const save = useAction(async () => {
    const r = await api<{ id: string }>("/api/templates/save", { tool: tool.id, params: filled(), ask: [...top], name, ...(how === "change" ? { change: tool.id } : {}) });
    await client.invalidateQueries({ queryKey: catalogQuery.queryKey });
    onClose();
    if (r.id !== tool.id) await navigate({ to: "/tools/$id", params: { id: r.id } });
  });
  return (
    <Sheet title="Save as my template" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        {tool.mine && <Choices label="Save as" value={how} onChange={setHow} options={[{ value: "change", label: "This template" }, { value: "new", label: "A new one" }]} />}
        <Field label="Name">{(id) => <input id={id} type="text" required maxLength={60} value={name} onChange={(e) => setName(e.target.value)} />}</Field>
        <Top params={tool.params} top={top} values={values} onChange={setTop} />
        <ErrorNote>{save.error}</ErrorNote>
        <Button kind="main" type="submit" busy={save.busy}>Save</Button>
      </form>
    </Sheet>
  );
}

/** Change the words on one of your own templates, and the order of its settings. */
export function EditTemplate({ tool, groups, onClose }: { tool: Tool; groups: Catalog["groups"]; onClose: () => void }) {
  const client = useQueryClient();
  const [d, setD] = useState({ name: tool.name, blurb: tool.blurb, group: tool.group });
  const [top, setTop] = useState(() => first(tool));
  const save = useAction(async () => {
    await api("/api/templates/edit", { id: tool.id, ...d, ask: [...top] });
    await client.invalidateQueries({ queryKey: catalogQuery.queryKey });
    onClose();
  });
  return (
    <Sheet title="Edit template" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        <Field label="Name">{(id) => <input id={id} type="text" required maxLength={60} value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} />}</Field>
        <Field label="What it is">{(id) => <input id={id} type="text" maxLength={160} value={d.blurb} onChange={(e) => setD({ ...d, blurb: e.target.value })} />}</Field>
        <Field label="Section">{(id) => <select id={id} value={d.group} onChange={(e) => setD({ ...d, group: e.target.value })}>{groups.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}</select>}</Field>
        <Top params={tool.params} top={top} onChange={setTop} />
        <ErrorNote>{save.error}</ErrorNote>
        <Button kind="main" type="submit" busy={save.busy}>Save</Button>
      </form>
    </Sheet>
  );
}

export function DeleteTemplate({ tool, onClose, onGone }: { tool: Tool; onClose: () => void; onGone?: () => unknown }) {
  const client = useQueryClient();
  const del = useAction(async () => {
    await api("/api/templates/delete", { id: tool.id });
    await onGone?.();
    await client.invalidateQueries({ queryKey: catalogQuery.queryKey });
    onClose();
  });
  return (
    <Sheet title={`Delete ${tool.name}?`} onClose={onClose}>
      <p>This can't be undone.</p>
      <ErrorNote>{del.error}</ErrorNote>
      <div className="row"><Button kind="danger" busy={del.busy} onClick={() => void del.run()}>Delete</Button><Button onClick={onClose}>Keep it</Button></div>
    </Sheet>
  );
}
