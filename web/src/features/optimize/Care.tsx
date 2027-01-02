import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, ErrorNote, Sheet } from "../../ui";
import { care, type Task } from "./data";
import "./optimize.css";

const WHEN: [string, string][] = [["week", "Every week"], ["month", "Every month"], ["quarter", "Every few months"], ["print", "Before a print"], ["moved", "After a move"], ["worn", "When it is worn"], ["update", "Before an update"], ["new", "When it is new"]];
const due = (t: Task) => t.days_left == null ? "" : t.days_left <= 0 ? "Due now" : `Again in ${t.days_left} day${t.days_left === 1 ? "" : "s"}`;

/** What one printer needs to stay well. The button says how much is due. */
export function CareButton({ name }: { name: string }) {
  const [open, setOpen] = useState(false), { data, error } = useQuery(care), qc = useQueryClient(), may = useMay()("prints");
  const p = data?.printers.find((x) => x.printer === name);
  const did = useAction(async (task: string) => { await api("/api/care/done", { printer: name, task }); await qc.invalidateQueries({ queryKey: care.queryKey }); });
  return <><Button onClick={() => setOpen(true)}>{p?.due ? `Care, ${p.due} due` : "Care"}</Button>
    {open && <Sheet title={`Look after ${name}`} onClose={() => setOpen(false)}><ErrorNote>{error?.message ?? did.error}</ErrorNote>
      {WHEN.map(([when, label]) => { const all = p?.tasks.filter((t) => t.when === when) ?? [];
        return all.length > 0 && <section key={when}><h3>{label}</h3><ul className="care">{all.map((t) => <li key={t.id}><span><b>{t.name}</b><small>{t.do} {t.why}</small>{due(t) && <small className={(t.days_left ?? 1) <= 0 ? "late" : ""}>{due(t)}</small>}</span>
          {may && t.days && <Button busy={did.busy} onClick={() => void did.run(t.id)}>Done</Button>}</li>)}</ul></section>; })}</Sheet>}</>;
}
