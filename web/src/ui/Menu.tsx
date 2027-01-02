import { DotsThree } from "@phosphor-icons/react";
import { Link, type LinkProps } from "@tanstack/react-router";
import { useEffect, useRef, useState, type ReactNode } from "react";
import "./menu.css";

/** `to` makes it a link to another page. */
type Item = { label: string; icon?: ReactNode; danger?: boolean; fact?: ReactNode } & ({ run: () => void; to?: undefined } | { to: LinkProps["to"]; run?: undefined });

/** The three dots at the top right of a page, for what is needed now and then. `button` and `look` make it another button, `head` stands above the items. */
export function Menu({ label, items, button: face, look = "btn dots", head, onOpen }: { label: string; items: Item[]; button?: ReactNode; look?: string; head?: ReactNode; onOpen?: () => void }) {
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
      <button ref={button} type="button" className={look} aria-label={face ? undefined : label} aria-haspopup="menu" aria-expanded={open} onClick={() => { if (!open) onOpen?.(); setOpen(!open); }}>{face ?? <DotsThree size={26} weight="bold" aria-hidden />}</button>
      {open && <div className="menu-box">{head}<div role="menu" aria-label={label}>{items.map((i) => {
        const of = { role: "menuitem", tabIndex: -1, className: i.danger ? "bad" : undefined }, inside = <>{i.icon}<span>{i.label}</span>{i.fact != null && <small>{i.fact}</small>}</>;
        return i.to ? <Link key={i.label} {...of} to={i.to} onClick={() => setOpen(false)}>{inside}</Link> : <button key={i.label} type="button" {...of} onClick={() => { setOpen(false); i.run?.(); }}>{inside}</button>;
      })}</div></div>}
    </div>
  );
}
