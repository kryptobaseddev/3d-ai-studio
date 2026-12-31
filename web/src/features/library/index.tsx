import { Books, CheckCircle, Circle, Cube, DownloadSimple, Eye, EyeSlash, FolderSimple, MagnifyingGlass, Plus, Star, Trash, UsersThree } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useDeferredValue, useState, type DragEvent, type ReactNode } from "react";
import { z } from "zod";
import { api, call } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, Empty, ErrorNote, Page, Sheet, Skeleton } from "../../ui";
import { Kind } from "../../ui/Kind";
import { Menu } from "../../ui/Menu";
import { ScrollRow } from "../../ui/ScrollRow";
import { catalogQuery, Picture, type Tool } from "../tools/catalog";
import { AddToLibrary } from "./Add";
import { shelf, useFresh, useShelfMark, type Item } from "./data";
import { fromDrop, type Picked } from "./files";
import { CollectionField, DeleteItems } from "./OneModel";
import "../prints/prints.css";
import "../tools/tools.css";
import "./library.css";

const SHOW = { app: "Bambuly", mine: "Mine", shared: "Shared with me", star: "Starred", hide: "Hidden" } as const;
type Show = keyof typeof SHOW;

/** Search and filters live in the address, so Back returns to the same list. */
export const LibrarySearch = z.object({
  tab: z.enum(["models", "templates"]).optional(), q: z.string().optional(), show: z.enum(["app", "mine", "shared", "star", "hide"]).optional(), in: z.string().optional(),
}).catch({});
type Search = z.infer<typeof LibrarySearch>;

/** A model or a template, as this page shows it. */
interface Row { id: string; name: string; line: string; words: string; group: string; collection: string; from: Show; shared: boolean; star: boolean; hide: boolean; creator: string; item?: Item; tool?: Tool }
const ofItem = (m: Item): Row => ({ id: m.id, name: m.name, line: m.collection, words: `${m.name} ${m.note} ${m.collection} ${m.creator} ${m.by ?? ""}`, group: "", collection: m.collection, from: m.mine ? "mine" : "shared", shared: m.shared, star: m.star, hide: m.hide, creator: m.creator, item: m });
const ofTool = (t: Tool): Row => ({ id: t.id, name: t.name, line: t.blurb, words: `${t.name} ${t.blurb} ${(t.keywords ?? []).join(" ")} ${t.collection ?? ""} ${t.creator ?? ""}`, group: t.group, collection: t.collection ?? "", from: t.from ?? "app", shared: !!t.shared, star: !!t.star, hide: !!t.hide, creator: t.creator ?? "", tool: t });
const spaced = (s: string) => ` ${s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ")}`;
const within = (c: string, at: string) => c === at || c.startsWith(`${at}/`);

