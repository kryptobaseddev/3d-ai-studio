import { MagnifyingGlass, UploadSimple } from "@phosphor-icons/react";
import { useInfiniteQuery, useQueries, useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { call, load } from "../../lib/api";
import { modelFile } from "../../lib/files";
import { useAction } from "../../lib/hooks";
import { Button, Choices, ErrorNote, Page, Skeleton } from "../../ui";
import { TokenForm } from "./Connect";
import { DirectLink, DownloadCard, LinkView, ModelSheet, ResultCard, SiteList } from "./parts";
import { FromSites } from "./FromSites";
import { Download, Licences, Search, downloads, status as statusQuery, type Licence, type Result, type Sort } from "./types";
import "./find.css";

const IDEAS = ["Phone stand", "Cable clip", "Wall hook", "Plate holder", "Drawer divider", "Plant pot"];
const SORTS = [{ value: "relevant", label: "Best match" }, { value: "popular", label: "Popular" }, { value: "makes", label: "Most printed" }, { value: "newest", label: "Newest" }] as const;

/** `q` and `sort` live in the address, so Back works and a search can be shared. */
export function Find({ q = "", sort = "relevant" }: { q?: string; sort?: Sort }) {
  const navigate = useNavigate();
  const search = (q: string, sort: Sort) => void navigate({ to: "/find", search: { q, sort: sort === "relevant" ? undefined : sort } });
  const { data: status, error } = useQuery(statusQuery);
  const [text, setText] = useState(q);
  useEffect(() => setText(q), [q]);
  const offer = status && !status.thingiverse.connected && <Offer url={status.thingiverse.get_a_token} />;
  return (
    <Page title="Find a model">
      <form className="find-bar" role="search" onSubmit={(e) => { e.preventDefault(); search(text.trim(), sort); }}>
        <MagnifyingGlass size={24} aria-hidden />
        <input type="search" aria-label="What are you looking for?" value={text} onChange={(e) => setText(e.target.value)} placeholder="Search or paste link" enterKeyHint="search" autoCapitalize="off" required />
        <Button kind="main" type="submit">Search</Button>
      </form>
      <ErrorNote>{error?.message}</ErrorNote>
      {q && status && isFile(q, status.sites) ? <DirectLink key={q} url={q} /> : q ? <Results key={q + sort} q={q} sort={sort} setSort={(s) => search(q, s)} /> : (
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

/** A web address that isn't a page on one of the model sites: the app can fetch the file behind it. */
function isFile(q: string, sites: { url: string }[]) {
  if (!/^https?:\/\/\S+$/i.test(q)) return false;
  const host = (u: string) => URL.canParse(u) ? new URL(u).hostname.replace(/^www\./, "") : "";
  return !sites.some((s) => host(s.url) === host(q));
}

function Offer({ url }: { url: string }) {
  return <details className="card find-offer"><summary>Show Thingiverse models here</summary><TokenForm url={url} /></details>;
}

function Results({ q, sort, setSort }: { q: string; sort: Sort; setSort: (s: Sort) => void }) {
  const [open, setOpen] = useState<Result | null>(null);
  // kept five minutes, because Thingiverse counts requests
  const found = useInfiniteQuery({
    queryKey: ["/api/find/search", q, sort], staleTime: 300_000, initialPageParam: 1, retry: false, refetchOnWindowFocus: false,
    queryFn: ({ pageParam, signal }) => call(Search, `/api/find/search?${new URLSearchParams({ q, sort, page: String(pageParam) })}`, undefined, { signal }),
    getNextPageParam: (p) => (!p.link && p.more ? p.page + 1 : undefined),
  });
  const pages = found.data?.pages.flatMap((p) => (p.link ? [] : [p])) ?? [];
  const items = [...new Map(pages.flatMap((p) => p.results).map((r) => [r.id, r])).values()];
  const asked = useQueries({ queries: pages.filter((p) => p.results.length).map((p) => ({ ...load(`/api/find/licences?ids=${p.results.map((r) => r.id)}`, Licences), staleTime: 3_600_000, retry: false })) });
  const licences: Record<string, Licence | null> = Object.assign({}, ...asked.map((a) => a.data?.licences));
  const licence = (r: Result) => licences[r.id] ?? (asked.some((a) => a.isPending) ? undefined : null);
  const first = found.data?.pages[0];
  if (!first) return found.error ? <ErrorNote>{found.error.message}</ErrorNote> : <Skeleton rows={2} height={180} />;
  if (first.link) return <LinkView l={first.link} />;
  const d = pages[pages.length - 1];
  const others = d.sites.filter((s) => !(s.inside && d.connected && !d.problem));
  const elsewhere = <section className="stack"><h2>Search on the sites themselves</h2><SiteList sites={others} q={q} /></section>;
  return (
    <>
      {d.connected && (
        <section className="stack">
          <div className="find-head"><h2>From Thingiverse</h2>{items.length > 0 && <Choices label="Show first" value={sort} options={[...SORTS]} onChange={setSort} />}</div>
          <ErrorNote>{d.problem ?? found.error?.message}</ErrorNote>
          {!d.problem && items.length === 0 && <p className="soft">Nothing there for "{q}". </p>}
          <div className="grid">{items.map((r) => <ResultCard key={r.id} r={r} licence={licence(r)} open={() => setOpen(r)} />)}</div>
          {found.hasNextPage && <div className="row"><Button busy={found.isFetchingNextPage} onClick={() => void found.fetchNextPage()}>Show more</Button></div>}
        </section>
      )}
      <FromSites q={q} />
      {elsewhere}
      {open && <ModelSheet id={open.id} title={open.title} onClose={() => setOpen(null)} />}
    </>
  );
}

/** Watches the Downloads folder of the computer that runs the app, and takes files from this device. */
function Arrivals() {
  const { data } = useQuery({ ...downloads, refetchInterval: 3000 });
  const [added, setAdded] = useState<Download[]>([]);
  const [since] = useState(() => Date.now() / 1000);
  const [all, setAll] = useState(false);
  const add = useAction(async (f?: File) => { if (f) { const d = await call(Download, "/api/find/add", await modelFile(f, true)); setAdded((o) => [d, ...o.filter((x) => x.file !== d.file)]); } });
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
        <div><h2>Your downloads</h2></div>
        <label className="btn"><UploadSimple size={20} aria-hidden />{add.busy ? "Adding" : "Add a file"}<input type="file" disabled={add.busy} onChange={(e) => { void add.run(e.target.files?.[0]); e.target.value = ""; }} /></label>
      </div>
      <ErrorNote>{add.error}</ErrorNote>
      <ul className="find-files" aria-live="polite">{shown.map((d) => <DownloadCard key={d.where + d.file} d={d} fresh={isNew(d)} />)}</ul>
      {files.length > shown.length && <div className="row"><Button kind="quiet" onClick={() => setAll(true)}>Show {files.length - shown.length} more</Button></div>}
    </section>
  );
}
