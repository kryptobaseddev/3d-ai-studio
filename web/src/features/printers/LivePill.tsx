import { Pulse } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { CSSProperties } from "react";
import { now } from "../../lib/schemas";
import { duration } from "../../lib/text";

/** In the top bar on every screen: the way to the prints going on now, and how far they are. */
export function LivePill({ here }: { here: boolean }) {
  const { data } = useQuery(now);
  const busy = data?.printers.filter((p) => p.busy) ?? [];
  const p = busy.find((x) => x.problems || x.state === "PAUSE") ?? [...busy].sort((a, b) => (a.minutes_left ?? 1e6) - (b.minutes_left ?? 1e6))[0];
  const current = here ? "page" as const : undefined;
  if (!p) return <Link to="/printing" className="live-pill" aria-current={current}><Pulse size={22} aria-hidden /><span>Printing</span></Link>;
  const bad = p.problems > 0 || p.state === "PAUSE", percent = p.progress_percent ?? 0;
  return (
    <Link to="/printing" className={bad ? "live-pill bad" : "live-pill on"} aria-current={current} title={busy.length > 1 ? `${busy.length} prints` : undefined}>
      <i className="ring" style={{ "--p": percent } as CSSProperties} aria-hidden /><span className="word">Printing</span>
      <span>{p.problems ? "Needs a look" : p.state === "PAUSE" ? "Paused" : `${percent}%`}</span>{!bad && !!p.minutes_left && <small>{duration(p.minutes_left)}</small>}
    </Link>
  );
}
