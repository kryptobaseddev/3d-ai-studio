import { PencilSimple } from "@phosphor-icons/react";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Sheet } from "../../ui";
import { sayFirst } from "../chat/chat";

export const COPY = "Build an adjustable copy of this model, with settings for the sizes that matter. Measure it first, then compare your copy with the original and tell me how close it is.";

/** One button that opens a model to change it. `from` is print:JOB, design:NAME, template:ID or file:UPLOAD. */
export function ChangeModel({ from, label = "Change the model" }: { from: string; label?: string }) {
  const navigate = useNavigate();
  const [why, setWhy] = useState<string | null>(null);
  const open = useAction(async (say?: string) => {
    if (!why) {
      const a = await api<{ adjustable: boolean; why: string | null }>(`/api/maker/adjustable?from=${encodeURIComponent(from)}`);
      if (!a.adjustable) return setWhy(a.why);
    }
    const { chat } = await api<{ chat: string }>("/api/maker/open", { from });
    if (say) sayFirst(chat, say);
    await navigate({ to: "/chat/$chatId", params: { chatId: chat } });
  });
  return <>
    <Button icon={<PencilSimple size={20} aria-hidden />} busy={open.busy && !why} onClick={() => void open.run()}>{label}</Button>
    {!why && <ErrorNote>{open.error}</ErrorNote>}
    {why && <Sheet title="No settings to change" onClose={() => setWhy(null)}>
      <p>{why}</p><ErrorNote>{open.error}</ErrorNote>
      <div className="row"><Button kind="main" busy={open.busy} onClick={() => void open.run(COPY)}>Make an adjustable copy</Button>
        <Button disabled={open.busy} onClick={() => void open.run()}>Change it as it is</Button></div>
    </Sheet>}
  </>;
}
