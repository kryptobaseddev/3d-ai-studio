import { MagnifyingGlass, UploadSimple } from "@phosphor-icons/react";
import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { useAction, useApi } from "../../lib/hooks";
import { Button, Choices, ErrorNote, Page, Skeleton } from "../../ui";
import { TokenForm } from "./Connect";
import { DownloadCard, LinkView, ModelSheet, ResultCard, SiteList } from "./parts";
import type { Download, Downloads, Licence, Result, Search, Status } from "./types";
import "./find.css";

const IDEAS = ["Phone stand", "Cable clip", "Wall hook", "Plate holder", "Drawer divider", "Plant pot"];
const SORTS = [{ value: "relevant", label: "Best match" }, { value: "popular", label: "Popular" }, { value: "makes", label: "Most printed" }, { value: "newest", label: "Newest" }] as const;
export type Sort = (typeof SORTS)[number]["value"];

/** `q` and `sort` come from the address, so Back works and a search can be shared. */
export function Find({ q, sort, search }: { q: string; sort: Sort; search: (q: string, sort: Sort) => void }) {
  const { data: status, reload } = useApi<Status>("/api/find");
  const [text, setText] = useState(q);
  useEffect(() => setText(q), [q]);
  const offer = status && !status.thingiverse.connected && <Offer url={status.thingiverse.get_a_token} done={() => void reload()} />;
  return (
    <Page title="Find a model" intro="Search the big model sites, or paste a link to a model.">
      <form className="find-bar" role="search" onSubmit={(e) => { e.preventDefault(); search(text.trim(), sort); }}>
        <MagnifyingGlass size={24} aria-hidden />
        <input type="search" aria-label="What are you looking for?" value={text} onChange={(e) => setText(e.target.value)} placeholder="Phone stand" enterKeyHint="search" autoCapitalize="off" required />
        <Button kind="main" type="submit">Search</Button>
      </form>
      {q ? status && <Results key={q + sort + status.thingiverse.connected} q={q} sort={sort} setSort={(s) => search(q, s)} /> : (
        <section className="stack"><h2 className="sr">Ideas</h2>
          <div className="row">{IDEAS.map((i) => <Button key={i} onClick={() => search(i, sort)}>{i}</Button>)}</div>
        </section>
      )}
      {q && offer}
      <Arrivals />
      {!q && status && <section className="stack"><h2>Look around a site</h2><SiteList sites={status.sites} q="" /></section>}
      {!q && offer}
    </Page>
  );
}

function Offer({ url, done }: { url: string; done: () => void }) {
  return <details className="card find-offer"><summary><span><b>See Thingiverse models right here</b><small>Free, and takes about two minutes, once.</small></span></summary><TokenForm url={url} done={done} /></details>;
}

