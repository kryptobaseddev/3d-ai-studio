import { Eye, EyeSlash, Trash } from "@phosphor-icons/react";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Sheet } from "../../ui";

type What = { keys: string[]; designs?: string[]; hidden: boolean; done: (how: "hide" | "delete") => void };

/** Hide takes prints off the list and keeps the files. Delete removes the files, after asking. Put `sheet` anywhere on the page. */
export function useTidy({ keys, designs = [], hidden, done }: What) {
  const qc = useQueryClient();
  const [ask, setAsk] = useState(false);
  const n = keys.length + designs.length;
  const fresh = () => Promise.all([["/api/jobs"], ["/api/designs"]].map((queryKey) => qc.invalidateQueries({ queryKey })));
  const hide = useAction(async () => { await api("/api/jobs/hide", { jobs: keys, designs, on: !hidden }); await fresh(); done("hide"); });
  const remove = useAction(async () => { await api("/api/jobs/delete", { jobs: keys, designs }); setAsk(false); done("delete"); await fresh(); });
  return { n, hide, ask: () => setAsk(true), sheet: <>
    <ErrorNote>{hide.error}</ErrorNote>
    {ask && <Sheet title={n === 1 ? "Delete this print?" : `Delete ${n} prints?`} onClose={() => setAsk(false)}>
      <p>The files are removed for good. A copy already on a printer stays there.</p>
      <ErrorNote>{remove.error}</ErrorNote>
      <div className="row"><Button kind="danger" icon={<Trash size={20} />} busy={remove.busy} onClick={() => void remove.run()}>Delete</Button><Button kind="quiet" onClick={() => setAsk(false)}>Keep</Button></div>
    </Sheet>}
  </> };
}

export function Tidy(p: What) {
  const t = useTidy(p);
  return <>
    <Button icon={p.hidden ? <Eye size={20} /> : <EyeSlash size={20} />} disabled={!t.n} busy={t.hide.busy} onClick={() => void t.hide.run()}>{p.hidden ? "Show again" : "Hide"}</Button>
    <Button kind="danger" icon={<Trash size={20} />} disabled={!t.n} onClick={t.ask}>Delete</Button>
    {t.sheet}
  </>;
}
