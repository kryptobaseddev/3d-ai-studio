import { ArrowsOutSimple, ChatCircleDots, CircleNotch, ClockCounterClockwise, NotePencil, X } from "@phosphor-icons/react";
import { Link, useRouterState } from "@tanstack/react-router";
import { useEffect, useMemo, useReducer, useRef, useState } from "react";
import { brand } from "../../lib/api";
import { saveDraft } from "../../lib/draft";
import { dockWas } from "../../lib/place";
import { Sheet } from "../../ui";
import { Change, Lines, Options } from ".";
import { List } from "./Chats";
import { begin, useChat, type Attachment } from "./chat";
import { modelsOf, Preview } from "./Preview";
import { Composer } from "./Composer";
import { onScreen, setDock, useDock, type Seen } from "./dockState";

const KEY = "dock-chat";
const SMALL = "(max-width: 767px)";

/** The chat beside every page. It knows what the page shows, and the page follows what it changes. */
export function Dock() {
  const place = useRouterState({ select: (s) => s.location });
  const { open, busy, say, carry } = useDock();
  const [id, setId] = useState<string | null>(null);
  const [past, setPast] = useState<string | null>(null);          // what is searched for in the list of chats, while it shows
  const [used, setUsed] = useState(false);
  const [n, again] = useReducer((x: number) => x + 1, 0);
  const panel = useRef<HTMLElement>(null), button = useRef<HTMLButtonElement>(null);
  const away = ["/", "/chats"].includes(place.pathname) || place.pathname.startsWith("/chat/");      // the chat is the page there
  const shown = open && !away;
  const seen = useMemo(() => onScreen(place.pathname, place.search as Record<string, unknown>), [place.pathname, place.search]);
  const pick = (chat: string | null) => { setPast(null); setId(chat); if (chat) localStorage.setItem(KEY, chat); else localStorage.removeItem(KEY); };
  const close = () => { setDock({ open: false }); requestAnimationFrame(() => button.current?.focus()); };

  useEffect(() => { setId(localStorage.getItem(KEY)); }, []);
  useEffect(() => { if (carry) { pick(carry); setDock({ carry: "" }); } }, [carry]);      // the talk goes along to the page it led to
  useEffect(() => { if (say) { saveDraft(id ?? "new", say); setDock({ say: "" }); } }, [say]);
  useEffect(() => { const was = dockWas(place.pathname); if (was || matchMedia(SMALL).matches) setDock({ open: was }); }, [place.pathname]);        // a link in the chat leads to a page behind it
  useEffect(() => {
    if (!shown) return;
    setUsed(true);
    const root = document.documentElement, small = matchMedia(SMALL);
    const behind = document.querySelectorAll<HTMLElement>(".top, #main");
    const fit = () => behind.forEach((e) => { e.inert = small.matches; });
    root.dataset.dock = ""; fit(); small.addEventListener("change", fit);
    requestAnimationFrame(() => (small.matches ? panel.current : panel.current?.querySelector("textarea"))?.focus());         // no keyboard popping up on a phone
    return () => { delete root.dataset.dock; behind.forEach((e) => { e.inert = false; }); small.removeEventListener("change", fit); };
  }, [shown]);

  if (away) return null;
  const start = async (t: string, files: Attachment[]) => pick(await begin(t, files, seen?.at));
  const box = { label: `Ask ${brand.name}`, placeholder: "Ask or tell me what to change", draft: id ?? "new" };
  return <>
    {!open && <button ref={button} type="button" className="dock-open" aria-label={busy ? `${brand.name} is working. Open the chat` : `Ask ${brand.name}`} onClick={() => setDock({ open: true })}>
      {busy ? <CircleNotch className="spin" size={26} aria-hidden /> : <ChatCircleDots size={28} weight="fill" aria-hidden />}</button>}
    {(open || used) && <aside ref={panel} className="dock" tabIndex={-1} hidden={!open} aria-label={`Chat with ${brand.name}`} onKeyDown={(e) => { if (e.key === "Escape" && !e.defaultPrevented && !(e.target as Element).closest("dialog")) close(); }}>
      <header><h2>{brand.name}</h2>
        <button type="button" className="shut" aria-label="Your chats" title="Your chats" aria-pressed={past !== null} onClick={() => setPast(past === null ? "" : null)}><ClockCounterClockwise size={22} aria-hidden /></button>
        {id && <button type="button" className="shut" aria-label="New chat" title="New chat" onClick={() => pick(null)}><NotePencil size={22} aria-hidden /></button>}
        {id && <Link to="/chat/$chatId" params={{ chatId: id }} className="shut" aria-label="Open as a page" title="Open as a page"><ArrowsOutSimple size={22} aria-hidden /></Link>}
        <button type="button" className="shut" aria-label="Close" onClick={close}><X size={22} aria-hidden /></button></header>
      {past !== null ? <div className="dock-past"><List q={past} set={setPast} pick={pick} here={id} /></div> : id ? <Talk key={`${id} ${n}`} again={again} id={id} seen={seen} box={box} open={open} gone={() => pick(null)} />
        : <><div className="lines"><Ideas seen={seen} pick={(t) => void start(t, [])} /></div><Sees seen={seen} /><Composer {...box} send={start} /></>}
    </aside>}
  </>;
}

const Sees = ({ seen }: { seen: Seen | null }) => (seen?.label ? <p className="sees">{seen.label}</p> : null);
const Ideas = ({ seen, pick }: { seen: Seen | null; pick: (t: string) => void }) => (
  <ul className="ideas">{(seen?.ideas ?? []).map((t) => <li key={t}><button type="button" onClick={() => pick(t)}>{t}</button></li>)}</ul>);

function Talk({ id, again, seen, box, open, gone }: { id: string; again: () => void; seen: Seen | null; box: { label: string; placeholder: string; draft: string }; open: boolean; gone: () => void }) {
  const chat = useChat(id, again, id, seen?.at);
  const [big, setBig] = useState(false);
  const [picked, setPicked] = useState<number | null>(null);
  const now = modelsOf(chat.items).at(-1);
  useEffect(() => { setDock({ busy: chat.busy }); return () => setDock({ busy: false }); }, [chat.busy]);
  useEffect(() => { if (chat.gone) gone(); }, [chat.gone]);
  const view = <Preview chat={chat} picked={picked} unpick={() => setPicked(null)} more={!big && <Change open={() => setBig(true)} />} />;
  return <>
    {now && open && !big && !seen?.at.startsWith("plate:") && <div className="dock-view">{view}</div>}
    <Lines chat={chat} pick={(v) => setPicked(v === now?.version ? null : v)} />
    <Sees seen={seen} />
    <Composer {...box} chat={id} send={chat.send} busy={chat.busy} stop={() => void chat.stop()} />
    {big && now && <Sheet title="Your model" onClose={() => setBig(false)}>{view}<Options m={now} chat={chat} /></Sheet>}
  </>;
}
