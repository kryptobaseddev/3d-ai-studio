import { ArrowLeft, CaretRight } from "@phosphor-icons/react";
import { Link, Navigate, Outlet, useRouterState } from "@tanstack/react-router";
import { useEffect, useRef, useSyncExternalStore, type ReactNode } from "react";
import { useMay } from "../../lib/hooks";
import { SECTIONS, sectionOf } from "./sections";
import { UpdateDot } from "./Updates";
import "./frame.css";

const wide = "(min-width: 768px)";
const watch = (f: () => void) => { const m = matchMedia(wide); m.addEventListener("change", f); return () => m.removeEventListener("change", f); };

/** Settings: the sections beside the open one. On a phone they are a list first, and a row of tabs above a section. */
export function SettingsFrame() {
  const path = useRouterState({ select: (s) => s.location.pathname }), here = sectionOf(path);
  const may = useMay(), admin = may("admin");
  const nav = useRef<HTMLElement>(null);
  useEffect(() => {              // the open one is in sight in the row
    const row = nav.current, tab = row?.querySelector<HTMLElement>("[aria-current]");
    if (row && tab) row.scrollTo({ left: tab.offsetLeft - (row.clientWidth - tab.offsetWidth) / 2 });
  }, [here]);
  return (
    <div className={`page settings-page ${here ? "in" : "list"}`}>
      {!here && <h1>Settings</h1>}
      <nav ref={nav} className="sections" aria-label="Settings">
        {SECTIONS.filter((s) => admin || (s.id === "ai" ? may("chat") : !("admin" in s))).map((s) => (
          <Link key={s.id} to="/settings/$section" params={{ section: s.id }} aria-current={here === s ? "page" : undefined}>
            <s.icon size={22} weight={here === s ? "fill" : "regular"} aria-hidden />
            <span><b>{s.title}</b><small>{admin ? s.holds : s.id === "system" ? "Unused files" : s.id === "ai" ? "What it remembers" : s.holds}</small></span>
            {s.id === "system" && <UpdateDot />}<CaretRight className="go" size={18} aria-hidden />
          </Link>))}
      </nav>
      <Outlet />
    </div>
  );
}

/** /settings itself. With room for both, the list stands beside the first section. */
export function SettingsStart() {
  const both = useSyncExternalStore(watch, () => matchMedia(wide).matches, () => false);
  return both ? <Navigate to="/settings/$section" params={{ section: SECTIONS[0].id }} replace /> : null;
}

/** One section. `up` is for a page below one: where its back button leads. */
export function Pane({ title, up, children }: { title: string; up?: (typeof SECTIONS)[number]["id"]; children: ReactNode }) {
  return (
    <div className="pane">
      <header className={up ? undefined : "is-tab"}>
        {up && <Link to="/settings/$section" params={{ section: up }} className="btn quiet"><ArrowLeft size={20} aria-hidden /><span>{SECTIONS.find((s) => s.id === up)!.title}</span></Link>}
        <h1>{title}</h1>
      </header>
      {children}
    </div>
  );
}
