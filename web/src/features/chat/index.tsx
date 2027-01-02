import { TextPart } from "@tanstack/ai-react/ui";
import { ArrowCounterClockwise, CircleNotch, ClockCounterClockwise, Cube, NotePencil, PaintBrush, Printer, SlidersHorizontal } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";
import { useEffect, useReducer, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { jobs } from "../../lib/schemas";
import { ApprovePrint } from "../prints/Approve";
import { useAction } from "../../lib/hooks";
import { useSeen } from "../../lib/notify";
import { Button, ErrorNote, Page, Sheet } from "../../ui";
import { Asks } from "./Asides";
import { COPY } from "../tools/ChangeModel";
import { KIND } from "../../ui/Kind";
import { Controls } from "../tools/Controls";
import { useChat, type Chat, type Item, type Model } from "./chat";
import { Composer } from "./Composer";
import { Using } from "./Connect";
import { FoundCard } from "./FoundCard";
import { modelsOf, Preview } from "./Preview";
import { Learned, ShowCard } from "./ShowCard";
import { setDock } from "./dockState";
import { useDials, type Dials } from "./useDials";

export function Conversation({ id }: { id: string }) {
  const [n, again] = useReducer((x: number) => x + 1, 0);
  return <Open key={`${id} ${n}`} id={id} again={again} />;
}

function Open({ id, again }: { id: string; again: () => void }) {
  const chat = useChat(id, again, id);
  const [big, setBig] = useState(false);
  const [picked, setPicked] = useState<number | null>(null);
  const now = modelsOf(chat.items).at(-1);
  if (chat.gone) return <Page title="That chat isn't here"><div className="row"><Link className="btn main" to="/chats">See your chats</Link><Link className="btn" to="/">Start a new one</Link></div></Page>;
  const view = <Preview chat={chat} picked={picked} unpick={() => setPicked(null)} more={!big && <Change open={() => setBig(true)} />} />;
  return (
    <div className={`make ${now ? "with-model" : ""}`}>
      <section className="talk" aria-label="Chat">
        <div className="talk-top"><div className="row"><Link to="/" className="btn quiet"><NotePencil size={20} /><span>New design</span></Link><Link to="/chats" className="btn quiet"><ClockCounterClockwise size={20} /><span>Chats</span></Link></div><Using /></div>
        <Lines chat={chat} pick={(v) => setPicked(v === now?.version ? null : v)} />
        <Composer label="Ask for a change" placeholder="Ask for a change, like: make it taller" draft={id} chat={id} send={chat.send} busy={chat.busy} stop={() => void chat.stop()} />
      </section>
      {now && <aside className="stage" aria-label="Model">{!big && view}
        <Options m={now} chat={chat} /></aside>}
      {big && now && <Sheet title="Your model" onClose={() => setBig(false)}>{view}<Options m={now} chat={chat} /></Sheet>}
    </div>
  );
}

/** Where there is no room for the settings beside the model, this opens them. */
export const Change = ({ open }: { open: () => void }) => <Button className="stage-more" icon={<SlidersHorizontal size={20} />} aria-label="Change, print or save" onClick={open}>Change</Button>;

/** Everything said and made so far, with the newest in view unless someone scrolled up to read. */
export function Lines({ chat, pick }: { chat: Chat; pick: (version: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const stay = useRef(true);
  const models = modelsOf(chat.items), asked = chat.items.findLastIndex((i) => i.type === "user");
  const down = () => { if (stay.current) box.current?.scrollTo({ top: box.current.scrollHeight }); };
  useEffect(() => { stay.current = true; down(); }, [asked]);
  useEffect(down, [chat.items, chat.busy]);
  useSeen(`chat:${chat.id}`, `${chat.busy} ${chat.items.filter((i) => i.type === "ask" || i.type === "print").length}`);
  return (
    <div ref={box} className="lines" aria-live="polite" onLoadCapture={down} onScroll={(e) => { const b = e.currentTarget; stay.current = b.scrollHeight - b.scrollTop - b.clientHeight < 80; }}>
      <Asks not={chat.id} />
      {chat.items.map((i, n) => <Line key={i.key} item={i} over={n < asked} models={models} chat={chat} pick={pick} />)}
      {chat.busy && <p className="working"><Cube size={20} aria-hidden /><span>{chat.working ?? "Thinking"}</span></p>}
      {chat.cut && <Cut chat={chat} />}
      <ErrorNote>{chat.error}</ErrorNote>
    </div>
  );
}

/** An answer that a restart cut off a while ago, or more than once, waits for a person. */
function Cut({ chat }: { chat: Chat }) {
  const go = useAction(chat.carryOn);
  return <div className="card"><p>The last answer was cut off.</p><ErrorNote>{go.error}</ErrorNote><div><Button kind="main" busy={go.busy} onClick={() => void go.run()}>Finish it</Button></div></div>;
}

/** Answers are Markdown. Links open beside the app, and a picture can only come from the app itself. */
const WORDS = {
  a: ({ href, children }: ComponentProps<"a">) => <a href={href} target="_blank" rel="noreferrer">{children}</a>,
  img: ({ alt }: ComponentProps<"img">) => <>{alt}</>,
};

function Line({ item, over, models, chat, pick }: { item: Item; over: boolean; models: Model[]; chat: Chat; pick: (version: number) => void }): ReactNode {
  const answer = useAction((yes: boolean) => chat.answer((item as Item & { type: "ask" }).ask, yes));
  switch (item.type) {
    case "user": return <div className="mine">{item.attachments.map((a, i) => (a.url ? <img key={i} src={a.url} alt={a.name} /> : <p key={i} className="file"><Cube size={18} aria-hidden />{a.name}</p>))}{item.text && <p>{item.text}</p>}</div>;
    case "text": return <TextPart content={item.text} role="assistant" className="theirs" components={WORDS} />;
    case "model": { const latest = item.model === models.at(-1); return (
      <button type="button" className="model-line" onClick={() => pick(item.model.version)}>
        {item.model.preview ? <img src={item.model.preview} alt="" /> : <Cube size={32} />}
        <span><b>{latest ? "Your model" : "Earlier version"}</b>{item.model.size_mm && <small>{item.model.size_mm.map((n) => Math.round(n)).join(" x ")} mm</small>}</span>
      </button>); }
    case "show": return <ShowCard show={item.show} over={over} chat={chat} models={models} />;
    case "learned": return <Learned text={item.text} />;
    case "ask": return (
      <section className="card ask">{item.picture && <img src={item.picture} alt="The picture this is about" />}<p>{item.text}</p>{item.cost && <p className="soft">Cost: {item.cost}</p>}
        {item.answer === undefined ? <div className="row"><Button kind="main" busy={answer.busy} onClick={() => void answer.run(true)}>Yes, go ahead</Button><Button disabled={answer.busy} onClick={() => void answer.run(false)}>No</Button></div>
          : <p className="soft">You said {item.answer ? "yes" : "no"}.</p>}<ErrorNote>{answer.error}</ErrorNote></section>);
    case "found": return <FoundCard found={item.found} over={over} chat={chat} />;
    case "plate": return (
      <Link className="model-line" to="/plate/$id" params={{ id: item.plate }} onClick={() => setDock({ carry: chat.id })}><img src={item.url} alt="" /><span><b>{item.name}</b><small>Open the plate</small></span></Link>);
    case "job": return <div><Link className="btn" to="/prints/$job" params={{ job: item.job }}><Printer size={20} />See how it will print</Link></div>;
    case "print": return <Go job={item.job} last={chat.items.findLast((i) => i.type === "print" && i.job === item.job) === item} />;
    case "picture": return <img className="picture" src={item.url} alt={item.text} title={item.text} />;
    case "error": return <ErrorNote>{item.text}</ErrorNote>;
  }
}

/** Claude can only ask. The print starts from this card, and only for a signed-in person. */
function Go({ job, last }: { job: string; last: boolean }) {
  const { data, refetch } = useQuery(jobs);
  const j = data?.jobs.find((x) => x.job === job);
  if (!data) return null;
  if (last && j?.waiting) return <ApprovePrint job={j} ask={j.waiting} done={() => void refetch()} />;
  return <p className="soft">That print request is answered or too old. <Link to="/prints/$job" params={{ job }}>Open the job</Link></p>;
}

/** What can be changed on the model, and what to do with it. Only the settings scroll: the model above and the buttons below stay. */
export const Options = ({ m, chat }: { m: Model; chat: Chat }) => <Opts key={m.name} m={m} chat={chat} />;
function Opts({ m, chat }: { m: Model; chat: Chat }) {
  const d = useDials(m, chat);
  return <>
    <div className="opts">
      <Sliders d={d} m={m} chat={chat} />
      {!!m.checks?.length && <ul className="notes">{m.checks.map((c) => <li key={c}>{c}</li>)}</ul>}
    </div>
    <div className="row opts-do">
      {m.upload && <Link className="btn main" to="/print" search={{ upload: m.upload }}><Printer size={20} />Print this</Link>}
      {m.stl && <Link className="btn" to="/plate" search={{ from: `design:${chat.id}` }} onClick={() => setDock({ carry: chat.id })}><PaintBrush size={20} />Paint and arrange</Link>}
      {(m.color_3mf ?? m.stl) && <a className="btn" href={m.color_3mf ?? m.stl} download>Save the file</a>}
      <Undo d={d} chat={chat} />
    </div>
  </>;
}

/** Says that the model is following, and offers the way back. `of`: only these settings. */
export function Undo({ d, chat, of }: { d: Dials; chat: Chat; of?: string[] }) {
  const mine = d.changed.filter((n) => !of || of.includes(n));
  if (!d.busy && !mine.length) return null;
  return <span className="undo">{d.busy && <span className="soft" role="status"><CircleNotch className="spin" size={16} aria-hidden />Updating</span>}
    {mine.length > 0 && <Button kind="quiet" icon={<ArrowCounterClockwise size={18} />} disabled={chat.busy} onClick={() => d.undo(mine)}>Undo changes</Button>}</span>;
}

/** The model's settings, changing it as they move. A plain shape has none, and says so. */
function Sliders({ d, m, chat }: { d: Dials; m: Model; chat: Chat }) {
  const params = d.params;
  if (!params.length) return m.adjustable?.why ? (
    <div className="plain-shape"><p className="soft">{m.adjustable.why}</p>
      <Button disabled={chat.busy} onClick={() => void chat.send(COPY, [])}>{KIND.copy}</Button></div>) : null;
  return (
    <form className="sliders" aria-busy={d.busy} onSubmit={(e) => e.preventDefault()}>
      <fieldset disabled={chat.busy}><Controls params={params} value={d.values} onChange={d.move} /></fieldset>
      <ErrorNote>{d.error}</ErrorNote>
    </form>
  );
}