export function Library({ search }: { search: Search }) {
  const { data, error } = useQuery(shelf);
  const { data: catalog, error: bad } = useQuery(catalogQuery);
  const navigate = useNavigate();
  const mark = useShelfMark();
  const [adding, setAdding] = useState<{ first?: Promise<Picked[]> }>();
  const [picked, setPicked] = useState<Set<string>>();
  const [over, setOver] = useState(false);
  const words = spaced(useDeferredValue(search.q ?? "")).split(" ").filter(Boolean);
  if (!data || !catalog) return <Page title="Library">{error ?? bad ? <ErrorNote>{(error ?? bad)!.message}</ErrorNote> : <Skeleton rows={4} height={96} />}</Page>;

  // a finished shape is a model to everyone who sees it, however it came in
  const fixed = (t: Tool) => t.from !== "app" && !t.adjustable;
  const models = [...data.models.map(ofItem), ...catalog.tools.filter(fixed).map(ofTool)], templates = catalog.tools.filter((t) => !fixed(t)).map(ofTool);
  const tab = search.tab ?? (models.length || search.show || search.q ? "models" : "templates");
  const all = tab === "models" ? models : templates;
  const set = (s: Partial<Search>) => { setPicked(undefined); void navigate({ to: "/library", search: Object.fromEntries(Object.entries({ ...search, tab, ...s }).filter(([, v]) => v)), replace: true }); };
  const fits = (r: Row, s?: Show) => (s === "hide" ? r.hide : !r.hide && (!s || (s === "star" ? r.star : r.from === s)));
  const shows = (Object.keys(SHOW) as Show[]).filter((s) => s === search.show || all.some((r) => fits(r, s)) && !(s === "app" && all.every((r) => r.from === "app")) && !(s === "mine" && all.every((r) => r.from === "mine")));
  const shown = all.filter((r) => fits(r, search.show));
  const places = [...new Set(shown.flatMap((r) => r.collection ? r.collection.split("/").map((_, i, a) => a.slice(0, i + 1).join("/")) : []))].sort((a, b) => a.localeCompare(b));
  const groups = catalog.groups.filter((g) => shown.some((r) => r.group === g.id && r.tool));
  const inside = (r: Row) => !search.in || (search.in.startsWith("group:") ? r.group === search.in.slice(6) : within(r.collection, search.in));
  // the start of a word first, so "pen" doesn't bring up everything that opens; anywhere in a word when that finds nothing
  const starts = (r: Row) => words.every((w) => spaced(r.words).includes(` ${w}`)), strict = [...models, ...templates].some((r) => !r.hide && starts(r));
  const said = (r: Row) => strict ? starts(r) : words.every((w) => spaced(r.words).includes(w));
  const rows = shown.filter((r) => inside(r) && said(r));
  // a search looks in the other list too, and says what it found there
  const other = tab === "models" ? "templates" : "models", there = words.length ? (tab === "models" ? templates : models).filter((r) => !r.hide && said(r)).length : 0;
  const across = there > 0 && <Button onClick={() => set({ tab: other, show: undefined, in: undefined })}>{there} in {other === "models" ? "Models" : "Templates"}</Button>;
  const chosen = rows.filter((r) => picked?.has(r.id));
  const flip = (id: string) => setPicked((o) => { const n = new Set(o); if (!n.delete(id)) n.add(id); return n; });
  const drag = { onDragOver: (e: DragEvent) => { if (e.dataTransfer.types.includes("Files")) { e.preventDefault(); setOver(true); } },
    onDragLeave: (e: DragEvent) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false); },
    onDrop: (e: DragEvent) => { if (!e.dataTransfer.types.includes("Files")) return; e.preventDefault(); setOver(false); setAdding({ first: fromDrop(e.dataTransfer) }); } };
  const card = (r: Row) => <Card key={r.id} r={r} big={tab === "models"} on={picked?.has(r.id)} flip={picked && (() => flip(r.id))} star={() => void mark.run(r.id, { star: !r.star })} />;
  const owns = [...data.models, ...catalog.tools].some((x) => x.mine);

  return (
    <div className={over ? "lib over" : "lib"} {...(adding ? {} : drag)}>
      <Page title="Library" action={<div className="row">
        <Button aria-pressed={!!picked} disabled={!rows.length && !picked} onClick={() => setPicked(picked ? undefined : new Set())}>{picked ? "Done" : "Select"}</Button>
        <Button kind="main" icon={<Plus size={20} aria-hidden />} onClick={() => setAdding({})}>Add</Button>
        {owns && <Menu label="More" items={[{ label: "Download all of mine", icon: <DownloadSimple size={20} aria-hidden />, run: () => location.assign("/api/shelf/download") }]} />}</div>}>
        <div className="p-tools">
          <div className="lib-tabs" role="group" aria-label="What to show">{(["models", "templates"] as const).map((t) =>
            <button key={t} type="button" aria-pressed={tab === t} onClick={() => set({ tab: t, show: undefined, in: undefined })}>{t === "models" ? "Models" : "Templates"}</button>)}</div>
          <label className="p-search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label={`Search ${tab}`} placeholder="Search" value={search.q ?? ""} onChange={(e) => set({ q: e.target.value })} /></label>
        </div>
        {(shows.length > 0 || groups.length > 1 || places.length > 0) && <div className="lib-filters">
          <ScrollRow label="Which ones"><button type="button" aria-pressed={!search.show} onClick={() => set({ show: undefined, in: undefined })}>All</button>
            {shows.map((s) => <button key={s} type="button" aria-pressed={search.show === s} onClick={() => set({ show: s, in: undefined })}>{s === "star" && <Star size={16} weight="fill" aria-hidden />}{SHOW[s]}</button>)}</ScrollRow>
          {(groups.length > 1 || places.length > 0) && <select aria-label={tab === "models" ? "Collection" : "Kind or collection"} value={search.in ?? ""} onChange={(e) => set({ in: e.target.value })}>
            <option value="">{tab === "models" ? "Every collection" : "Every kind"}</option>
            {groups.map((g) => <option key={g.id} value={`group:${g.id}`}>{g.name}</option>)}
            {places.map((c) => <option key={c} value={c}>{c.replaceAll("/", " / ")}</option>)}</select>}
        </div>}
        <ErrorNote>{mark.error}</ErrorNote>
        {rows.length > 0 && across && <div className="row">{across}</div>}
        {!rows.length ? words.length > 0 || search.in || search.show ? <Empty icon={<MagnifyingGlass />} title="Nothing matches" action={across || (tab === "templates" && search.q ? <Link className="btn" to="/" search={{ say: search.q }}>Ask for it</Link> : <Button onClick={() => set({ q: undefined, show: undefined, in: undefined })}>Show all</Button>)} />
          : <Empty icon={<Books />} title="No models yet" action={<Button icon={<Plus size={20} aria-hidden />} onClick={() => setAdding({})}>Add files or a folder</Button>} />
          : tab === "models" ? <div className="grid">{rows.map(card)}</div>
            : groups.filter((g) => rows.some((r) => r.group === g.id)).map((g) => <section key={g.id} className="stack"><h2>{g.name}</h2><ul className="tool-list">{rows.filter((r) => r.group === g.id).map(card)}</ul></section>)}
        {picked && <Bar rows={chosen} admin={data.admin} known={all} hidden={search.show === "hide"} done={() => setPicked(undefined)}
          all={<Button kind="quiet" onClick={() => setPicked(new Set(chosen.length === rows.length ? [] : rows.map((r) => r.id)))}>{chosen.length === rows.length ? "Clear" : "Select all"}</Button>} />}
        {adding && <AddToLibrary first={adding.first} admin={data.admin} onClose={() => setAdding(undefined)} />}
      </Page>
    </div>
  );
}

