import { Coins } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useId, useRef, useState } from "react";
import { ErrorNote } from "../../ui";
import { credits, dollars, left, number, summary } from "./data";
import "./costs.css";

/** The coins under a chat: what it cost so far, and the way to the whole list. */
export function ChatCost({ chat }: { chat: string }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null), button = useRef<HTMLButtonElement>(null), id = useId();
  const { data, error } = useQuery({ ...summary({ chat }), enabled: open });
  const { data: has } = useQuery({ ...left, enabled: open });
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    addEventListener("pointerdown", away);
    return () => removeEventListener("pointerdown", away);
  }, [open]);
  return (
    <div className="chat-cost" ref={box} onKeyDown={(e) => { if (open && e.key === "Escape") { e.preventDefault(); setOpen(false); button.current?.focus(); } }}>
      <button ref={button} type="button" className="shut" aria-label="Cost of this chat" title="Cost of this chat" aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}><Coins size={22} aria-hidden /></button>
      {open && <section id={id} className="pop" aria-label="Cost of this chat">
        <ErrorNote>{error?.message}</ErrorNote>
        <dl aria-busy={!data}>
          <div><dt>Claude<small className="soft">Estimated</small></dt><dd>{data ? dollars(data.total.usd) : "..."}</dd></div>
          {(!!data?.total.credits || has?.meshy) && <div><dt>Meshy{has?.left != null && <small className="soft">{number(has.left)} left</small>}</dt><dd>{data ? credits(data.total.credits, data.total.credits_sure) : "..."}</dd></div>}
        </dl>
        <div className="row"><Link to="/costs" search={{ chat }} className="btn" onClick={() => setOpen(false)}>Details</Link><Link to="/costs" className="btn quiet" onClick={() => setOpen(false)}>All costs</Link></div>
      </section>}
    </div>
  );
}
