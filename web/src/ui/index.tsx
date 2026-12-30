import { CircleNotch, WarningCircle } from "@phosphor-icons/react";
import { useEffect, useId, useRef, type ButtonHTMLAttributes, type ReactNode } from "react";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & { kind?: "main" | "plain" | "quiet" | "danger"; busy?: boolean; icon?: ReactNode };
export function Button({ kind = "plain", busy, icon, children, className = "", disabled, ...p }: ButtonProps) {
  return (
    <button type="button" className={`btn ${kind} ${className}`} disabled={disabled || busy} aria-busy={busy || undefined} {...p}>
      {busy ? <CircleNotch className="spin" size={20} aria-hidden /> : icon}
      {children && <span>{children}</span>}
    </button>
  );
}

/** Page frame with a heading. `action` sits beside the heading. */
export function Page({ title, intro, action, children }: { title: string; intro?: ReactNode; action?: ReactNode; children: ReactNode }) {
  return (
    <div className="page">
      <header className="page-head"><div><h1>{title}</h1>{intro && <p className="soft">{intro}</p>}</div>{action}</header>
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
  return <div className="stack" role="status" aria-label="Loading">{Array.from({ length: rows }, (_, i) => <div key={i} className="skeleton" style={{ height }} />)}</div>;
}

/** Label above, control, help below. The control gets the id. */
export function Field({ label, help, children }: { label: string; help?: ReactNode; children: (id: string, helpId?: string) => ReactNode }) {
  const id = useId();
  return <div className="field"><label htmlFor={id}>{label}</label>{children(id, help ? id + "h" : undefined)}{help && <p id={id + "h"} className="help">{help}</p>}</div>;
}

export function Switch({ label, help, checked, onChange }: { label: string; help?: ReactNode; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="switch">
      <span><b>{label}</b>{help && <small>{help}</small>}</span>
      <input type="checkbox" role="switch" checked={checked} onChange={(e) => onChange(e.target.checked)} />
    </label>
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

/** Pick one, when each choice needs a few words to make sense. */
export function Options<T extends string>({ label, value, options, onChange, tight }: { tight?: boolean; label: string; value: T | null; options: { value: T; label: string; about?: ReactNode; lead?: ReactNode }[]; onChange: (v: T) => void }) {
  const name = useId();
  return (
    <fieldset className={tight ? "options tight" : "options"}><legend>{label}</legend>
      <div>{options.map((o) => (
        <label key={o.value}><input type="radio" name={name} checked={o.value === value} onChange={() => onChange(o.value)} />
          <span>{o.lead}<span><b>{o.label}</b>{o.about && <small>{o.about}</small>}</span></span></label>))}</div>
    </fieldset>
  );
}

/** Slides up from the bottom on phones, sits in the middle on larger screens. */
export function Sheet({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => { const d = ref.current!; d.showModal(); return () => d.close(); }, []);
  return (
    <dialog ref={ref} className="sheet" aria-labelledby={id} onCancel={(e) => { e.preventDefault(); onClose(); }}
      onClick={(e) => e.target === ref.current && onClose()}>
      <div className="sheet-in"><header><h2 id={id}>{title}</h2><Button kind="quiet" onClick={onClose}>Close</Button></header>{children}</div>
    </dialog>
  );
}
