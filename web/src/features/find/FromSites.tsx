import { CaretRight } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { call, load } from "../../lib/api";
import { ErrorNote, Sheet, Skeleton } from "../../ui";
import { GetIt, LinkView } from "./parts";
import { Pages, SITE, Search, type Found } from "./types";

/** Models on the sites that have no search for apps. Claude's web search finds the pages; the app never opens them. */
export function FromSites({ q }: { q: string }) {
  const [open, setOpen] = useState<Found | null>(null);
  // each new search costs a little, so an answer is kept for as long as the page is
  const { data, error, isPending } = useQuery({ queryKey: ["/api/find/web", q], queryFn: ({ signal }) => call(Pages, "/api/find/web", { q }, { signal }), staleTime: Infinity, retry: false, refetchOnWindowFocus: false });
  if (data && !data.connected) return null;
  return (
    <section className="stack">
      <h2>From MakerWorld, Printables and more</h2>
      <ErrorNote>{error?.message}</ErrorNote>
      {isPending && <Skeleton rows={3} />}
      {data && !data.results.length && <p className="soft">Nothing there for "{q}".</p>}
      <ul className="find-found">{data?.results.map((r) => (
        <li key={r.page}><button type="button" onClick={() => setOpen(r)}><span><b>{r.title}</b><small>{[r.creator && `by ${r.creator}`, SITE[r.site]].filter(Boolean).join(", ")}</small></span><CaretRight size={20} aria-hidden /></button></li>))}
      </ul>
      {open && <Sheet title={open.title} onClose={() => setOpen(null)}><Get r={open} /></Sheet>}
    </section>
  );
}

/** Thingiverse can be fetched when it is connected. The rest take two steps. */
function Get({ r }: { r: Found }) {
  const { data, error } = useQuery({ ...load(`/api/find/search?${new URLSearchParams({ q: r.page })}`, Search), staleTime: 300_000, retry: false });
  if (error) return <ErrorNote>{error.message}</ErrorNote>;
  if (!data?.link) return <Skeleton rows={2} />;
  return data.link.model ? <LinkView l={data.link} /> : <GetIt site={data.link.name} page={data.link.page} tip={data.link.tip} />;
}