function Card({ r, big, on, flip, star }: { r: Row; big: boolean; on?: boolean; flip?: () => void; star: () => void }) {
  const who = r.from === "shared" ? `From ${r.creator || "someone here"}` : r.from === "mine" && r.shared ? "Shared" : "";
  const picture = r.item ? <img src={`/api/shelf/picture?id=${r.id}&v=${r.item.seen}`} alt="" loading="lazy" draggable={false} /> : <Picture tool={r.tool!} />;
  const inside: ReactNode = <>{picture}<b>{r.name}</b>
    {big ? <span className="lib-line">{who ? <><UsersThree size={16} aria-hidden />{who}</> : r.line || <Kind adjustable={r.item?.adjustable} />}</span> : <span>{r.line}{who && <small><UsersThree size={16} aria-hidden />{who}</small>}</span>}</>;
  const tick = flip && (on ? <CheckCircle className="tick" size={26} weight="fill" aria-hidden /> : <Circle className="tick" size={26} aria-hidden />);
  const starred = !flip && <button type="button" className="star" aria-pressed={r.star} aria-label={`Star ${r.name}`} onClick={star}><Star size={20} weight={r.star ? "fill" : "regular"} aria-hidden /></button>;
  const className = [big && "tile", on && "picked"].filter(Boolean).join(" ");
  const main = flip ? <button type="button" className={className} aria-pressed={!!on} onClick={flip}>{inside}{tick}</button>
    : r.item ? <Link className={className} to="/library/$id" params={{ id: r.id }}>{inside}</Link> : <Link className={className} to="/tools/$id" params={{ id: r.id }}>{inside}</Link>;
  return big ? <div className="lib-tile">{main}{starred}</div> : <li>{main}{starred}</li>;
}

