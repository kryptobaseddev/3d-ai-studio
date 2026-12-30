import { UploadSimple } from "@phosphor-icons/react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, Choices, ErrorNote, Field, Sheet } from "../../ui";
import { catalogQuery, type Tool } from "./catalog";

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

/** Keep what is filled in as a template of your own. */
export function SaveTemplate({ tool, filled, onClose }: { tool: Tool; filled: () => Record<string, unknown>; onClose: () => void }) {
  const client = useQueryClient();
  const navigate = useNavigate();
  const [name, setName] = useState(tool.mine ? tool.name : "");
  const [how, setHow] = useState<"change" | "new">(tool.mine ? "change" : "new");
  const [ask, setAsk] = useState(() => new Set(tool.params.filter((p) => (tool.mine ? !p.advanced : p.type === "text" || p.type === "image")).map((p) => p.name)));
  const save = useAction(async () => {
    const r = await api<{ id: string }>("/api/templates/save", { tool: tool.id, params: filled(), ask: [...ask], name, ...(how === "change" ? { change: tool.id } : {}) });
    await client.invalidateQueries({ queryKey: catalogQuery.queryKey });
    onClose();
    if (r.id !== tool.id) await navigate({ to: "/tools/$id", params: { id: r.id } });
  });
  return (
    <Sheet title="Save as my template" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        {tool.mine && <Choices label="Save as" value={how} onChange={setHow} options={[{ value: "change", label: "This template" }, { value: "new", label: "A new one" }]} />}
        <Field label="Name">{(id) => <input id={id} type="text" required maxLength={60} value={name} onChange={(e) => setName(e.target.value)} />}</Field>
        <fieldset className="asks"><legend>Show these first</legend>
          {tool.params.map((p) => <label key={p.name}><input type="checkbox" checked={ask.has(p.name)}
            onChange={(e) => setAsk((o) => { const s = new Set(o); if (e.target.checked) s.add(p.name); else s.delete(p.name); return s; })} />{p.label}</label>)}
        </fieldset>
        <ErrorNote>{save.error}</ErrorNote>
        <Button kind="main" type="submit" busy={save.busy}>Save</Button>
      </form>
    </Sheet>
  );
}
