import { ArrowUp, ChatCircleDots, Cube, NotePencil, Paperclip, Printer, Stop, X } from "@phosphor-icons/react";
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { api } from "../../lib/api";
import type { Feature } from "../../lib/feature";
import { go, useAction, useApi, useRoute } from "../../lib/hooks";
import { A, Button, ErrorNote, Sheet } from "../../ui";
import { Connect, type Status } from "./Connect";
import { Asks, History } from "./Asides";
import "./make.css";
import { useChat, type Item, type Model, type Param } from "./chat";

const Viewer = lazy(() => import("../../ui/Viewer"));
const IDEAS = ["A hook for headphones that clips on a 25 mm desk", "A box for 40 AA batteries with a sliding lid", "A name plate that says Juniper", "A small vase with a twist"];

function Make() {
  const chat = useChat();
  const { query } = useRoute();
  const { data: status, error: statusError, reload } = useApi<Status>("/api/maker/status");
  const [text, setText] = useState(query.get("say") ?? "");
  const models = chat.items.filter((i): i is Item & { type: "model" } => i.type === "model");
  const latest = models.at(-1);
  const [big, setBig] = useState(false);
  const end = useRef<HTMLDivElement>(null);
  const empty = chat.items.length === 0;
  useEffect(() => { if (query.has("say")) go("/", true); }, [query]);
  useEffect(() => { end.current?.scrollIntoView({ block: "end" }); }, [chat.items.length, chat.busy]);
  const off = !!status && !status.claude.connected;
  if (empty && !status && !statusError) return null;

  const composer = <Composer text={text} setText={setText} chat={chat} disabled={!!off} />;
  if (empty) return (
    <div className="make-start">
      <h1>What should we make?</h1>
      <p className="soft">Describe it, or add a photo or sketch. You get a model you can turn, tweak and print.</p>
      <Asks />
      {off ? <Connect only="claude" done={reload} /> : composer}
      {!off && <ul className="ideas">{IDEAS.map((i) => <li key={i}><button type="button" onClick={() => setText(i)}>{i}</button></li>)}</ul>}
      {off && <p className="soft">No key? <A to="/tools">Tools</A> and <A to="/prints">Prints</A> work without one.</p>}
      <History open={chat.open} />
    </div>
  );
  return (
    <div className={`make ${latest ? "with-model" : ""}`}>
      <section className="talk" aria-label="Chat">
        <div className="talk-top"><Button kind="quiet" icon={<NotePencil size={20} />} onClick={chat.fresh}>New chat</Button></div>
        <div className="lines" aria-live="polite">
          <Asks not={chat.id} />
          {chat.items.map((i) => <Line key={i.key} item={i} latest={i === latest} chat={chat} open={() => setBig(true)} />)}
          {chat.busy && <p className="working"><Cube size={20} aria-hidden /><span>{chat.working ?? "Thinking"}</span></p>}
          <ErrorNote>{chat.error}</ErrorNote>
          <div ref={end} />
        </div>
        {composer}
      </section>
      {latest && <aside className="stage" aria-label="Model"><Stage m={latest.model} chat={chat} /></aside>}
      {big && latest && <Sheet title="Your model" onClose={() => setBig(false)}><Stage m={latest.model} chat={chat} /></Sheet>}
    </div>
  );
}

const printUrl = (j: { upload: string; printer?: string; material?: string; goal?: string }) => {
  const q = new URLSearchParams({ upload: j.upload });
  for (const k of ["printer", "material", "goal"] as const) if (j[k]) q.set(k, k === "goal" ? j[k] : j[k].toUpperCase());
  return `/print?${q}`;
};

type Chat = ReturnType<typeof useChat>;

function Composer({ text, setText, chat, disabled }: { text: string; setText: (s: string) => void; chat: Chat; disabled: boolean }) {
  const [files, setFiles] = useState<{ id: string; name: string; url?: string }[]>([]);
  const attach = useAction(async (list: FileList | File[]) => {
    for (const f of list) {
      const { attachment } = await api<{ attachment: string }>("/api/maker/attach", f);
      setFiles((o) => [...o, { id: attachment, name: f.name, url: f.type.startsWith("image/") ? URL.createObjectURL(f) : undefined }]);
    }
  });
  const send = useAction(async () => {
    if (!text.trim() && !files.length) return;
    await chat.send(text.trim(), files.map((f) => f.id));
    setText(""); setFiles([]);
  });
  return (
    <form className="composer" onSubmit={(e) => { e.preventDefault(); void send.run(); }}
      onDragOver={(e) => e.preventDefault()} onDrop={(e) => { e.preventDefault(); if (!disabled) void attach.run(e.dataTransfer.files); }}>
      <ErrorNote>{attach.error ?? send.error}</ErrorNote>
      {files.length > 0 && <ul className="attached">{files.map((f) => <li key={f.id}>{f.url ? <img src={f.url} alt={f.name} /> : <span>{f.name}</span>}
        <button type="button" aria-label={`Remove ${f.name}`} onClick={() => setFiles((o) => o.filter((x) => x !== f))}><X size={16} /></button></li>)}</ul>}
      <textarea aria-label="What should we make?" placeholder={chat.items.length ? "Make it taller, round the corners" : "A stand for my phone that also holds a pen"} rows={1} value={text} disabled={disabled}
        onChange={(e) => setText(e.target.value)} onPaste={(e) => { if (e.clipboardData.files.length) { e.preventDefault(); void attach.run(e.clipboardData.files); } }}
        onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && matchMedia("(hover: hover)").matches) { e.preventDefault(); void send.run(); } }} />
      <div className="composer-row">
        <label className="btn quiet"><Paperclip size={20} aria-hidden /><span>{attach.busy ? "Adding" : "Photo or file"}</span><input type="file" multiple disabled={disabled || attach.busy} accept="image/*,.stl,.3mf,.glb" onChange={(e) => { if (e.target.files) void attach.run([...e.target.files]); e.target.value = ""; }} /></label>
        {chat.busy
          ? <button type="button" className="send" aria-label="Stop" onClick={() => void chat.stop()}><Stop size={20} weight="fill" /></button>
          : <button type="submit" className="send" aria-label="Send" disabled={disabled || send.busy || attach.busy || (!text.trim() && !files.length)}><ArrowUp size={22} weight="bold" /></button>}
      </div>
    </form>
  );
}

