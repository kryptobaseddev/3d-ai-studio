import { CaretRight, MagnifyingGlass, Printer, Shapes, UploadSimple, X } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { duration } from "../../lib/text";
import { jobs, printers, type Found, type Saved } from "../../lib/schemas";
import { Button, ErrorNote, Sheet } from "../../ui";
import { Asks, Recent } from "../chat/Asides";
import { begin as startChat, type Attachment } from "../chat/chat";
import { Composer } from "../chat/Composer";
import { Connect, status } from "../chat/Connect";
import { ConnectPrinter, describe, nearby } from "../printers/Connect";
import { useLive } from "../printers/live";
import { ApprovePrint } from "../prints/Approve";
import { FILES, useUpload } from "../prints/upload";
import "./home.css";

const IDEAS = ["A hook that clips on my desk for headphones", "A box for 40 AA batteries", "A name plate that says Juniper"];

export function Home({ start }: { start?: string }) {
  const navigate = useNavigate();
  const { data: maker } = useQuery(status);
  const { data: work, refetch } = useQuery({ ...jobs, refetchInterval: 15_000 });
  const [text, setText] = useState(start ?? "");
  const [held, setHeld] = useState<{ text: string; files: Attachment[] }>();
  const up = useUpload();
  const begin = async (t: string, files: Attachment[]) => navigate({ to: "/chat/$chatId", params: { chatId: await startChat(t, files) } });
  const send = async (t: string, files: Attachment[]) => {
    if (maker?.claude.connected === false) { setHeld({ text: t, files }); throw new Error("Connect Claude first. What you wrote is kept."); }
    await begin(t, files);
  };
  return (
    <div className="page home">
      <h1>What do you want to print?</h1>
      {work?.jobs.filter((j) => j.waiting).map((j) => <ApprovePrint key={j.waiting!.ticket} job={j} ask={j.waiting!} done={() => void refetch()} />)}
      <Asks />
      <section className="stack" aria-label="Describe it">
        <Composer label="Describe what you want" placeholder="Describe it, or add a photo of it" text={text} setText={setText} send={send} />
        <ul className="ideas">{IDEAS.map((i) => <li key={i}><button type="button" onClick={() => setText(i)}>{i}</button></li>)}</ul>
      </section>
      <section className="ways" aria-label="Other ways to start">
        <Link to="/find" className="way"><MagnifyingGlass size={28} aria-hidden /><span><b>Find a model</b><small>Thousands of free ones, made by other people</small></span><CaretRight size={20} aria-hidden /></Link>
        <Link to="/tools" className="way"><Shapes size={28} aria-hidden /><span><b>Use a template</b><small>Boxes, hooks, name signs. Fill in your sizes and words</small></span><CaretRight size={20} aria-hidden /></Link>
        <label className="way"><UploadSimple size={28} aria-hidden /><span><b>{up.busy ? "Opening it" : "Open a file"}</b><small>A 3MF or STL you already have</small></span><CaretRight size={20} aria-hidden />
          <input type="file" accept={FILES} disabled={up.busy} onChange={(e) => void up.run(e.target.files?.[0])} /></label>
      </section>
      <ErrorNote>{up.error}</ErrorNote>
      <Mine />
      <Recent />
      {held && <Sheet title="Connect Claude" onClose={() => setHeld(undefined)}><Connect only="claude" done={() => void begin(held.text, held.files)} /></Sheet>}
    </div>
  );
}

/** Your printers at a glance, or the shortest way to connect the first one. */
function Mine() {
  const { data } = useQuery(printers);
  if (!data) return null;
  if (!data.printers.length) return <First />;
  return <section className="stack"><h2>Your printers</h2><div className="mine-list">{data.printers.map((p) => <Now key={p.name} p={p} />)}</div></section>;
}

function Now({ p }: { p: Saved }) {
  const { live: s, error } = useLive(p.name);
  const line = error ? "Can't reach it right now" : !s ? "Checking" : s.busy ? `${s.state === "PAUSE" ? "Paused at" : "Printing,"} ${s.progress_percent ?? 0}%${s.minutes_left ? `, ${duration(s.minutes_left)} left` : ""}` : s.state_text;
  return (
    <Link to="/printers" className="way"><Printer size={28} aria-hidden /><span><b>{p.name}</b><small>{s?.problems.length ? "Needs a look" : line}</small>
      {s?.busy && <progress max={100} value={s.progress_percent ?? 0} aria-label={`${p.name} progress`} />}</span><CaretRight size={20} aria-hidden /></Link>
  );
}

const LATER = "printer-later";
function First() {
  const [later, setLater] = useState(() => localStorage.getItem(LATER) === "1");
  const { data: found, isFetching } = useQuery({ ...nearby, enabled: !later });
  const [open, setOpen] = useState<Found | true>();
  const fresh = found?.filter((x) => !x.saved) ?? [];
  if (later && !open) return null;
  return (
    <section className="card">
      <div className="first-head"><div><h2>{fresh.length ? `Found ${fresh.length === 1 ? "your printer" : `${fresh.length} printers`}` : "Connect your printer"}</h2>
        <p className="soft">{fresh.length ? "Connect it to see what it is printing and what filament is loaded." : isFetching ? "Looking on your network now." : "None answered yet. Check that it is on and on the same network, or type its address."}</p></div>
        <Button kind="quiet" icon={<X size={20} aria-label="Not now" />} onClick={() => { localStorage.setItem(LATER, "1"); setLater(true); }} /></div>
      {fresh.map((x) => <button key={x.serial} type="button" className="found" onClick={() => setOpen(x)}><Printer size={28} aria-hidden /><span><b>{x.name}</b><small>{describe(x)}</small></span></button>)}
      {!fresh.length && !isFetching && <div><Button onClick={() => setOpen(true)}>Connect a printer</Button></div>}
      {open && <ConnectPrinter start={open === true ? undefined : open} onClose={() => setOpen(undefined)} />}
    </section>
  );
}
