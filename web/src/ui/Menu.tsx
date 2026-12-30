import { DotsThree } from "@phosphor-icons/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import "./menu.css";

type Item = { label: string; icon?: ReactNode; danger?: boolean; run: () => void };

/** The three dots at the top right of a page, for what is needed now and then. */
export function Menu({ label, items }: { label: string; items: Item[] }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    box.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
    const away = (e: PointerEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    addEventListener("pointerdown", away);
    return () => removeEventListener("pointerdown", away);
  }, [open]);
  const keys = (e: React.KeyboardEvent) => {
    if (!open) return;
    if (e.key === "Escape") { setOpen(false); button.current?.focus(); }
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (e.key === "Tab") setOpen(false);
    if (!step) return;
    e.preventDefault();
    const all = [...box.current!.querySelectorAll<HTMLElement>("[role=menuitem]")];
    all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length].focus();
  };
  return (
    <div className="menu" ref={box} onKeyDown={keys}>
      <button ref={button} type="button" className="btn dots" aria-label={label} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}><DotsThree size={26} weight="bold" aria-hidden /></button>
      {open && <div role="menu" aria-label={label}>{items.map((i) => (
        <button key={i.label} type="button" role="menuitem" tabIndex={-1} className={i.danger ? "bad" : undefined} onClick={() => { setOpen(false); i.run(); }}>{i.icon}<span>{i.label}</span></button>))}</div>}
    </div>
  );
}
