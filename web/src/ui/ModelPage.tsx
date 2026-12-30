import { ArrowLeft } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { Button } from ".";

export interface Action { label: string; icon: ReactNode; run: () => void; danger?: boolean; pressed?: boolean; busy?: boolean }

/** Stand-in: the redesign's version replaces this. */
export function ModelPage({ back, name, note, actions, view, children }: { back: { to: string; label: string }; name: string; note?: string; actions: Action[]; view: ReactNode; children: ReactNode }) {
  return <div className="page">
    <div className="row"><Link className="btn quiet" to={back.to}><ArrowLeft size={20} aria-hidden />{back.label}</Link>
      {actions.map((a) => <Button key={a.label} icon={a.icon} aria-pressed={a.pressed} busy={a.busy} kind={a.danger ? "danger" : "plain"} onClick={a.run}>{a.label}</Button>)}</div>
    <header className="page-head"><div><h1>{name}</h1>{note && <p className="soft">{note}</p>}</div></header>
    <div className="split live-page"><div className="stack">{children}</div><div className="tool-out">{view}</div></div>
  </div>;
}
