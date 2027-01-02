import { CaretRight, MagnifyingGlass, Shapes, UploadSimple, X } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { saveDraft } from "../../lib/draft";
import { useMay } from "../../lib/hooks";
import { jobs, now, type Found } from "../../lib/schemas";
import { ModelInput } from "../../lib/upload";
import { Button, ErrorNote, Sheet } from "../../ui";
import { Asks } from "../chat/Asides";
import { begin as startChat, type Attachment } from "../chat/chat";
import { Recent } from "../chat/Chats";
import { Composer } from "../chat/Composer";
import { Connect, status } from "../chat/Connect";
import { ConnectPrinter, FoundRow, nearby } from "../printers/Connect";
import { CutOff } from "../printers/CutOff";
import { PrinterRow } from "../printers/Printing";
import { Running } from "../printers/Running";
import { ApprovePrint } from "../prints/Approve";
import { useUpload } from "../prints/upload";
import "./home.css";

const IDEAS = ["A hook that clips on my desk for headphones", "A box for 40 AA batteries", "A name plate that says Juniper"];

export function Home({ start }: { start?: string }) {
  const navigate = useNavigate();
  const may = useMay();
  const { data: live } = useQuery(now);
  const { data: maker } = useQuery(status);
  const { data: work, refetch } = useQuery({ ...jobs, refetchInterval: 15_000 });
  useEffect(() => { if (start) saveDraft("new", start); }, [start]);
  const [held, setHeld] = useState<{ text: string; files: Attachment[] }>();
  const up = useUpload();
  const begin = async (t: string, files: Attachment[]) => navigate({ to: "/chat/$chatId", params: { chatId: await startChat(t, files) } });
  const send = async (t: string, files: Attachment[]) => {
    if (maker?.claude.connected === false) {
      if (!may("admin")) throw new Error("Claude isn't connected yet. Ask an admin to connect it.");
      setHeld({ text: t, files }); throw new Error("Connect Claude first. What you wrote is kept."); }
    await begin(t, files);
  };
  return (
    <div className="page home">
      <h1>What do you want to print?</h1>
      <CutOff />
      {work?.jobs.filter((j) => j.waiting).map((j) => <ApprovePrint key={j.waiting!.ticket} job={j} ask={j.waiting!} done={() => void refetch()} />)}
      {live?.printers.filter((p) => p.busy).map((p) => <Running key={p.name} name={p.name} />)}
      <Asks />
      {may("chat") && <section className="stack" aria-label="Describe it">
        <Composer label="Describe what you want" placeholder="Describe it, or add a photo of it" draft="new" send={send} />
        <ul className="ideas">{IDEAS.map((i) => <li key={i}><button type="button" onClick={() => saveDraft("new", i)}>{i}</button></li>)}</ul>
      </section>}
      <section className="ways" aria-label="Other ways to start">
        <Link to="/find" className="way"><MagnifyingGlass size={28} aria-hidden /><span><b>Find a model</b></span><CaretRight size={20} aria-hidden /></Link>
        <Link to="/library" search={{ tab: "templates" }} className="way"><Shapes size={28} aria-hidden /><span><b>Use a template</b></span><CaretRight size={20} aria-hidden /></Link>
        <label className="way"><UploadSimple size={28} aria-hidden /><span><b>{up.busy ? "Opening it" : "Open a file"}</b></span><CaretRight size={20} aria-hidden />
          <ModelInput run={up.run} disabled={up.busy} /></label>
      </section>
      <ErrorNote>{up.error}</ErrorNote>{up.sheet}
      <Mine />
      <Recent />
      {held && <Sheet title="Connect Claude" onClose={() => setHeld(undefined)}><Connect only="claude" done={() => void begin(held.text, held.files)} /></Sheet>}
    </div>
  );
}

/** The printers that aren't printing, or the shortest way to connect the first one. */
function Mine() {
  const { data } = useQuery(now);
  const may = useMay();
  if (!data) return null;
  if (!data.printers.length) return may("admin") ? <First /> : null;
  const idle = data.printers.filter((p) => !p.busy);
  return idle.length ? <section className="stack"><h2>Your printers</h2><div className="mine-list">{idle.map((p) => <PrinterRow key={p.name} p={p} />)}</div></section> : null;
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
        {!fresh.length && <p className="soft" role="status">{isFetching ? "Looking on your network" : "None found"}</p>}</div>
        <Button kind="quiet" icon={<X size={20} aria-label="Not now" />} onClick={() => { localStorage.setItem(LATER, "1"); setLater(true); }} /></div>
      {fresh.map((x) => <FoundRow key={x.serial} x={x} pick={setOpen} />)}
      {!fresh.length && !isFetching && <div><Button onClick={() => setOpen(true)}>Connect a printer</Button></div>}
      {open && <ConnectPrinter start={open === true ? undefined : open} onClose={() => setOpen(undefined)} />}
    </section>
  );
}
