import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { load } from "../../lib/api";
import { Button, ErrorNote, Options, Sheet, Skeleton } from "../../ui";
import { and, Choice, guide, type Spool } from "./types";
import "./know.css";

const called = (s: Spool) => [s.brand, s.line || s.material, s.name].filter(Boolean).join(" ");
const where = (s: Spool) => [s.printer ? `${s.printer}${s.label ? `, ${s.label.toLowerCase()}` : ""}` : s.location || "In storage", s.left_g != null && `${Math.round(s.left_g)} g left`].filter(Boolean).join(" · ");

/** Which filament for what it is for: the spools they have, loaded ones first, or else which kind to get. */
export function Suits({ printer, model, material, need, pick, onClose }: { printer?: string; model: string; material: string; need?: number | null; pick: (what: { spool?: Spool; material: string; goal?: string }) => void; onClose: () => void }) {
  const { data: g, error } = useQuery(guide);
  const [use, setUse] = useState<string | null>(null);
  const q = new URLSearchParams({ use: use ?? "", material, model, ...(printer && { printer }), ...(need && { need_g: String(need) }) });
  const r = useQuery({ ...load(`/api/know/filament?${q}`, Choice), enabled: !!use });
  const d = r.data, choose = (material: string, spool?: Spool) => pick({ material, spool, goal: d?.goal ?? undefined });
  const kinds = d?.best.filter((b) => b.prints_here && !d.spools.some((s) => s.material === b.material)).slice(0, 2) ?? [];
  return (
    <Sheet title="What is it for?" onClose={onClose}>
      <div className="stack">
        <ErrorNote>{error?.message ?? r.error?.message}</ErrorNote>
        {!g ? !error && <Skeleton rows={2} /> : <Options tight label="Pick what fits best" value={use} onChange={setUse} options={g.uses.map((u) => ({ value: u.id, label: u.label }))} />}
        {use && r.isPending && <Skeleton rows={2} />}
        {d && <>
          {d.now && <p role="status">{d.fine ? `${d.now.material} is a good choice.` : `${d.now.material} struggles with ${and(d.now.lacks)}.`}</p>}
          {d.spools.length > 0 && <h3>You have</h3>}
          {d.spools.slice(0, 6).map((s, i) => <Row key={s.spool ?? `slot${i}`} color={s.color} name={called(s)} about={where(s)} onUse={() => choose(s.material, s)} />)}
          {kinds.length > 0 && <h3>{d.spools.length ? "Also good" : "Best filament"}</h3>}
          {kinds.map((k) => <Row key={k.material} name={k.material} about={k.good_for} onUse={() => choose(k.material)} />)}
          {!d.best.some((b) => b.prints_here) && <p>{and(d.best.slice(0, 2).map((b) => b.material))} would suit, but can't be printed from here yet.</p>}
        </>}
        <Link to="/guide">Filament guide</Link>
      </div>
    </Sheet>
  );
}

function Row({ color, name, about, onUse }: { color?: string | null; name: string; about: string; onUse: () => void }) {
  return <div className="know-row">{color && <i className="swatch" style={{ background: color }} />}<span><b>{name}</b><small>{about}</small></span><Button aria-label={`Use ${name}`} onClick={onUse}>Use it</Button></div>;
}
