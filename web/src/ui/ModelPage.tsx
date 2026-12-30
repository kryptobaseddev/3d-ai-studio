import { ArrowLeft, CircleNotch } from "@phosphor-icons/react";
import { Link, type LinkProps } from "@tanstack/react-router";
import type { ReactNode } from "react";
import "./modelpage.css";

export type ModelAction = { label: string; icon: ReactNode; run: () => void; danger?: boolean; pressed?: boolean; busy?: boolean };
type Props = { back?: { label: string } & Pick<LinkProps, "to" | "params" | "search">; name: string; note?: ReactNode; actions?: ModelAction[]; view?: ReactNode; children: ReactNode };

/** One look for everything with a 3D model: prints, templates, a file being made ready. The actions are at the top right, in the order
 * Edit, Hide, Delete, then the rest: words and icons on a computer, icons on a phone. The model stays in view while the panel scrolls. */
export function ModelPage({ back, name, note, actions = [], view, children }: Props) {
  return (
    <div className="page model-page">
      <header>
        {(back || actions.length > 0) && <div className="model-bar">
          {back && <Link className="btn quiet" to={back.to} params={back.params} search={back.search}><ArrowLeft size={20} aria-hidden /><span>{back.label}</span></Link>}
          {actions.length > 0 && <div className="model-acts" role="group" aria-label="Actions">{actions.map((a) => (
            <button key={a.label} type="button" className={a.danger ? "btn danger" : "btn"} title={a.label} aria-label={a.label} aria-pressed={a.pressed} aria-busy={a.busy || undefined} disabled={a.busy} onClick={a.run}>
              {a.busy ? <CircleNotch className="spin" size={20} aria-hidden /> : a.icon}<span>{a.label}</span></button>))}</div>}
        </div>}
        <h1>{name}</h1>
        {note && <p className="soft">{note}</p>}
      </header>
      <div className={view ? "split" : "stack"}>
        {view && <div className="model-view">{view}</div>}
        <div className="stack">{children}</div>
      </div>
    </div>
  );
}
