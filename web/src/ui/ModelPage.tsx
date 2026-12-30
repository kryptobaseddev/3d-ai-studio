import { ArrowLeft } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { Button } from ".";
import "./modelpage.css";

export interface Action { label: string; icon: ReactNode; run: () => void; danger?: boolean; pressed?: boolean; busy?: boolean }

/** One page for any model: Back, its name and its actions on one line, the model, and what can be done with it. */
export function ModelPage({ back, name, note, actions, view, children }: { back: { to: string; label: string }; name: string; note?: string; actions: Action[]; view: ReactNode; children: ReactNode }) {
  return <div className="page model-page">
    <header className="model-head">
      <Link className="btn quiet" to={back.to} aria-label={`Back to ${back.label}`} title={back.label}><ArrowLeft size={22} aria-hidden /></Link>
      <div><h1>{name}</h1>{note && <p className="soft">{note}</p>}</div>
      <div className="model-acts">{actions.map((a) => <Button key={a.label} icon={a.icon} aria-label={a.label} title={a.label} aria-pressed={a.pressed} busy={a.busy} className={a.danger ? "bad" : ""} onClick={a.run}>{a.label}</Button>)}</div>
    </header>
    <div className="split live-page"><div className="tool-out model-view">{view}</div><div className="stack model-panel">{children}</div></div>
  </div>;
}
