import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { load } from "../../lib/api";
import { Button, ErrorNote, Field, Page } from "../../ui";
import { FILES, useUpload } from "../prints/upload";

const Links = z.object({ links: z.array(z.object({ site: z.string(), url: z.string() })) });

/** Opens the search on each site. The search inside the app replaces this screen. */
export function Find({ q }: { q?: string }) {
  const navigate = useNavigate();
  const [text, setText] = useState(q ?? "");
  const { data, error } = useQuery({ ...load(`/api/links?q=${encodeURIComponent(q ?? "")}`, Links), enabled: !!q });
  const up = useUpload();
  return (
    <Page title="Find a model" intro="Search the big free libraries. Download the one you like, then open it here.">
      <form className="card" onSubmit={(e) => { e.preventDefault(); void navigate({ to: "/find", search: { q: text } }); }}>
        <Field label="What are you looking for?">{(id) => <input id={id} type="search" value={text} onChange={(e) => setText(e.target.value)} placeholder="Phone stand" required />}</Field>
        <Button kind="main" type="submit">Search</Button>
      </form>
      <ErrorNote>{error?.message ?? up.error}</ErrorNote>
      {data && <section className="stack"><h2>See "{q}" on</h2><div className="row">{data.links.map((l) => <a key={l.site} className="btn" href={l.url} target="_blank" rel="noopener noreferrer">{l.site}</a>)}</div></section>}
      {data && <div><label className="btn">Open the file I downloaded<input type="file" accept={FILES} onChange={(e) => void up.run(e.target.files?.[0])} /></label></div>}
    </Page>
  );
}
