import { CaretLeft, CaretRight } from "@phosphor-icons/react";
import { useEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";
import "./scrollrow.css";

/** One line of buttons that moves sideways: swipe it, drag it, use the wheel, or press the arrows at its ends. */
export function ScrollRow({ label, children }: { label: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; from: number; moved: boolean } | null>(null);
  const [more, setMore] = useState({ left: false, right: false });
  useEffect(() => {
    const el = ref.current!;
    const look = () => setMore({ left: el.scrollLeft > 2, right: el.scrollLeft < el.scrollWidth - el.clientWidth - 2 });
    const wheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) <= Math.abs(e.deltaX) || el.scrollWidth <= el.clientWidth) return;
      const at = el.scrollLeft;
      el.scrollLeft += e.deltaY;
      if (el.scrollLeft !== at) e.preventDefault();         // at either end the page scrolls as usual
    };
    look();
    el.addEventListener("scroll", look, { passive: true });
    el.addEventListener("wheel", wheel, { passive: false });
    const size = new ResizeObserver(look);
    size.observe(el);
    for (const c of el.children) size.observe(c);
    return () => { size.disconnect(); el.removeEventListener("scroll", look); el.removeEventListener("wheel", wheel); };
  }, [children]);
  const go = (way: number) => ref.current!.scrollBy({ left: way * ref.current!.clientWidth * 0.7, behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  const move = (e: PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    if (Math.abs(e.clientX - d.x) > 5) d.moved = true;
    if (d.moved) ref.current!.scrollLeft = d.from - (e.clientX - d.x);
  };
  return (
    <div className="scroll-row">
      {more.left && <button type="button" className="scroll-go left" tabIndex={-1} aria-hidden onClick={() => go(-1)}><CaretLeft size={18} weight="bold" /></button>}
      <div ref={ref} className="scroll-in" role="group" aria-label={label}
        onPointerDown={(e) => { if (e.pointerType === "mouse" && e.button === 0) drag.current = { x: e.clientX, from: ref.current!.scrollLeft, moved: false }; }}
        onPointerMove={move} onPointerLeave={() => { drag.current = null; }}
        onClickCapture={(e) => { if (drag.current?.moved) { e.preventDefault(); e.stopPropagation(); } drag.current = null; }}
        onFocus={(e) => e.target.matches(":focus-visible") && e.target.scrollIntoView({ inline: "nearest", block: "nearest" })}>{children}</div>
      {more.right && <button type="button" className="scroll-go right" tabIndex={-1} aria-hidden onClick={() => go(1)}><CaretRight size={18} weight="bold" /></button>}
    </div>
  );
}
