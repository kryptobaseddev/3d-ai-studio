import { ArrowLeft, CircleNotch } from "@phosphor-icons/react";
import { Link, type LinkProps } from "@tanstack/react-router";
import type { ReactNode } from "react";
import "./modelpage.css";

export type ModelAction = { label: string; icon: ReactNode; run: () => void; danger?: boolean; pressed?: boolean; busy?: boolean };
type Props = { back?: { label: string } & Pick<LinkProps, "to" | "params" | "search">; name: string; note?: ReactNode; actions?: ModelAction[]; view?: ReactNode; fit?: boolean; children: ReactNode };

/** One look for everything with a 3D model: prints, templates, a file being made ready. The actions are at the top right, in the order
 * Edit, Hide, Delete, then the rest: words and icons on a computer, icons on a phone. The model stays in view while the panel scrolls.
 * `fit` is for a page that fills one phone screen exactly and scrolls only inside its panel; it hides the note and the chat button there. */
export function ModelPage({ back, name, note, actions = [], view, fit, children }: Props) {
  return (
    <div className={fit ? "page model-page fit" : "page model-page"}>
      <header className={actions.length > 2 ? "model-head many" : "model-head"}>
        {back && <Link className="btn quiet model-back" to={back.to} params={back.params} search={back.search} aria-label={back.label}><ArrowLeft size={20} aria-hidden /><span>{back.label}</span></Link>}
        <h1>{name}</h1>
        {actions.length > 0 && <div className="model-acts" role="group" aria-label="Actions">{actions.map((a) => (
          <button key={a.label} type="button" className={a.danger ? "btn danger" : "btn"} title={a.label} aria-label={a.label} aria-pressed={a.pressed} aria-busy={a.busy || undefined} disabled={a.busy} onClick={a.run}>
            {a.busy ? <CircleNotch className="spin" size={20} aria-hidden /> : a.icon}<span>{a.label}</span></button>))}</div>}
        {note && <p className="soft model-note">{note}</p>}
      </header>
      <div className={!view ? "stack" : fit ? "split live-page" : "split"}>
        {view && <div className={fit ? "model-view tool-out" : "model-view"}>{view}</div>}
        <div className="stack model-panel">{children}</div>
      </div>
    </div>
  );
}
