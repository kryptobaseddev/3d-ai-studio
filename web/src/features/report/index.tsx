import { ArrowLeft, ArrowSquareOut, Copy, DownloadSimple, Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { z } from "zod";
import { api, brand, call, load } from "../../lib/api";
import { saveDraft, useDraft } from "../../lib/draft";
import { useAction } from "../../lib/hooks";
import { ago, browser } from "../../lib/text";
import { Button, Choices, ErrorNote, Field, Page, Skeleton, Switch } from "../../ui";
import { asText, begin, boxes, FACTS, fill, FORMS, LABEL, link, long, type Draft, type Kind, type Values } from "./link";
import "./report.css";

const Details = z.object({ version: z.string(), where: z.string(), printer: z.string(), details: z.string() });
const Found = z.object({ found: z.array(z.object({ box: z.string(), looks: z.string() })) });
type Found = z.infer<typeof Found>["found"];
const Row = z.object({ id: z.string(), agent: z.string(), at: z.number(), kind: z.enum(["problem", "idea"]), add: z.boolean(), v: z.record(z.string(), z.string()) });
type Row = z.infer<typeof Row>;
const prepared = load("/api/report/prepared", z.object({ waiting: z.array(Row) }));

const NEW: Draft = { kind: "problem", look: false, add: true, got: false, v: {} };
const MOST_LONG = 4500;               // four of these and the short ones are what the server looks at in one go
const SHORT = new Set(["title", ...FORMS.problem.short]);

/** Copies without waiting, so it also works on a plain http address, and just before another tab opens. */
function copy(text: string): boolean {
  const box = document.createElement("textarea"), was = document.activeElement as HTMLElement | null;
  box.value = text;
  box.style.cssText = "position:fixed;inset:0 auto auto 0;opacity:0;font-size:16px";
  document.body.append(box);
  box.select();
  let ok = false;
  try { ok = document.execCommand("copy"); } catch { /* not allowed here */ }
  box.remove();
  was?.focus({ preventScroll: true });
  return ok;
}
const FILE = `${brand.name.toLowerCase()}-report.txt`;
function save(text: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
  a.download = FILE;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}
type Took = "copied" | "saved";
const take = (text: string): Took => (copy(text) ? "copied" : (save(text), "saved"));

/** The person's own report, or one an agent prepared. Each has a draft of its own, so neither can change the other. */
export const Report = ({ prepared: id }: { prepared?: string }) => (id ? <FromAgent key={id} id={id} /> : <Write />);

function FromAgent({ id }: { id: string }) {
  const { data, error, isFetching } = useQuery(prepared);
  const kept = useRef<Row>(undefined);             // it leaves the list when it was opened on GitHub, and the last page still needs it
  kept.current ??= data?.waiting.find((r) => r.id === id);
  if (kept.current) return <Write from={kept.current} />;
  return <Page title="Prepared report">{isFetching ? <Skeleton rows={1} /> : <>
    {error ? <ErrorNote>{error.message}</ErrorNote> : <p>This report isn't here any more. It was opened on GitHub, deleted, or older than 30 days.</p>}
    <div><Link to="/report" className="btn">Write one yourself</Link></div></>}</Page>;
}

function Waiting({ gone }: { gone: () => void }) {
  const { data } = useQuery(prepared);
  return data?.waiting.length ? <section className="card report"><h2>Prepared by your agents</h2><ul className="report-list">{data.waiting.map((r) => <Line key={r.id} r={r} gone={gone} />)}</ul></section> : null;
}
function Line({ r, gone }: { r: Row; gone: () => void }) {
  const qc = useQueryClient();
  const [sure, setSure] = useState(false);
  const drop = useAction(async () => { await api("/api/report/delete", { id: r.id }); saveDraft(`report-${r.id}`, ""); await qc.invalidateQueries(prepared); gone(); });
  return <li>
    <div><b>{r.v.title}</b><small className="soft">{r.kind === "idea" ? "Idea" : "Problem"}, "{r.agent}", {ago(r.at)}</small></div>
    <div className="row">{sure ? <><Button kind="danger" busy={drop.busy} onClick={() => void drop.run()}>Delete it</Button><Button kind="quiet" onClick={() => setSure(false)}>Keep it</Button></>
      : <><Link to="/report" search={{ prepared: r.id }} className="btn" aria-label={`Open ${r.v.title}`}>Open</Link><Button kind="quiet" icon={<Trash size={20} aria-hidden />} aria-label={`Delete ${r.v.title}`} onClick={() => setSure(true)} /></>}</div>
    <ErrorNote>{drop.error}</ErrorNote>
  </li>;
}

/** Nothing here reaches GitHub, or anyone, before the button on the last step is pressed. */
function Write({ from }: { from?: Row }) {
  const key = from ? `report-${from.id}` : "report", by = from && `Prepared by your agent "${from.agent}"`;
  const qc = useQueryClient(), go = useNavigate();
  const [d, set] = useDraft<Draft>(key, from ? begin(from) : NEW);
  // GitHub was opened, so it need not wait any longer. If this fails it stays in the list, where they can delete it
  const clear = () => { saveDraft(key, ""); if (from) void api("/api/report/delete", { id: from.id }).then(() => qc.invalidateQueries(prepared), () => {}); };
  const [sent, setSent] = useState<Sent | null>(null);
  const [getting, setGetting] = useState(false);
  const checked = useRef<{ text: string; found: Found | null } | null>(null);
  const head = useRef<HTMLHeadingElement>(null);
  const toHead = () => setTimeout(() => head.current?.focus());
  const put = (n: string, text: string) => set((o) => ({ ...o, v: { ...o.v, [n]: text } }));

  const getFacts = () => call(Details, "/api/report", undefined, { signal: AbortSignal.timeout(20_000) })
    .then((facts): Values => ({ ...facts, browser: browser(navigator.userAgent) }), () => null);
  const next = async () => {
    setGetting(true);
    const facts = d.kind === "problem" && d.add && !d.got ? await getFacts() : null;
    checked.current = await check(boxes(fill(d, facts)));
    set((o) => ({ ...fill(o, facts), look: true }));
    setGetting(false);
  };
  const again = async () => { setGetting(true); const facts = await getFacts(); set((o) => fill(o, facts)); setGetting(false); };

  if (sent) return <Done sent={sent} clear={clear} again={() => { if (from && !sent.blocked) { void go({ to: "/report" }); return; } checked.current = null; setSent(null); toHead(); }} />;
  if (d.look) return <Look d={d} by={by} put={put} checked={checked} retry={again} getting={getting} back={() => { set((o) => ({ ...o, look: false })); toHead(); }}
    drop={() => set((o) => ({ ...o, add: false, got: false, v: Object.fromEntries(Object.entries(o.v).filter(([n]) => !FACTS.includes(n))) }))} done={(s) => { setSent(s); if (!s.blocked) clear(); }} />;
  return (
    <Page title={d.kind === "problem" ? "Report a problem" : "Share an idea"} headRef={head} intro={by} action={from && <Link to="/report" className="btn quiet"><ArrowLeft size={20} aria-hidden /><span>Back</span></Link>}>
      {!from && <Waiting gone={toHead} />}
      <form className={from ? "card report tall" : "card report"} onSubmit={(e) => { e.preventDefault(); void next(); }}>
        <Choices label="What is it?" value={d.kind} options={[{ value: "problem", label: "Problem" }, { value: "idea", label: "Idea" }]}
          onChange={(kind) => set((o) => { const { title: _, ...v } = o.v; return { ...o, kind, v }; })} />
        {FORMS[d.kind].long.filter((n) => n !== "details").map((n) => <Box key={n} name={n} kind={d.kind} value={d.v[n] ?? ""} put={put} tall={!!from} />)}
        {d.kind === "problem" && <fieldset className="bare" disabled={getting}><Switch label={`Add details from ${brand.name}`} checked={d.add} onChange={(add) => set((o) => ({ ...o, add }))} /></fieldset>}
        {from && long(d.kind, d.v) && <Long />}
        <div><Button kind="main" type="submit" disabled={getting}>{getting ? "Getting it ready" : "See what will be public"}</Button></div>
      </form>
    </Page>
  );
}

const Long = () => <p><b>This is a long text. Read it to the end.</b></p>;

/** tall: as high as its text, so nothing can be out of sight further down in it. The style does that, and this where a browser doesn't know field-sizing. */
function useTall(tall: boolean | undefined, value: string) {
  const ref = useRef<HTMLTextAreaElement>(null);
  const fit = () => { const e = ref.current; if (!e || !tall) return; e.style.height = "auto"; if (e.scrollHeight > e.clientHeight) e.style.height = `${e.scrollHeight + e.offsetHeight - e.clientHeight}px`; };
  useLayoutEffect(fit, [tall, value]);
  useEffect(() => {
    if (!tall) return;
    let was = 0;
    const o = new ResizeObserver(([e]) => { const w = e!.contentRect.width; if (w !== was) { was = w; fit(); } });
    o.observe(ref.current!);
    void document.fonts.ready.then(fit);
    return () => o.disconnect();
  }, [tall]);
  return ref;
}

function Box({ name, kind, value, put, tall }: { name: string; kind: Kind; value: string; put: (n: string, v: string) => void; tall?: boolean }) {
  const ref = useTall(tall, value);
  const must = name === "title" || FORMS[kind].must.includes(name);
  // spaces alone are no answer: they go when the box is left, and then the browser asks for one
  const p = { value, required: must, placeholder: must || FACTS.includes(name) ? undefined : "Optional", onBlur: () => value !== value.trim() && put(name, value.trim()) };
  return <div className="stack"><Field label={LABEL[name]!}>{(id) => SHORT.has(name)
    // one line on GitHub, but here it must all be in sight, so it wraps
    ? <textarea ref={ref} id={id} rows={2} maxLength={200} {...p} onChange={(e) => put(name, e.target.value.replace(/\s*\n\s*/g, " "))} />
    : <textarea ref={ref} id={id} rows={name === "details" ? 6 : 3} maxLength={MOST_LONG} {...p} onChange={(e) => put(name, e.target.value)} />}</Field>{value.length >= MOST_LONG && <p role="status">This box is full.</p>}</div>;
}

/** Asks our own server if this seems to hold something private. It keeps nothing. No answer (null) is a reason to warn too. */
async function check(b: Values) {
  return { text: JSON.stringify(b), found: await call(Found, "/api/report/look", { boxes: b }, { signal: AbortSignal.timeout(10_000) }).then((r) => r.found, () => null) };
}

function useHeading() {
  const ref = useRef<HTMLHeadingElement>(null);
  useEffect(() => { ref.current?.focus({ preventScroll: true }); scrollTo(0, 0); }, []);
  return ref;
}

interface LookProps {
  d: Draft; by?: string; put: (n: string, v: string) => void; checked: { current: { text: string; found: Found | null } | null };
  getting: boolean; retry: () => void; back: () => void; drop: () => void; done: (s: Sent) => void;
}
function Look({ d, by, put, checked, getting, retry, back, drop, done }: LookProps) {
  const head = useHeading();
  const v = boxes(d), text = JSON.stringify(v), { url, rest } = link(brand.repo, d.kind, v);
  const [warned, setWarned] = useState(() => (checked.current?.text === text && !clean(checked.current.found) ? checked.current : null));
  const [checking, setChecking] = useState(false);
  const [said, setSaid] = useState("");
  const status = useRef<HTMLParagraphElement>(null);
  const now = useRef(text);
  now.current = text;
  const warning = warned?.text === text ? warned : null;

  const open = async (e: FormEvent) => {
    e.preventDefault();
    if (checked.current?.text !== text) {
      setChecking(true);
      const c = await check(v);
      setChecking(false);
      if (now.current !== text) return;                   // changed in the meantime: they press again
      checked.current = c;
    }
    if (!clean(checked.current!.found) && !warning) { setWarned(checked.current); return; }
    const took = rest ? take(rest) : null;
    const tab = window.open(url, "_blank");
    if (tab) tab.opener = null;
    done({ kind: d.kind, v, url, rest, took, blocked: !tab });
  };
  return (
    <Page title="This will be public" headRef={head} intro={by} action={<Button kind="quiet" icon={<ArrowLeft size={20} aria-hidden />} onClick={back}>Back</Button>}>
      <form className="card report tall" onSubmit={(e) => void open(e)}>
        <Box name="title" kind={d.kind} value={v.title!} put={put} tall />
        {FORMS[d.kind].long.filter((n) => n !== "details").map((n) => <Box key={n} name={n} kind={d.kind} value={v[n]!} put={put} tall />)}
        {d.kind === "problem" && d.add && <>
          <div className="report-facts"><h2>Details from {brand.name}</h2><Button disabled={getting} onClick={() => { drop(); setSaid("The details are removed."); status.current?.focus(); }}>Remove details</Button></div>
          {!d.got && <><ErrorNote>The details could not be loaded. You can send the report without them.</ErrorNote><div><Button disabled={getting} onClick={retry}>Try again</Button></div></>}
          {FACTS.map((n) => <Box key={n} name={n} kind={d.kind} value={v[n]!} put={put} tall />)}
        </>}
        {rest && <div className="stack"><p>This is too long for one link. The end is copied when you press the button. On GitHub, paste it at the end of "{LABEL[FORMS[d.kind].last]}".</p>
          <details><summary>What you will paste</summary><pre tabIndex={0}>{rest}</pre></details></div>}
        {warning && <div className="report-warn" role="alert"><p><b>{warning.found ? "This may hold something private" : "This could not be checked for private things"}</b></p>
          {warning.found ? <ul>{warning.found.map((f) => <li key={f.box + f.looks}>{LABEL[f.box]!.replace("?", "")}: {f.looks}</li>)}</ul> : <p>Read it through once more before you go on.</p>}</div>}
        {by && long(d.kind, v) && <Long />}
        <div className="report-go">
          <Button kind="main" type="submit" disabled={checking || getting} icon={<ArrowSquareOut size={20} aria-hidden />}>{checking ? "Checking" : warning ? "Open on GitHub anyway" : "Open on GitHub"}</Button>
          <p><b>Everyone can read it, under your GitHub name.</b></p>
        </div>
        <CopyAll kind={d.kind} v={v} say={setSaid} />
        <p ref={status} tabIndex={-1} role="status" className="soft">{said}</p>
      </form>
    </Page>
  );
}
const clean = (f: Found | null) => !!f && !f.length;
const told = (t: Took) => (t === "copied" ? "Copied." : `Saved as ${FILE} in your downloads.`);

function CopyAll({ kind, v, say }: { kind: Kind; v: Values; say: (s: string) => void }) {
  return <div><Button icon={<Copy size={20} aria-hidden />} onClick={() => say(told(take(asText(kind, v))))}>Copy the text</Button></div>;
}

interface Sent { kind: Kind; v: Values; url: string; rest: string; took: Took | null; blocked: boolean }
function Done({ sent: { kind, v, url, rest, took, blocked }, clear, again }: { sent: Sent; clear: () => void; again: () => void }) {
  const head = useHeading();
  const [said, setSaid] = useState("");
  const last = LABEL[FORMS[kind].last];
  return (
    <Page title={blocked ? "One more press" : "Finish on GitHub"} headRef={head}>
      <section className="card report">
        <p>{blocked ? "Your browser stopped the new tab." : "GitHub is open in another tab. Nothing is public until you create the issue there."}</p>
        {rest && <p><b>{took === "saved" ? `The end of your text is in ${FILE}, in your downloads. Open it, copy all of it, and paste it at the end of "${last}".` : `The end of your text is copied. Paste it at the end of "${last}".`}</b></p>}
        <div><a className={blocked ? "btn main" : "btn"} href={url} target="_blank" rel="noopener noreferrer" onClick={clear}><ArrowSquareOut size={20} aria-hidden /><span>{blocked ? "Open on GitHub" : "Open it again"}</span></a></div>
        <p>Is the form empty there? Copy the text and paste it.</p>
        <div className="row"><Button icon={<Copy size={20} aria-hidden />} onClick={() => setSaid(told(take(asText(kind, v))))}>Copy the text</Button>
          {rest && <Button icon={<Copy size={20} aria-hidden />} onClick={() => setSaid(told(take(rest)))}>Copy the end</Button>}
          <Button icon={<DownloadSimple size={20} aria-hidden />} onClick={() => { save(asText(kind, v)); setSaid(told("saved")); }}>Save as a file</Button></div>
        <p role="status" className="soft">{said}</p>
        <div><Button kind="quiet" onClick={again}>{blocked ? "Go back" : "Write another"}</Button></div>
      </section>
    </Page>
  );
}