function Results({ q, sort, setSort }: { q: string; sort: Sort; setSort: (s: Sort) => void }) {
  const [d, setD] = useState<Search | null>(null);
  const [items, setItems] = useState<Result[]>([]);
  const [licences, setLicences] = useState<Record<string, Licence | null>>({});
  const [open, setOpen] = useState<Result | null>(null);
  const page = useAction(async (n: number) => {
    const r = await api<Search>(`/api/find/search?${new URLSearchParams({ q, sort, page: String(n) })}`);
    setD(r);
    if (!r.results?.length) return;
    setItems((old) => [...old, ...r.results.filter((x) => !old.some((o) => o.id === x.id))]);
    const ids = r.results.map((x) => x.id);
    api<{ licences: Record<string, Licence | null> }>(`/api/find/licences?ids=${ids}`)
      .then((l) => setLicences((o) => ({ ...o, ...l.licences })), () => setLicences((o) => ({ ...o, ...Object.fromEntries(ids.map((i) => [i, null])) })));
  });
  const started = useRef(false);
  useEffect(() => { if (!started.current) { started.current = true; void page.run(1); } });
  if (!d) return page.error ? <ErrorNote>{page.error}</ErrorNote> : <Skeleton rows={2} height={180} />;
  if (d.link) return <LinkView l={d.link} />;
  const others = d.sites.filter((s) => !(s.inside && d.connected && !d.problem));
  const elsewhere = <section className="stack"><h2>{d.connected ? "Look on the other sites too" : "Where to look"}</h2><SiteList sites={others} q={q} /></section>;
  return (
    <>
      {d.connected && (
        <section className="stack">
          <div className="find-head"><h2>From Thingiverse</h2>{items.length > 0 && <Choices label="Show first" value={sort} options={[...SORTS]} onChange={setSort} />}</div>
          <ErrorNote>{d.problem ?? page.error}</ErrorNote>
          {!d.problem && items.length === 0 && <p className="soft">Nothing there for "{q}". Try fewer or simpler words, or one of the sites below.</p>}
          <div className="grid">{items.map((r) => <ResultCard key={r.id} r={r} licence={licences[r.id]} open={() => setOpen(r)} />)}</div>
          {d.more && <div className="row"><Button busy={page.busy} onClick={() => void page.run(d.page + 1)}>Show more</Button></div>}
        </section>
      )}
      {elsewhere}
      {open && <ModelSheet id={open.id} title={open.title} onClose={() => setOpen(null)} />}
    </>
  );
}

/** Watches the Downloads folder of the computer that runs the app, and takes files from this device. */
function Arrivals() {
  const { data, reload } = useApi<Downloads>("/api/find/downloads");
  const [added, setAdded] = useState<Download[]>([]);
  const [since] = useState(() => Date.now() / 1000);
  const [all, setAll] = useState(false);
  useEffect(() => { const t = setInterval(() => { if (!document.hidden) void reload(); }, 3000); return () => clearInterval(t); }, [reload]);
  const add = useAction(async (f?: File) => { if (f) { const d = await api<Download>("/api/find/add", f); setAdded((o) => [d, ...o.filter((x) => x.file !== d.file)]); } });
  const drop = useRef(add.run);
  drop.current = add.run;
  useEffect(() => {
    const over = (e: DragEvent) => { if (e.dataTransfer?.types.includes("Files")) e.preventDefault(); };
    const take = (e: DragEvent) => { const f = e.dataTransfer?.files[0]; if (f) { e.preventDefault(); void drop.current(f); } };
    addEventListener("dragover", over); addEventListener("drop", take);
    return () => { removeEventListener("dragover", over); removeEventListener("drop", take); };
  }, []);
  const files = [...added, ...(data?.files ?? [])];
  const isNew = (d: Download) => d.where === "added" || d.modified > since;
  const shown = all ? files : files.slice(0, Math.max(3, files.filter(isNew).length));
  return (
    <section className={files.some(isNew) ? "stack has-new" : "stack"}>
      <div className="find-head">
        <div><h2>Your downloads</h2><p className="soft">{data?.watching === false ? `${data.why} You can also drop it anywhere on this page.` : "Models you download on the computer running this app show up here by themselves. On another device, add the file or drop it anywhere on this page."}</p></div>
        <label className="btn"><UploadSimple size={20} aria-hidden />{add.busy ? "Adding" : "Add a file"}<input type="file" accept=".stl,.3mf,.obj,.ply,.glb,.zip" disabled={add.busy} onChange={(e) => { void add.run(e.target.files?.[0]); e.target.value = ""; }} /></label>
      </div>
      <ErrorNote>{add.error}</ErrorNote>
      <ul className="find-files" aria-live="polite">{shown.map((d) => <DownloadCard key={d.where + d.file} d={d} fresh={isNew(d)} />)}</ul>
      {files.length > shown.length && <div className="row"><Button kind="quiet" onClick={() => setAll(true)}>Show {files.length - shown.length} more</Button></div>}
    </section>
  );
}
