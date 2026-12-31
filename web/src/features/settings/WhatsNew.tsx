import { ArrowLeft } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { brand } from "../../lib/api";
import { Button, Choices, ErrorNote, Page, Skeleton } from "../../ui";
import { called, changes, Kind, type Release, when } from "./changes";
import "./whatsnew.css";

const WORD: Record<Kind, string> = { new: "New", better: "Better", fixed: "Fixed" };
const SHOW: { value: Kind | "all"; label: string }[] = [{ value: "all", label: "All" }, ...Kind.options.map((k) => ({ value: k, label: WORD[k] }))];

/** The entries of one version, with what is left of each. One without a number stands alone. */
function together(list: Release[]) {
  const out: Release[][] = [];
  for (const r of list) { const last = out.at(-1); if (last && r.version && last[0]!.version === r.version) last.push(r); else out.push([r]); }
  return out;
}

/** Every version and what it brought, newest first. docs/UPDATES.md says how a line gets here. */
export function WhatsNew() {
  const { data, error } = useQuery(changes);
  const [show, setShow] = useState<Kind | "all">("all");
  const [many, setMany] = useState(20);
  const pick = (list: Release[]) => together(list.map((r) => ({ ...r, items: r.items.filter((i) => show === "all" || i.kind === show) })).filter((r) => r.items.length));
  const coming = pick(data?.coming ?? []), had = pick(data?.releases ?? []);
  return (
    <Page title="What's new" action={<Link to="/settings" className="btn quiet"><ArrowLeft size={20} aria-hidden /><span>Settings</span></Link>}>
      <ErrorNote>{error?.message}</ErrorNote>
      {!data ? !error && <Skeleton /> : <>
        <Choices label="Show" value={show} options={SHOW} onChange={setShow} />
        {data.update && <section className="stack">
          <h2>{data.new?.version ? `Ready to install: ${called(data.new)}` : "Ready to install"}</h2>
          {coming.map((g) => <One key={g[0]!.at + show} group={g} open />)}
          {!coming.length && <p className="soft">{data.update === "unread" ? "Couldn't read what the update changes. You can still install it." : data.coming.length ? "Nothing of this kind." : "This update has no notes."}</p>}
        </section>}
        <section className="stack">
          <h2>{data.here?.version ? `You have ${called(data.here)}` : data.update ? "In your version" : `In ${brand.name} now`}</h2>
          {had.slice(0, many).map((g, i) => <One key={g[0]!.at + show} group={g} open={show !== "all" || (i === 0 && !data.update)} />)}
          {had.length > many && <div><Button onClick={() => setMany(many + 20)}>Show older versions</Button></div>}
          {!had.length && <p className="soft">{data.releases.length ? "Nothing of this kind." : "The list of changes is missing."}</p>}
        </section>
      </>}
    </Page>
  );
}

const Items = ({ r }: { r: Release }) => <ul>{r.items.map((i, n) => <li key={n}><span className={`change ${i.kind}`}>{WORD[i.kind]}</span><p>{i.name && <b>{i.name} </b>}{i.text}</p></li>)}</ul>;

function One({ group, open }: { group: Release[]; open: boolean }) {
  const r = group[0]!, more = group.length - 1;
  return (
    <details className="card release" open={open}>
      <summary><span><small className="soft">{r.version && <b>{r.version}</b>}{when(r.out)}</small><strong>{r.title}{more > 0 && `, and ${more} more`}</strong></span></summary>
      {more ? group.map((x) => <section key={x.at}><h3>{x.title}</h3><Items r={x} /></section>) : <Items r={r} />}
    </details>
  );
}
