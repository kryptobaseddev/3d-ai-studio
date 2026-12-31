import { ArrowLeft, ArrowSquareOut, Copy, DownloadSimple } from "@phosphor-icons/react";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { z } from "zod";
import { brand, call } from "../../lib/api";
import { saveDraft, useDraft } from "../../lib/draft";
import { browser } from "../../lib/text";
import { Button, Choices, ErrorNote, Field, Page, Switch } from "../../ui";
import { asText, FORMS, LABEL, link, titled, type Kind, type Values } from "./link";
import "./report.css";

const Details = z.object({ version: z.string(), where: z.string(), printer: z.string(), details: z.string() });
const Found = z.object({ found: z.array(z.object({ box: z.string(), looks: z.string() })) });
type Found = z.infer<typeof Found>["found"];

/** What is typed so far. It stays on this device until GitHub was opened. `v.title` is only there once someone changed it. */
interface Draft { kind: Kind; look: boolean; add: boolean; v: Values }
const NEW: Draft = { kind: "problem", look: false, add: true, v: {} };
const KEY = "report";
const FACTS = [...FORMS.problem.short, "details"];
const NO_FACTS: Values = Object.fromEntries(FACTS.map((n) => [n, ""]));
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

/** Nothing here reaches GitHub, or anyone, before the button on the last step is pressed. */
export function Report() {
  const [d, set] = useDraft<Draft>(KEY, NEW);
  const [sent, setSent] = useState<Sent | null>(null);
  const [failed, setFailed] = useState(false);
  const [getting, setGetting] = useState(false);
  const checked = useRef<{ text: string; found: Found | null } | null>(null);
  const head = useRef<HTMLHeadingElement>(null);
  const toHead = () => setTimeout(() => head.current?.focus());
  const put = (n: string, text: string) => set((o) => ({ ...o, v: { ...o.v, [n]: text } }));

  const getFacts = async () => {
    try {
      const facts = await call(Details, "/api/report", undefined, { signal: AbortSignal.timeout(20_000) });
      setFailed(false);
      return { ...facts, browser: browser(navigator.userAgent) };
    } catch { setFailed(true); return { ...NO_FACTS, browser: browser(navigator.userAgent) }; }
  };
  const next = async () => {
    setGetting(true);
    const facts = d.kind === "idea" ? {} : !d.add ? NO_FACTS : failed || !FACTS.some((n) => d.v[n]) ? await getFacts() : {};
    checked.current = await check(d.kind, { ...d.v, ...facts });
    set((o) => ({ ...o, look: true, v: { ...o.v, ...facts } }));
    setGetting(false);
  };
  const again = async () => { setGetting(true); const facts = await getFacts(); set((o) => ({ ...o, v: { ...o.v, ...facts } })); setGetting(false); };

  if (sent) return <Done sent={sent} again={() => { checked.current = null; setSent(null); toHead(); }} />;
  if (d.look) return <Look d={d} put={put} checked={checked} failed={failed && d.add} retry={again} getting={getting} back={() => { set((o) => ({ ...o, look: false })); toHead(); }}
    drop={() => { setFailed(false); set((o) => ({ ...o, add: false, v: { ...o.v, ...NO_FACTS } })); }} done={(s) => { setSent(s); if (!s.blocked) saveDraft(KEY, ""); }} />;
  return (
    <Page title={d.kind === "problem" ? "Report a problem" : "Share an idea"} headRef={head}>
      <form className="card report" onSubmit={(e) => { e.preventDefault(); void next(); }}>
        <Choices label="What is it?" value={d.kind} options={[{ value: "problem", label: "Problem" }, { value: "idea", label: "Idea" }]}
          onChange={(kind) => set((o) => { const { title: _, ...v } = o.v; return { ...o, kind, v }; })} />
        {FORMS[d.kind].long.filter((n) => n !== "details").map((n) => <Box key={n} name={n} kind={d.kind} value={d.v[n] ?? ""} put={put} />)}
        {d.kind === "problem" && <Switch label={`Add details from ${brand.name}`} checked={d.add} onChange={(add) => set((o) => ({ ...o, add }))} />}
        <div><Button kind="main" type="submit" disabled={getting}>{getting ? "Getting it ready" : "See what will be public"}</Button></div>
      </form>
    </Page>
  );
}

function Box({ name, kind, value, put }: { name: string; kind: Kind; value: string; put: (n: string, v: string) => void }) {
  const must = name === "title" || FORMS[kind].must.includes(name);
  // spaces alone are no answer: they go when the box is left, and then the browser asks for one
  const p = { value, required: must, onBlur: () => value !== value.trim() && put(name, value.trim()) };
  return <Field label={must || FACTS.includes(name) ? LABEL[name]! : `${LABEL[name]} (optional)`}>{(id) => SHORT.has(name)
    ? <input id={id} maxLength={200} autoComplete="off" {...p} onChange={(e) => put(name, e.target.value)} />
    : <textarea id={id} rows={name === "details" ? 6 : 3} maxLength={30_000} {...p} onChange={(e) => put(name, e.target.value)} />}</Field>;
}

