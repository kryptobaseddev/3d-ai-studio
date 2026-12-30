import { PencilSimple } from "@phosphor-icons/react";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Sheet } from "../../ui";
import { KIND } from "../../ui/Kind";
import { sayFirst } from "../chat/chat";

export const COPY = "Build a copy of this model with settings for the sizes that matter. Measure it first and tell me if it suits that. Then compare your copy with the original and tell me how close it is.";

interface Seen { adjustable: boolean; why: string | null; rebuild?: { fit: "good" | "fair" | "poor"; percent: number | null; says: string } }

/** One button that opens a model to change it. `from` is print:JOB, design:NAME, template:ID or file:UPLOAD. A fixed model says
 * so, and is checked first for how well it would rebuild with settings. */
export function ChangeModel({ from, label = "Change the model" }: { from: string; label?: string }) {
  const navigate = useNavigate();
  const [seen, setSeen] = useState<Seen | null>(null);
  const open = useAction(async (say?: string) => {
    if (!seen) {
      const a = await api<Seen>(`/api/maker/adjustable?check=1&from=${encodeURIComponent(from)}`);
      if (!a.adjustable) return setSeen(a);
    }
    const { chat } = await api<{ chat: string }>("/api/maker/open", { from });
    if (say) sayFirst(chat, say);
    await navigate({ to: "/chat/$chatId", params: { chatId: chat } });
  });
  const poor = seen?.rebuild?.fit === "poor";
  return <>
    <Button icon={<PencilSimple size={20} aria-hidden />} busy={open.busy && !seen} onClick={() => void open.run()}>{label}</Button>
    {!seen && <ErrorNote>{open.error}</ErrorNote>}
    {seen && <Sheet title={`This model is ${KIND.fixed.toLowerCase()}`} onClose={() => setSeen(null)}>
      <p>It is a finished shape, so it has no settings to change.</p>
      {seen.rebuild && <div className="rebuild"><b>{KIND.copy}?</b><p>{seen.rebuild.says}</p></div>}
      <ErrorNote>{open.error}</ErrorNote>
      <div className="row">{!poor && <Button kind="main" busy={open.busy} onClick={() => void open.run(COPY)}>{KIND.copy}</Button>}
        <Button kind={poor ? "main" : "plain"} disabled={open.busy} onClick={() => void open.run()}>Change it as it is</Button></div>
    </Sheet>}
  </>;
}
