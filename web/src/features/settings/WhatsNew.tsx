import { ArrowLeft } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { brand, load } from "../../lib/api";
import { Button, Choices, ErrorNote, Page, Skeleton } from "../../ui";
import "./whatsnew.css";

const Kind = z.enum(["new", "better", "fixed"]);
type Kind = z.infer<typeof Kind>;
const Release = z.object({ at: z.string(), title: z.string(), items: z.array(z.object({ kind: Kind, name: z.string().nullable(), text: z.string() })) });
type Release = z.infer<typeof Release>;
const Changes = z.object({ update: z.enum(["read", "unread"]).nullable(), coming: z.array(Release), releases: z.array(Release) });

const WORD: Record<Kind, string> = { new: "New", better: "Better", fixed: "Fixed" };
const SHOW: { value: Kind | "all"; label: string }[] = [{ value: "all", label: "All" }, ...Kind.options.map((k) => ({ value: k, label: WORD[k] }))];
const day = (at: string) => new Date(at).toLocaleString(undefined, { year: "numeric", month: "long", day: "numeric", hour: "numeric", minute: "2-digit" });

/** Every version and what it brought, newest first. docs/UPDATES.md says how a line gets here. */
export function WhatsNew() {
  const { data, error } = useQuery(load("/api/updates/changes", Changes));
  const [show, setShow] = useState<Kind | "all">("all");
  const [many, setMany] = useState(20);
  const pick = (list: Release[]) => list.map((r) => ({ ...r, items: r.items.filter((i) => show === "all" || i.kind === show) })).filter((r) => r.items.length);
  const coming = pick(data?.coming ?? []), had = pick(data?.releases ?? []);
  return (
    <Page title="What's new" action={<Link to="/settings" className="btn quiet"><ArrowLeft size={20} aria-hidden /><span>Settings</span></Link>}>
      <ErrorNote>{error?.message}</ErrorNote>
      {!data ? !error && <Skeleton /> : <>
        <Choices label="Show" value={show} options={SHOW} onChange={setShow} />
        {data.update && <section className="stack">
          <h2>In the update</h2>
          {coming.map((r) => <One key={r.at + show} r={r} open />)}
          {!coming.length && <p className="soft">{data.update === "unread" ? "Couldn't read what the update changes. You can still install it." : data.coming.length ? "Nothing of this kind." : "This update has no notes."}</p>}
        </section>}
        <section className="stack">
          <h2>{data.update ? "In your version" : `In ${brand.name} now`}</h2>
          {had.slice(0, many).map((r, i) => <One key={r.at + show} r={r} open={show !== "all" || (i === 0 && !data.update)} />)}
          {had.length > many && <div><Button onClick={() => setMany(many + 20)}>Show older versions</Button></div>}
          {!had.length && <p className="soft">{data.releases.length ? "Nothing of this kind." : "The list of changes is missing."}</p>}
        </section>
      </>}
    </Page>
  );
}

function One({ r, open }: { r: Release; open: boolean }) {
  return (
    <details className="card release" open={open}>
      <summary><span><b>{r.title}</b><small className="soft">{day(r.at)}</small></span></summary>
      <ul>{r.items.map((i, n) => <li key={n}><span className={`change ${i.kind}`}>{WORD[i.kind]}</span><p>{i.name && <b>{i.name} </b>}{i.text}</p></li>)}</ul>
    </details>
  );
}
