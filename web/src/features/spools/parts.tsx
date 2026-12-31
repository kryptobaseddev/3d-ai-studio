import { grams, kindOf, many, nameOf, placeOf, states, type Data, type Finish, type Spool, type Stock } from "./types";

type Look = { color: string | null; more_colors?: string[]; finish?: Finish; line?: string | null };
/** A wound spool seen from the front. Color that changes along the filament shows as rings; two colors side by side show as halves. */
export function Reel({ of, size = 48 }: { of: Look; size?: number }) {
  const c = [of.color ?? "#8b919b", ...(of.more_colors ?? [])], n = c.length;
  const paint = n === 1 ? `linear-gradient(${c[0]},${c[0]})`
    : of.finish === "gradient" ? `radial-gradient(circle closest-side, ${[...c, ...c].map((x, i) => `${x} ${34 + (i / (2 * n - 1)) * 64}%`).join(",")})`
    : `conic-gradient(from 200deg, ${c.map((x, i) => `${x} ${((i + .12) / n) * 100}% ${((i + .88) / n) * 100}%`).join(",")}, ${c[0]})`;
  const shine = of.line && /silk/i.test(of.line) ? "f-silk" : "";
  return <span className={`reel f-${of.finish ?? "standard"} ${shine}`} aria-hidden style={{ width: size, height: size, "--paint": paint, "--c": c[0] } as React.CSSProperties} />;
}

export function Left({ s }: { s: Spool }) {
  return <span className={s.low ? "left low" : "left"} aria-hidden><i style={{ width: `${Math.min(100, (s.left_g / s.net_g) * 100)}%` }} /></span>;
}

export function SpoolRow({ s, d, onClick }: { s: Spool; d: Data; onClick: () => void }) {
  return (
    <button type="button" className="spool" onClick={onClick}>
      <Reel of={s} size={68} />
      <span className="about"><b>{nameOf(s)}</b>
        <span>{kindOf(s)}</span>
        <span className={s.low ? "low" : ""}>{grams(s.left_g)} left{s.low && ", running low"}{s.sealed && ", unopened"}</span>
        <span>No. {s.id}. {placeOf(s, d)}</span></span>
      <Left s={s} />
    </button>
  );
}

/** Several spools of the same filament. */
export function StockRow({ g, s, d, onClick }: { g: Stock; s: Spool; d: Data; onClick: () => void }) {
  return (
    <button type="button" className="spool" onClick={onClick}>
      <span className="counted"><Reel of={s} size={68} /><i aria-hidden>{g.spools.length}</i></span>
      <span className="about"><b>{nameOf(s)}</b>
        <span>{kindOf(s)}</span>
        <span>{many(g.spools.length)}, {grams(g.left_g)} left</span>
        <span>{states(g, d)}</span></span>
    </button>
  );
}
