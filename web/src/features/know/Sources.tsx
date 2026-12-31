import type { Source } from "./types";

export const Sources = ({ of }: { of: Source[] }) => of.length === 0 ? null
  : <p className="know-from">{of.map((s, i) => <span key={s.name}>{i > 0 && ", "}{s.url ? <a href={s.url} target="_blank" rel="noreferrer">{s.name}</a> : s.name}</span>)}</p>;