function Line({ item, latest, chat, open }: { item: Item; latest: boolean; chat: Chat; open: () => void }): ReactNode {
  const answer = useAction((yes: boolean) => chat.answer((item as Item & { type: "ask" }).ask, yes));
  switch (item.type) {
    case "user": return <div className="mine">{item.attachments.map((a) => a.url && <img key={a.name} src={a.url} alt={a.name} />)}{item.text && <p>{item.text}</p>}</div>;
    case "text": return <div className="theirs">{item.text.split(/\n{2,}/).map((p, i) => <p key={i}>{p}</p>)}</div>;
    case "model": return (
      <button type="button" className="model-line" onClick={open} disabled={!latest}>
        {item.model.preview ? <img src={item.model.preview} alt="" /> : <Cube size={32} />}
        <span><b>Version {item.model.version}</b>{item.model.size_mm && <small>{item.model.size_mm.map((n) => Math.round(n)).join(" x ")} mm</small>}</span>
      </button>);
    case "ask": return (
      <section className="card ask"><p>{item.text}</p>{item.cost && <p className="soft">Cost: {item.cost}</p>}
        {item.answer === undefined ? <div className="row"><Button kind="main" busy={answer.busy} onClick={() => void answer.run(true)}>Yes, go ahead</Button><Button disabled={answer.busy} onClick={() => void answer.run(false)}>No</Button></div>
          : <p className="soft">You said {item.answer ? "yes" : "no"}.</p>}<ErrorNote>{answer.error}</ErrorNote></section>);
    case "job": return <div><A className="btn main" to={printUrl(item)}><Printer size={20} />Get it ready to print</A></div>;
    case "error": return <ErrorNote>{item.text}</ErrorNote>;
  }
}

function Stage({ m, chat }: { m: Model; chat: Chat }) {
  const src = m.glb ?? m.stl;
  return <>
    <div className="stage-view">{src && <Suspense fallback={<div className="viewer-wait" />}><Viewer url={src} glb={!!m.glb} /></Suspense>}</div>
    {!!m.params?.length && <Sliders key={m.version} params={m.params} chat={chat} />}
    {!!m.checks?.length && <ul className="notes">{m.checks.map((c) => <li key={c}>{c}</li>)}</ul>}
    <div className="row">
      {m.upload && <A className="btn main" to={`/print?upload=${encodeURIComponent(m.upload)}`}><Printer size={20} />Print this</A>}
      {m.stl && <a className="btn" href={m.stl} download>Save the file</a>}
    </div>
  </>;
}

function Sliders({ params, chat }: { params: Param[]; chat: Chat }) {
  const [v, setV] = useState(() => Object.fromEntries(params.map((p) => [p.name, p.value])));
  const [changed, setChanged] = useState(false);
  const apply = useAction(async () => { await chat.adjust(v); setChanged(false); });
  return (
    <form className="sliders" onSubmit={(e) => { e.preventDefault(); void apply.run(); }}>
      {params.map((p) => (
        <label key={p.name}><span>{p.label}</span><output>{v[p.name]}{p.unit ? ` ${p.unit}` : ""}</output>
          <input type="range" min={p.min} max={p.max} step={p.step ?? "any"} value={v[p.name]} onChange={(e) => { setV((o) => ({ ...o, [p.name]: Number(e.target.value) })); setChanged(true); }} /></label>))}
      <ErrorNote>{apply.error}</ErrorNote>
      {changed && <Button kind="main" type="submit" busy={apply.busy || chat.busy}>Update the model</Button>}
    </form>
  );
}

export default { id: "make", title: "Make", path: "/", icon: ChatCircleDots, order: 1, Screen: Make, Settings: () => <Connect /> } satisfies Feature;
