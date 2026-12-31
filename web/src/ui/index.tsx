import { CircleNotch, Question, WarningCircle, X } from "@phosphor-icons/react";
import { useEffect, useId, useRef, useState, type ButtonHTMLAttributes, type ReactNode, type Ref } from "react";
import { brand } from "../lib/api";
import { useReach } from "../lib/reach";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & { kind?: "main" | "plain" | "quiet" | "danger"; busy?: boolean; icon?: ReactNode };
/** `busy` marks a button that asks the server for something, so it rests while the server is away. */
export function Button({ kind = "plain", busy, icon, children, className = "", disabled, ...p }: ButtonProps) {
  const { away } = useReach();
  return (
    <button type="button" className={`btn ${kind} ${className}`} disabled={disabled || busy || (busy !== undefined && !!away)} aria-busy={busy || undefined} {...p}>
      {busy ? <CircleNotch className="spin" size={20} aria-hidden /> : icon}
      {children && <span>{children}</span>}
    </button>
  );
}

/** Page frame with a heading. `action` sits beside the heading. `headRef` is for a step that moves the focus to it. */
export function Page({ title, intro, action, headRef, children }: { title: string; intro?: ReactNode; action?: ReactNode; headRef?: Ref<HTMLHeadingElement>; children: ReactNode }) {
  return (
    <div className="page">
      <header className="page-head"><div><h1 ref={headRef} tabIndex={headRef ? -1 : undefined}>{title}</h1>{intro && <p className="soft">{intro}</p>}</div>{action}</header>
      {children}
    </div>
  );
}

export function ErrorNote({ children }: { children?: ReactNode }) {
  return children ? <p className="error" role="alert"><WarningCircle size={20} weight="fill" aria-hidden /><span>{typeof children === "string" ? children[0].toUpperCase() + children.slice(1) : children}</span></p> : null;
}

export function Empty({ icon, title, children, action }: { icon: ReactNode; title: string; children?: ReactNode; action?: ReactNode }) {
  return <div className="empty">{icon}<h2>{title}</h2>{children && <p className="soft">{children}</p>}{action}</div>;
}

export function Skeleton({ rows = 3, height = 72 }: { rows?: number; height?: number }) {
  const { away } = useReach();
  if (away) return <p className="soft">This shows when {brand.name} is back.</p>;
  return <div className="stack" role="status" aria-label="Loading">{Array.from({ length: rows }, (_, i) => <div key={i} className="skeleton" style={{ height }} />)}</div>;
}

/** Help never sits on the screen by itself: a small button beside the label opens it. Use it only when the label can't say enough. */
export function useHelp(about: string, help: ReactNode, id: string) {
  const [open, setOpen] = useState(false);
  return !help ? { button: null, note: null } : {
    button: <button type="button" className="why" aria-label={`About ${about}`} aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}><Question size={18} aria-hidden /></button>,
    note: <div id={id} className="help" hidden={!open}>{help}</div>,
  };
}

/** The label sits on the border of a box you type in or pick from, and above anything else. For a button that opens a
 * picker, give the button the class `pick`. The control gets the id, and the help's id so a screen reader can read it. */
export function Field({ label, help, children }: { label: string; help?: ReactNode; children: (id: string, helpId?: string) => ReactNode }) {
  const id = useId();
  const { button, note } = useHelp(label, help, id + "h");
  return <div className="field"><div className="label"><label htmlFor={id}>{label}</label>{button}</div>{note}{children(id, help ? id + "h" : undefined)}</div>;
}

export function Switch({ label, help, checked, onChange }: { label: string; help?: ReactNode; checked: boolean; onChange: (v: boolean) => void }) {
  const id = useId();
  const { button, note } = useHelp(label, help, id);
  return (
    <div className="switch-row">
      <div className="switch on-row"><label htmlFor={id + "s"}><b>{label}</b></label>{button}<input id={id + "s"} type="checkbox" role="switch" aria-describedby={help ? id : undefined} checked={checked} onChange={(e) => onChange(e.target.checked)} /></div>
      {note}
    </div>
  );
}

/** Pick one of a few. */
export function Choices<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: { value: T; label: string }[]; onChange: (v: T) => void }) {
  const name = useId();
  return (
    <fieldset className="choices"><legend>{label}</legend>
      <div>{options.map((o) => <label key={o.value}><input type="radio" name={name} checked={o.value === value} onChange={() => onChange(o.value)} /><span>{o.label}</span></label>)}</div>
    </fieldset>
  );
}

/** Pick one. `fact` shows on the choice (a slot, a model); `about` explains it, behind the help button. */
export function Options<T extends string>({ label, value, options, onChange, tight }: { tight?: boolean; label: string; value: T | null; options: { value: T; label: string; fact?: ReactNode; about?: ReactNode; lead?: ReactNode }[]; onChange: (v: T) => void }) {
  const name = useId();
  const told = options.filter((o) => o.about);
  const { button, note } = useHelp(label, told.length > 0 && <dl>{told.map((o) => <div key={o.value}><dt>{o.label}</dt><dd>{o.about}</dd></div>)}</dl>, name + "h");
  return (
    <fieldset className={tight ? "options tight" : "options"}><legend><span className="label">{label}{button}</span></legend>{note}
      <div>{options.map((o) => (
        <label key={o.value}><input type="radio" name={name} checked={o.value === value} onChange={() => onChange(o.value)} />
          <span>{o.lead}<span><b>{o.label}</b>{o.fact && <small>{o.fact}</small>}</span></span></label>))}</div>
    </fieldset>
  );
}

/** Slides up from the bottom on phones, sits in the middle on larger screens. The title and the close button stay put while the
 * rest scrolls. A main button that comes last stays in reach by itself; `foot` is for anything else that must not scroll away. */
export function Sheet({ title, onClose, children, wide, foot }: { wide?: boolean; title: string; onClose: () => void; children: ReactNode; foot?: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => { const d = ref.current!; d.showModal(); return () => d.close(); }, []);
  return (
    <dialog ref={ref} className={wide ? "sheet wide" : "sheet"} aria-labelledby={id} onCancel={(e) => { e.preventDefault(); onClose(); }}
      onClick={(e) => e.target === ref.current && onClose()}>
      <div className="sheet-in"><header><h2 id={id}>{title}</h2><button type="button" className="shut" aria-label="Close" onClick={onClose}><X size={22} aria-hidden /></button></header>
        <div className="sheet-body">{children}</div>{foot && <footer>{foot}</footer>}</div>
    </dialog>
  );
}
