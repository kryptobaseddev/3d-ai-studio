import { ArrowUp, Cube, Plus, Stop, X } from "@phosphor-icons/react";
import { useState } from "react";
import { api } from "../../lib/api";
import { useDraft } from "../../lib/draft";
import { isPhoto, modelFile } from "../../lib/files";
import { useAction } from "../../lib/hooks";
import { ErrorNote } from "../../ui";
import { ChatCost } from "../costs/ChatCost";
import { AddFiles } from "./AddFiles";
import { link, type Attachment } from "./chat";
import "./chat.css";

/** `draft` names the box, so what is typed in it stays until it is sent. */
interface Props { draft: string; placeholder: string; label: string; send: (text: string, attachments: Attachment[]) => Promise<unknown>; busy?: boolean; stop?: () => void; chat?: string }
const NONE: Attachment[] = [];
export function Composer({ draft, placeholder, label, send: post, busy, stop, chat }: Props) {
  const [text, setText] = useDraft(draft, "");
  const [files, setFiles] = useDraft<Attachment[]>(`${draft}-files`, NONE);
  const [adding, setAdding] = useState(false);
  const attach = useAction(async (list: FileList | File[]) => {
    for (const given of [...list]) {
      const f = isPhoto(given) ? given : await modelFile(given, true);
      const { attachment, kind } = await api<{ attachment: string; kind: string }>("/api/maker/attach", f);
      setFiles((o) => [...o, { id: attachment, photo: kind === "photo", name: f.name }]);
    }
  });
  const send = useAction(async () => {
    if (!text.trim() && !files.length) return;
    await post(text.trim(), files);
    setText(""); setFiles([]);
  });
  return <>
    <form className="composer" onSubmit={(e) => { e.preventDefault(); void send.run(); }}
      onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); void attach.run(e.dataTransfer.files); }}>
      <ErrorNote>{attach.error ?? send.error}</ErrorNote>
      {files.length > 0 && <ul className="attached">{files.map((f) => <li key={f.id}>{f.photo ? <img src={link(f)} alt={f.name} /> : <span><Cube size={18} aria-hidden />{f.name}</span>}
        <button type="button" aria-label={`Remove ${f.name}`} onClick={() => setFiles((o) => o.filter((x) => x !== f))}><X size={16} /></button></li>)}</ul>}
      <textarea aria-label={label} placeholder={placeholder} rows={1} value={text}
        onChange={(e) => setText(e.target.value)} onPaste={(e) => { if (e.clipboardData.files.length) { e.preventDefault(); void attach.run(e.clipboardData.files); } }}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && matchMedia("(hover: hover)").matches) { e.preventDefault(); void send.run(); } }} />
      <div className="composer-row">
        <button type="button" className="btn quiet" disabled={attach.busy} onClick={() => setAdding(true)}><Plus size={20} aria-hidden /><span>{attach.busy ? "Adding" : "Add a photo or model"}</span></button>
        {chat && <ChatCost chat={chat} />}
        {busy
          ? <button type="button" className="send" aria-label="Stop" onClick={() => stop?.()}><Stop size={20} weight="fill" /></button>
          : <button type="submit" className="send" aria-label="Send" disabled={send.busy || attach.busy || (!text.trim() && !files.length)}><ArrowUp size={22} weight="bold" /></button>}
      </div>
    </form>
    {adding && <AddFiles onClose={() => setAdding(false)} files={(l) => void attach.run(l)} add={(a) => setFiles((o) => [...o, a])} />}
  </>;
}