/** The boxes of the form, as they will be sent. */
const boxes = (kind: Kind, v: Values): Values =>
  Object.fromEntries(["title", ...FORMS[kind].long, ...FORMS[kind].short].map((n) => [n, n === "title" ? v.title ?? titled(v[FORMS[kind].long[0]!] ?? "") : v[n] ?? ""]));

/** Asks our own server if this seems to hold something private. It keeps nothing. No answer (null) is a reason to warn too. */
async function check(kind: Kind, v: Values) {
  const b = boxes(kind, v);
  return { text: JSON.stringify(b), found: await call(Found, "/api/report/look", { boxes: b }, { signal: AbortSignal.timeout(10_000) }).then((r) => r.found, () => null) };
}

function useHeading() {
  const ref = useRef<HTMLHeadingElement>(null);
  useEffect(() => { ref.current?.focus({ preventScroll: true }); scrollTo(0, 0); }, []);
  return ref;
}

interface LookProps {
  d: Draft; put: (n: string, v: string) => void; checked: { current: { text: string; found: Found | null } | null };
  failed: boolean; getting: boolean; retry: () => void; back: () => void; drop: () => void; done: (s: Sent) => void;
}
function Look({ d, put, checked, failed, getting, retry, back, drop, done }: LookProps) {
  const head = useHeading();
  const v = boxes(d.kind, d.v), text = JSON.stringify(v), { url, rest } = link(brand.repo, d.kind, v);
  const [warned, setWarned] = useState(() => (checked.current?.text === text && !clean(checked.current.found) ? checked.current : null));
  const [checking, setChecking] = useState(false);
  const [said, setSaid] = useState("");
  const now = useRef(text);
  now.current = text;
  const warning = warned?.text === text ? warned : null;

  const open = async (e: FormEvent) => {
    e.preventDefault();
    if (checked.current?.text !== text) {
      setChecking(true);
      const c = await check(d.kind, v);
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
    <Page title="This will be public" headRef={head} action={<Button kind="quiet" icon={<ArrowLeft size={20} aria-hidden />} onClick={back}>Back</Button>}>
      <form className="card report" onSubmit={(e) => void open(e)} onKeyDown={(e) => { if (e.key === "Enter" && !e.nativeEvent.isComposing && e.target instanceof HTMLInputElement) e.preventDefault(); }}>
        <Box name="title" kind={d.kind} value={v.title!} put={put} />
        {FORMS[d.kind].long.filter((n) => n !== "details").map((n) => <Box key={n} name={n} kind={d.kind} value={v[n]!} put={put} />)}
        {d.kind === "problem" && d.add && <>
          <div className="report-facts"><h2>Details from {brand.name}</h2><Button onClick={drop}>Remove details</Button></div>
          {failed && <><ErrorNote>The details could not be loaded. You can send the report without them.</ErrorNote><div><Button disabled={getting} onClick={retry}>Try again</Button></div></>}
          {FACTS.map((n) => <Box key={n} name={n} kind={d.kind} value={v[n]!} put={put} />)}
        </>}
        {rest && <div className="stack"><p>This is too long for one link. The end is copied when you press the button. On GitHub, paste it at the end of "{LABEL[FORMS[d.kind].last]}".</p>
          <details><summary>What you will paste</summary><pre tabIndex={0}>{rest}</pre></details></div>}
        {warning && <div className="report-warn" role="alert"><p><b>{warning.found ? "This may hold something private" : "This could not be checked for private things"}</b></p>
          {warning.found ? <ul>{warning.found.map((f) => <li key={f.box + f.looks}>{LABEL[f.box]!.replace("?", "")}: {f.looks}</li>)}</ul> : <p>Read it through once more before you go on.</p>}</div>}
        <div className="report-go">
          <Button kind="main" type="submit" disabled={checking || getting} icon={<ArrowSquareOut size={20} aria-hidden />}>{checking ? "Checking" : warning ? "Open on GitHub anyway" : "Open on GitHub"}</Button>
          <p><b>Everyone can read it.</b> You need a GitHub account.</p>
        </div>
        <CopyAll kind={d.kind} v={v} say={setSaid} />
        <p role="status" className="soft">{said}</p>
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
function Done({ sent: { kind, v, url, rest, took, blocked }, again }: { sent: Sent; again: () => void }) {
  const head = useHeading();
  const [said, setSaid] = useState("");
  const last = LABEL[FORMS[kind].last];
  return (
    <Page title={blocked ? "One more press" : "Finish on GitHub"} headRef={head}>
      <section className="card report">
        <p>{blocked ? "Your browser stopped the new tab." : "GitHub is open in another tab. Nothing is public until you create the issue there."}</p>
        {rest && <p><b>{took === "saved" ? `The end of your text is in ${FILE}, in your downloads. Open it, copy all of it, and paste it at the end of "${last}".` : `The end of your text is copied. Paste it at the end of "${last}".`}</b></p>}
        <div><a className={blocked ? "btn main" : "btn"} href={url} target="_blank" rel="noopener noreferrer" onClick={() => saveDraft(KEY, "")}><ArrowSquareOut size={20} aria-hidden /><span>{blocked ? "Open on GitHub" : "Open it again"}</span></a></div>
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
