import { grams, placeOf, titleOf, type Data, type Finish, type Spool } from "./types";

export function Reel({ of, size = 48 }: { of: { color: string | null; more_colors?: string[]; finish?: Finish }; size?: number }) {
  const c = [of.color ?? "#8b919b", ...(of.more_colors ?? [])];
  const paint = c.length > 1 && of.finish === "gradient" ? `conic-gradient(${[...c, c[0]].join(",")})` : c.length > 1 ? `conic-gradient(${c.map((x, i) => `${x} ${(i / c.length) * 100}% ${((i + 1) / c.length) * 100}%`).join(",")})` : `linear-gradient(${c[0]},${c[0]})`;
  return <span className={of.finish === "clear" ? "reel clear" : "reel"} aria-hidden style={{ width: size, height: size, "--paint": paint } as React.CSSProperties} />;
}

export function Left({ s }: { s: Spool }) {
  return <span className={s.low ? "left low" : "left"} aria-hidden><i style={{ width: `${Math.min(100, (s.left_g / s.net_g) * 100)}%` }} /></span>;
}

export function SpoolRow({ s, d, onClick }: { s: Spool; d: Data; onClick: () => void }) {
  return (
    <button type="button" className="spool" onClick={onClick}>
      <Reel of={s} />
      <span className="about"><b>{titleOf(s)}</b>
        <span className={s.low ? "low" : ""}>{grams(s.left_g)} left{s.low && ", running low"}</span>
        <span>No. {s.id}. {placeOf(s, d)}</span></span>
      <Left s={s} />
    </button>
  );
}
