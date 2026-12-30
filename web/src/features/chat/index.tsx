import { Cube, NotePencil, Printer } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { jobs } from "../../lib/schemas";
import { ApprovePrint } from "../prints/Approve";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Page, Sheet } from "../../ui";
import { Asks } from "./Asides";
import { useChat, type Item, type Model, type Param } from "./chat";
import { Composer } from "./Composer";
import { Using } from "./Connect";

const Viewer = lazy(() => import("../../ui/Viewer"));

export function Conversation({ id }: { id: string }) {
  const chat = useChat(id);
  const [text, setText] = useState("");
  const [big, setBig] = useState(false);
  const latest = newest(chat.items);
  if (chat.gone) return <Page title="That chat is gone"><p><Link to="/">Start a new one</Link></p></Page>;
  return (
    <div className={`make ${latest ? "with-model" : ""}`}>
      <section className="talk" aria-label="Chat">
        <div className="talk-top"><Link to="/" className="btn quiet"><NotePencil size={20} /><span>New design</span></Link><Using /></div>
        <Lines chat={chat} open={() => setBig(true)} />
        <Composer label="Ask for a change" placeholder="Ask for a change, like: make it taller" text={text} setText={setText} send={chat.send} busy={chat.busy} stop={() => void chat.stop()} />
      </section>
      {latest && <aside className="stage" aria-label="Model"><Stage m={latest.model} chat={chat} /></aside>}
      {big && latest && <Sheet title="Your model" onClose={() => setBig(false)}><Stage m={latest.model} chat={chat} /></Sheet>}
    </div>
  );
}

type Chat = ReturnType<typeof useChat>;
export const newest = (items: Item[]) => items.filter((i): i is Item & { type: "model" } => i.type === "model").at(-1);

/** Everything said and made so far, with the newest in view. */
export function Lines({ chat, open }: { chat: Chat; open: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const latest = newest(chat.items);
  const down = () => { box.current?.scrollTo({ top: box.current.scrollHeight }); };
  useEffect(down, [chat.items.length, chat.busy]);
  return (
    <div ref={box} className="lines" aria-live="polite" onLoadCapture={down}>
      <Asks not={chat.id} />
      {chat.items.map((i) => <Line key={i.key} item={i} latest={i === latest} chat={chat} open={open} />)}
      {chat.busy && <p className="working"><Cube size={20} aria-hidden /><span>{chat.working ?? "Thinking"}</span></p>}
      <ErrorNote>{chat.error}</ErrorNote>
    </div>
  );
}

function Line({ item, latest, chat, open }: { item: Item; latest: boolean; chat: Chat; open: () => void }): ReactNode {
  const answer = useAction((yes: boolean) => chat.answer((item as Item & { type: "ask" }).ask, yes));
  switch (item.type) {
    case "user": return <div className="mine">{item.attachments.map((a, i) => (a.url ? <img key={i} src={a.url} alt={a.name} /> : <p key={i}>{a.name}</p>))}{item.text && <p>{item.text}</p>}</div>;
    case "text": return <div className="theirs">{item.text.split(/\n{2,}/).map((p, i) => <p key={i}>{p}</p>)}</div>;
    case "model": return (
      <button type="button" className="model-line" onClick={open} disabled={!latest}>
        {item.model.preview ? <img src={item.model.preview} alt="" /> : <Cube size={32} />}
        <span><b>{latest ? "Your model" : "Earlier version"}</b>{item.model.size_mm && <small>{item.model.size_mm.map((n) => Math.round(n)).join(" x ")} mm</small>}</span>
      </button>);
    case "ask": return (
      <section className="card ask">{item.picture && <img src={item.picture} alt="The picture this is about" />}<p>{item.text}</p>{item.cost && <p className="soft">Cost: {item.cost}</p>}
        {item.answer === undefined ? <div className="row"><Button kind="main" busy={answer.busy} onClick={() => void answer.run(true)}>Yes, go ahead</Button><Button disabled={answer.busy} onClick={() => void answer.run(false)}>No</Button></div>
          : <p className="soft">You said {item.answer ? "yes" : "no"}.</p>}<ErrorNote>{answer.error}</ErrorNote></section>);
    case "job": return <div><Link className="btn" to="/prints/$job" params={{ job: item.job }}><Printer size={20} />See how it will print</Link></div>;
    case "print": return <Go job={item.job} ticket={item.ticket} />;
    case "picture": return <img className="picture" src={item.url} alt={item.text} title={item.text} />;
    case "error": return <ErrorNote>{item.text}</ErrorNote>;
  }
}

/** Claude can only ask. The print starts from this card, and only for a signed-in person. */
function Go({ job, ticket }: { job: string; ticket: string }) {
  const { data, refetch } = useQuery(jobs);
  const j = data?.jobs.find((x) => x.job === job);
  if (!data) return null;
  if (j?.waiting?.ticket === ticket) return <ApprovePrint job={j} ask={j.waiting} done={() => void refetch()} />;
  return <p className="soft">That print request is answered or too old. <Link to="/prints/$job" params={{ job }}>Open the job</Link></p>;
}

export function View({ m }: { m: Model }) {
  const src = m.glb ?? m.stl;
  return src ? <Suspense fallback={<div className="viewer-wait" />}><Viewer url={src} glb={!!m.glb} /></Suspense> : null;
}

export function Stage({ m, chat }: { m: Model; chat: Chat }) {
  return <>
    <div className="stage-view"><View m={m} /></div>
    {!!m.params?.length && <Sliders key={m.version} params={m.params} chat={chat} />}
    {!!m.checks?.length && <ul className="notes">{m.checks.map((c) => <li key={c}>{c}</li>)}</ul>}
    <div className="row">
      {m.upload && <Link className="btn main" to="/print" search={{ upload: m.upload }}><Printer size={20} />Print this</Link>}
      {m.stl && <a className="btn" href={m.stl} download>Save the file</a>}
      {m.color_3mf && <a className="btn" href={m.color_3mf} download>Save it in colour</a>}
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