/** What can be done with everything that is ticked. Only what works for all of it is offered. */
function Bar({ rows, admin, known, hidden, all, done }: { rows: Row[]; admin: boolean; known: Row[]; hidden: boolean; all: ReactNode; done: () => void }) {
  const [sheet, setSheet] = useState<"move" | "delete">();
  const [said, say] = useState<string>();
  const may = useMay();
  const fresh = useFresh();
  const mark = useShelfMark();
  const ids = rows.map((r) => r.id);
  const some = rows.length > 0, mine = some && rows.every((r) => r.from === "mine"), others = some && rows.every((r) => r.from !== "app"), on = !rows.every((r) => r.shared);
  const share = useAction(async () => {
    const r = await call(z.object({ failed: z.array(z.object({ name: z.string(), why: z.string() })) }), "/api/shelf/share", { ids, on });
    await fresh();
    if (r.failed.length) say(`${r.failed.length} stayed private. ${r.failed[0].name}: ${r.failed[0].why}.`); else done();
  });
  const icon = { size: 20, "aria-hidden": true } as const;
  return <>
    <ErrorNote>{share.error ?? mark.error ?? said}</ErrorNote>
    <div className="p-bar" role="group" aria-label="With the selected ones">
      <b>{rows.length} selected</b>{all}
      {((mine && (!on || may("share"))) || (admin && others && !on)) && <Button icon={<UsersThree {...icon} />} busy={share.busy} onClick={() => void share.run()}>{on ? "Share" : "Stop sharing"}</Button>}
      {mine && <Button icon={<FolderSimple {...icon} />} onClick={() => setSheet("move")}>Collection</Button>}
      {others && <a className="btn" href={`/api/shelf/download?ids=${ids.join(",")}`} download><DownloadSimple {...icon} /><span>Download</span></a>}
      <Button icon={hidden ? <Eye {...icon} /> : <EyeSlash {...icon} />} disabled={!some} busy={mark.busy} onClick={() => void mark.run(ids, { hide: !hidden }).then(done)}>{hidden ? "Show" : "Hide"}</Button>
      {(mine || (admin && others)) && <Button kind="danger" icon={<Trash {...icon} />} onClick={() => setSheet("delete")}>Delete</Button>}
    </div>
    {sheet === "move" && <Move ids={ids} start={rows.every((r) => r.collection === rows[0].collection) ? rows[0].collection : ""} known={known.map((r) => ({ collection: r.collection, mine: r.from === "mine" }))} onClose={() => setSheet(undefined)} done={done} />}
    {sheet === "delete" && <DeleteItems ids={ids} what={rows.length === 1 ? rows[0].name : `these ${rows.length}`} onClose={() => setSheet(undefined)} onGone={done} />}
  </>;
}

function Move({ ids, start, known, onClose, done }: { ids: string[]; start: string; known: { collection?: string; mine?: boolean }[]; onClose: () => void; done: () => void }) {
  const [collection, setCollection] = useState(start);
  const fresh = useFresh();
  const save = useAction(async () => { await api("/api/shelf/edit", { ids, collection }); await fresh(); onClose(); done(); });
  return (
    <Sheet title="Move to a collection" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
        <CollectionField value={collection} known={known} onChange={setCollection} />
        <ErrorNote>{save.error}</ErrorNote>
        <Button kind="main" type="submit" busy={save.busy}>{collection.trim() ? "Move" : "Take out of collections"}</Button>
      </form>
    </Sheet>
  );
}

/** The person's models, to start a print from. */
export function PickModel({ onPick, busy, empty }: { onPick: (id: string) => void; busy: boolean; empty?: string }) {
  const { data } = useQuery(shelf);
  const [q, setQ] = useState("");
  const models = data?.models.filter((m) => !m.hide) ?? [];
  if (!models.length) return data && empty ? <p className="soft">{empty}</p> : null;
  const hits = models.map(ofItem).filter((r) => q.toLowerCase().split(/\s+/).every((w) => r.words.toLowerCase().includes(w)));
  return (
    <section className="card"><h2>Your Library</h2>
      {models.length > 6 && <label className="p-search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search your Library" placeholder="Search" value={q} onChange={(e) => setQ(e.target.value)} /></label>}
      {!hits.length && <p className="soft">No model matches.</p>}
      <div className="stack">{hits.slice(0, 12).map((r) => <button key={r.id} type="button" className="found lib-found" disabled={busy} onClick={() => onPick(r.id)}><img src={`/api/shelf/picture?id=${r.id}&v=${r.item!.seen}`} alt="" loading="lazy" /><span><b>{r.name}</b>{r.collection && <small>{r.collection}</small>}</span><Cube size={20} aria-hidden /></button>)}</div>
      {hits.length > 12 && <p className="soft">{hits.length - 12} more. Search to find them.</p>}
    </section>
  );
}
