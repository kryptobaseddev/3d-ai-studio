import { NotePencil, PencilSimple, Plus, Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { z } from "zod";
import { brand, call, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field, Sheet } from "../../ui";
import "./memory.css";

const Mine = z.object({
  memories: z.array(z.object({ id: z.number(), text: z.string(), at: z.number() })), notes: z.array(z.object({ id: z.number(), title: z.string(), text: z.string(), at: z.number() })),
  settings: z.array(z.object({ id: z.number(), name: z.string(), says: z.string(), why: z.string(), at: z.number() })),
});
const mine = load("/api/memory", Mine);
/** What is being written: a memory has no title. Without an id it is new. */
interface Draft { id?: number; title?: string; text: string }

/** What the agent and the person keep, from one chat to the next. */
export function Memory() {
  const { data: d, error } = useQuery(mine);
  const qc = useQueryClient();
  const [draft, setDraft] = useState<Draft | null>(null), [sure, setSure] = useState(false);
  const change = useAction(async (what: Record<string, unknown>) => { qc.setQueryData(mine.queryKey, await call(Mine, "/api/memory", what)); setSure(false); setDraft(null); });
  const count = d ? d.memories.length + d.notes.length + d.settings.length : 0;
  const row = (id: number, name: string, edit?: Draft) => <span className="kept-do">
    {edit && <Button kind="quiet" icon={<PencilSimple size={20} aria-label={`Change: ${name}`} />} onClick={() => setDraft(edit)} />}
    <Button kind="quiet" icon={<Trash size={20} aria-label={`Forget: ${name}`} />} disabled={change.busy} onClick={() => void change.run({ forget: id })} />
  </span>;
  return (
    <section className="card kept-list" id="memory">
      <h2>What {brand.name} remembers</h2>
      <ErrorNote>{(!draft && change.error) || error?.message}</ErrorNote>
      {d && !count && <p className="soft">Nothing yet.</p>}
      {!!d?.memories.length && <ul className="plain">{d.memories.map((m) => <li key={m.id}><span>{m.text}</span>{row(m.id, m.text, m)}</li>)}</ul>}
      {!!d?.settings.length && <><h3>Your print settings</h3><ul className="plain">{d.settings.map((s) => <li key={s.id}><span><b>{s.name}</b><small>{s.says} {s.why}</small></span>{row(s.id, s.name)}</li>)}</ul></>}
      {!!d?.notes.length && <><h3>Notes</h3><ul className="plain">{d.notes.map((n) => <li key={n.id}><span><b>{n.title}</b><small className="kept-note">{n.text}</small></span>{row(n.id, n.title, n)}</li>)}</ul></>}
      {d && <div className="row">{sure
        ? <><Button kind="danger" busy={change.busy} onClick={() => void change.run({ forget: "all" })}>Forget everything</Button><Button onClick={() => setSure(false)}>Keep it</Button></>
        : <><Button icon={<Plus size={20} />} onClick={() => setDraft({ text: "" })}>Add</Button><Button icon={<NotePencil size={20} />} onClick={() => setDraft({ title: "", text: "" })}>Note</Button>
          {count > 1 && <Button kind="quiet" onClick={() => setSure(true)}>Forget everything</Button>}</>}</div>}
      {draft && <Write draft={draft} busy={change.busy} error={change.error} onSave={(x) => void change.run({ ...x })} onClose={() => setDraft(null)} />}
    </section>
  );
}

function Write({ draft, busy, error, onSave, onClose }: { draft: Draft; busy: boolean; error?: string | null; onSave: (d: Draft) => void; onClose: () => void }) {
  const note = draft.title !== undefined, [title, setTitle] = useState(draft.title ?? ""), [text, setText] = useState(draft.text);
  const ready = text.trim().length > 2 && (!note || title.trim().length > 1);
  return (
    <Sheet title={note ? "Note" : "Remember"} onClose={onClose}>
      <form className="kept-form" onSubmit={(e) => { e.preventDefault(); if (ready) onSave({ id: draft.id, ...(note && { title }), text }); }}>
        {note && <Field label="Name">{(f) => <input id={f} value={title} maxLength={80} onChange={(e) => setTitle(e.target.value)} />}</Field>}
        <Field label={note ? "Text" : "What to remember"}>{(f) => <textarea id={f} rows={note ? 8 : 3} value={text} maxLength={note ? 4000 : 240} onChange={(e) => setText(e.target.value)} />}</Field>
        <ErrorNote>{error}</ErrorNote>
        <Button kind="main" type="submit" busy={busy} disabled={!ready}>Save</Button>
      </form>
    </Sheet>
  );
}
