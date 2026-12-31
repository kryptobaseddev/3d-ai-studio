import { FunnelSimple, MagnifyingGlass, Plus, Trash } from "@phosphor-icons/react";
import { useState, type FormEvent, type ReactNode } from "react";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field, Sheet } from "../../ui";
import { SpoolRow, StockRow } from "./parts";
import { colorWords, FINISH, grams, hueOf, isIn, many, others, placeOf, titleOf, type Data, type Spool } from "./types";

const words = (s: string) => s.toLowerCase().replaceAll("grey", "gray");
const SORTS: Record<string, (a: Spool, b: Spool) => number> = {
  new: (a, b) => b.id - a.id, least: (a, b) => a.left_g - b.left_g, most: (a, b) => b.left_g - a.left_g, name: (a, b) => titleOf(a).localeCompare(titleOf(b)),
};

/** What there is of each filament, with a search box and filters that appear only where there is something to choose between. */
export function All({ d, open, openStock, action }: { d: Data; open: (s: Spool) => void; openStock: (s: Spool) => void; action: ReactNode }) {
  const [q, setQ] = useState("");
  const [f, setF] = useState<Record<string, string>>({});
  const [more, setMore] = useState(false);
  const [sort, setSort] = useState("new");
  const facets: [string, (s: Spool) => string[]][] = [
    ["Material", (s) => [s.material]], ["Brand", (s) => [s.brand ?? "Unknown brand"]], ["Color", (s) => [...new Set([s.color, ...s.more_colors].map(hueOf))]],
    ["Finish", (s) => [FINISH[s.finish]]], ["Where", (s) => [isIn(s)?.printer ?? s.location ?? "No place yet"]],
  ];
  const asked = words(q).split(/\s+/).filter(Boolean);
  const fits = (s: Spool) => {
    const text = words([titleOf(s), colorWords(s), FINISH[s.finish], placeOf(s, d), `no. ${s.id}`].join(" "));
    return asked.every((w) => text.includes(w)) && facets.every(([k, of]) => !f[k] || of(s).includes(f[k]));
  };
  const shown = d.spools.filter(fits).sort(SORTS[sort]);
  // identical spools stand together, where the first of them would be
  const rows = shown.filter((s, i) => shown.findIndex((x) => x.stock === s.stock) === i).map((s) => {
    const mine = shown.filter((x) => x.stock === s.stock), all = d.stock.find((g) => g.stock === s.stock)!;
    const g = mine.length === all.spools.length ? all : { stock: s.stock, spools: mine.map((x) => x.id), in_printer: mine.filter(isIn).length, open: mine.filter((x) => !isIn(x) && !x.sealed).length, sealed: mine.filter((x) => !isIn(x) && x.sealed).length, left_g: mine.reduce((n, x) => n + x.left_g, 0) };
    return { s, g };
  });
  const sealed = d.stock.reduce((n, g) => n + g.sealed, 0);
  const narrowed = asked.length > 0 || Object.values(f).some(Boolean);
  return (
    <section className="stack">
      <div className="page-head"><div><h2>In stock</h2><p className="soft">{many(d.spools.length)}, {grams(d.spools.reduce((n, s) => n + s.left_g, 0))}{sealed > 0 && `. ${sealed} unopened`}</p></div>{action}</div>
      {d.spools.length > 1 && <div className="spool-finder">
        <div className="search-line"><div className="search-box"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search spools" placeholder="Search spools" value={q} onChange={(e) => setQ(e.target.value)} /></div>
          <Button aria-expanded={more} icon={<FunnelSimple size={20} aria-hidden />} onClick={() => setMore(!more)}>Filter</Button></div>
        <div className={more ? "filters on" : "filters"}>{facets.map(([k, of]) => { const each = d.spools.flatMap(of), all = [...new Set(each)].sort(); return (all.length > 1 || f[k]) &&
          <Field key={k} label={k}>{(id) => <select id={id} value={f[k] ?? ""} onChange={(e) => setF({ ...f, [k]: e.target.value })}><option value="">All</option>{all.map((x) => <option key={x} value={x}>{`${x} (${each.filter((y) => y === x).length})`}</option>)}</select>}</Field>; })}
          <Field label="Order">{(id) => <select id={id} value={sort} onChange={(e) => setSort(e.target.value)}><option value="new">Newest first</option><option value="least">Least left</option><option value="most">Most left</option><option value="name">By name</option></select>}</Field></div>
      </div>}
      {narrowed && <div className="row"><span className="soft" role="status">{shown.length} of {many(d.spools.length)}, {grams(shown.reduce((n, s) => n + s.left_g, 0))}</span><Button kind="quiet" onClick={() => { setQ(""); setF({}); }}>Show all</Button></div>}
      <div className="spools">{rows.map(({ s, g }) => g.spools.length > 1 ? <StockRow key={s.stock} g={g} s={s} d={d} onClick={() => openStock(s)} /> : <SpoolRow key={s.id} s={s} d={d} onClick={() => open(s)} />)}</div>
    </section>
  );
}

/** The person's own list of places: a shelf, a dry box, a drawer. */
export function Places({ d, act, onClose }: { d: Data; act: (a: string, b: Record<string, unknown>) => Promise<unknown>; onClose: () => void }) {
  const [sure, setSure] = useState("");
  const save = useAction(async (name: string | null, to: string | null) => { await act("place-names", { name, new: to }); setSure(""); });
  const add = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const form = e.currentTarget, name = String(new FormData(form).get("new")).trim();
    if (name) void save.run(null, name).then(() => form.reset());
  };
  return (
    <Sheet title="Storage places" onClose={onClose}>
      <div className="places">
        {d.places.map((p) => { const n = d.spools.filter((s) => s.location === p).length; return <div key={p}>
          <Field label={n === 1 ? "1 spool" : `${n} spools`}>{(id) => <input id={id} aria-label={`Name of ${p}`} defaultValue={p} maxLength={40} onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }}
            onBlur={(e) => { const to = e.target.value.trim(); if (!to) e.target.value = p; else if (to !== p) void save.run(p, to); }} />}</Field>
          <Button kind="quiet" aria-label={sure === p ? `Yes, remove ${p}` : `Remove ${p}`} icon={<Trash size={20} aria-hidden />} onClick={() => (n && sure !== p ? setSure(p) : void save.run(p, null))}>{sure === p ? "Remove?" : ""}</Button></div>; })}
        <form onSubmit={add}><div><Field label="New place">{(id) => <input id={id} name="new" maxLength={40} placeholder="Bedroom shelf" autoComplete="off" />}</Field><Button type="submit" busy={save.busy}>Add</Button></div></form>
      </div>
      {others(d.places).length > 0 && <div className="stack tight"><h3>Common places</h3><div className="slot-picks">{others(d.places).map((x) => <Button key={x} disabled={save.busy} icon={<Plus size={16} aria-hidden />} aria-label={`Add ${x}`} onClick={() => void save.run(null, x)}>{x}</Button>)}</div></div>}
      {sure && <p className="soft">Its spools stay on your list, without a place.</p>}
      <ErrorNote>{save.error}</ErrorNote>
    </Sheet>
  );
}
