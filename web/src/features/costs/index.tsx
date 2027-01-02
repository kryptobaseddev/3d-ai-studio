import { ArrowLeft, ArrowSquareOut, CaretLeft, CaretRight, Coins, Cube, Robot, Sparkle } from "@phosphor-icons/react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { call } from "../../lib/api";
import { listPeople } from "../../lib/auth";
import { useMay } from "../../lib/hooks";
import { Button, Choices, Empty, ErrorNote, Page, Skeleton } from "../../ui";
import { both, credits, dollars, Entries, left, month, monthKey, named, number, query, summary, type Asked, type Entry, type Summary } from "./data";
import "./costs.css";

export const CostsSearch = z.object({ month: z.string().regex(/^20\d\d-(0[1-9]|1[0-2])$/).optional(), chat: z.string().optional(), all: z.boolean().optional() }).catch({});
type Search = z.infer<typeof CostsSearch>;

/** What Claude and Meshy cost: a month, or everything of one chat. */
export function Costs({ search }: { search: Search }) {
  const go = useNavigate(), may = useMay();
  const admin = may("admin"), { chat } = search, all = admin && !!search.all && !chat;
  const m = month(search.month), now = month();
  const asked: Asked = chat ? { chat } : { from: m.from, to: m.to, all };
  const { data, error, refetch, isFetching } = useQuery(summary(asked));
  const { data: has } = useQuery(left);
  const { data: people } = useQuery({ queryKey: ["people"], queryFn: listPeople, enabled: admin });
  const show = (s: Search) => void go({ to: "/costs", search: s, replace: true, resetScroll: false });
  const turn = (by: number) => { const d = new Date(m.start.getFullYear(), m.start.getMonth() + by, 1), k = monthKey(d); show({ month: k === monthKey(now.start) ? undefined : k, all: search.all }); };
  const who = (home: string) => (!home ? "Someone who was removed" : people?.people.find((p) => (p.first ? "main" : p.id) === home)?.name ?? "Someone else");
  const t = data?.total, title = chat ? data?.chats?.[0]?.title ?? "One chat" : "Costs";
  const days = (k: "usd" | "credits") => (chat || !data ? undefined : daily(data, m.start, m.end, k));

  return (
    <Page title={title} action={chat ? <Link to="/costs" className="btn quiet"><ArrowLeft size={20} aria-hidden /><span>All costs</span></Link>
      : <div className="row month"><Button kind="quiet" aria-label="Month before" disabled={!data?.first || data.first >= m.from} icon={<CaretLeft size={20} />} onClick={() => turn(-1)} />
        <b aria-live="polite">{m.start.toLocaleDateString(undefined, { month: "long", year: "numeric" })}</b>
        <Button kind="quiet" aria-label="Next month" disabled={m.from >= now.from} icon={<CaretRight size={20} />} onClick={() => turn(1)} /></div>}>
      {admin && !chat && (people?.people.length ?? 0) > 1 && <Choices label="Whose" value={all ? "all" : "me"} options={[{ value: "me", label: "Mine" }, { value: "all", label: "Everyone's" }]} onChange={(v) => show({ month: search.month, all: v === "all" || undefined })} />}
      <ErrorNote>{error?.message}</ErrorNote>
      {!data || !t ? error ? <div><Button busy={isFetching} onClick={() => void refetch()}>Try again</Button></div> : <Skeleton /> : <>
        <div className="split">
          <Service name="Claude" figure={dollars(t.usd)} note="Estimated" days={days("usd")} say={dollars} link={admin ? ["Claude Console", "https://platform.claude.com/cost"] : undefined} />
          {(!!t.credits || has?.meshy) && <Service name="Meshy" figure={credits(t.credits, t.credits_sure)} note={has?.left != null ? `${number(has.left)} left` : undefined} days={days("credits")} say={(n) => credits(n)} link={admin ? ["Meshy", "https://www.meshy.ai/workspace"] : undefined} />}
        </div>
        {!t.times ? <Empty icon={<Coins aria-hidden />} title={chat ? "Nothing was spent in this chat" : data.first ? "Nothing was spent this month" : "Nothing was spent yet"} /> : <>
          <div className="split">
            {(!chat || data.what.length > 1) && <Share title="By kind" rows={data.what.map((w) => ({ key: w.what, name: kind(w.what), ...w }))} />}
            {data.people ? <Share title="By person" rows={data.people.map((p) => ({ key: p.home, name: who(p.home), ...p }))} />
              : !chat && !!data.chats?.length && <Share title="By chat" rows={data.chats.map((c) => ({ key: c.chat, name: c.title ?? c.about ?? "A model", by: c.agent, ...c }))} />}
          </div>
          <Ledger asked={asked} who={all ? who : undefined} />
        </>}
      </>}
      {chat && data?.chats?.[0] && !data.chats[0].agent && <div><Link className="btn" to="/chat/$chatId" params={{ chatId: chat }}>Open the chat</Link></div>}
    </Page>
  );
}

const kind = (k: string) => { const [service, what = ""] = k.split(":"); return `${named(what)}${service === "meshy" ? ", Meshy" : ""}`; };

interface Day { at: Date; n: number }
/** Every day of the month that has begun, with what it cost. */
function daily(d: Summary, start: Date, end: Date, k: "usd" | "credits"): Day[] {
  const sums = new Map<number, number>(), last = Math.min(end.getTime(), Date.now() + 1);
  for (const q of d.times) { const x = new Date(q.at * 1000), key = x.getDate(); sums.set(key, (sums.get(key) ?? 0) + q[k]); }
  const out: Day[] = [];
  for (let at = new Date(start); at.getTime() < last; at = new Date(at.getFullYear(), at.getMonth(), at.getDate() + 1)) out.push({ at, n: sums.get(at.getDate()) ?? 0 });
  return out;
}

function Service({ name, figure, note, days, say, link }: { name: string; figure: string; note?: string; days?: Day[]; say: (n: number) => string; link?: [string, string] }) {
  return (
    <section className="card service">
      <header><h2>{name}</h2>{link && <a href={link[1]} target="_blank" rel="noreferrer">{link[0]}<ArrowSquareOut size={16} aria-hidden /></a>}</header>
      <p className="figure"><b>{figure}</b>{note && <span className="soft">{note}</span>}</p>
      {days?.some((d) => d.n) && <Bars name={name} days={days} say={say} />}
    </section>
  );
}

/** One bar a day, on the month's whole width. The day under the finger or the arrow keys is read out above. */
function Bars({ name, days, say }: { name: string; days: Day[]; say: (n: number) => string }) {
  const [on, setOn] = useState<number | null>(null);
  const top = Math.max(...days.map((d) => d.n)), first = days[0]!.at, all = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate();
  const at = on === null ? null : days[on], most = days.findIndex((d) => d.n === top), told = at ?? days[most]!;
  const put = (e: React.PointerEvent) => { const b = e.currentTarget.getBoundingClientRect(); setOn(Math.max(0, Math.min(days.length - 1, Math.floor(((e.clientX - b.left) / b.width) * all)))); };
  const step = (e: React.KeyboardEvent) => { const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key]; if (by) { e.preventDefault(); setOn(Math.max(0, Math.min(days.length - 1, (on ?? most) + by))); } };
  return (
    <figure className="bars">
      <figcaption><b>{say(told.n)}</b> <span className="soft">{told.at.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" })}{at ? "" : ", the most"}</span></figcaption>
      <div className="plot" role="slider" tabIndex={0} aria-label={`${name}, day by day`} aria-valuemin={1} aria-valuemax={days.length} aria-valuenow={(on ?? most) + 1} aria-valuetext={`${told.at.toLocaleDateString(undefined, { month: "long", day: "numeric" })}: ${say(told.n)}`}
        onPointerMove={put} onPointerDown={put} onPointerLeave={() => setOn(null)} onBlur={() => setOn(null)} onKeyDown={step}>
        {Array.from({ length: all }, (_, i) => <i key={i} className={on === i ? "on" : undefined}>{!!days[i]?.n && <span style={{ height: `max(3px, ${(days[i].n / top) * 100}%)` }} />}</i>)}
      </div>
      <div className="axis" aria-hidden><span>1</span><span>{Math.ceil(all / 2)}</span><span>{all}</span></div>
    </figure>
  );
}

type Part = { key: string; name: string; by?: string | null; chat?: string; usd: number | null; credits: number | null; credits_sure: number | null };
const FEW = 6;
function Share({ title, rows }: { title: string; rows: Part[] }) {
  const [every, setEvery] = useState(false);
  const row = (r: Part) => <><span>{r.name}{r.by && <small className="soft">{r.by}</small>}</span><b>{both(r)}</b></>;
  return (
    <section className="card share"><h2>{title}</h2>
      <ul>{rows.slice(0, every ? undefined : FEW).map((r) => <li key={r.key}>{r.chat ? <Link to="/costs" search={{ chat: r.chat }}>{row(r)}<CaretRight size={16} aria-hidden /></Link> : <div>{row(r)}</div>}</li>)}</ul>
      {rows.length > FEW && !every && <div><Button kind="quiet" onClick={() => setEvery(true)}>Show all {rows.length}</Button></div>}
    </section>
  );
}

const day = (s: number) => new Date(s * 1000).toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" });
const clock = (s: number) => new Date(s * 1000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });

/** Every single cost, newest first. */
function Ledger({ asked, who }: { asked: Asked; who?: (home: string) => string }) {
  const { data, error, hasNextPage, isFetchingNextPage, fetchNextPage } = useInfiniteQuery({
    queryKey: ["/api/costs/entries", query(asked)], initialPageParam: 0,
    queryFn: ({ pageParam, signal }) => call(Entries, `/api/costs/entries?${query(asked)}${pageParam ? `&before=${pageParam}` : ""}`, undefined, { signal }),
    getNextPageParam: (p) => (p.more ? p.entries.at(-1)?.id : undefined),
  });
  const days = new Map<string, Entry[]>();
  for (const e of data?.pages.flatMap((p) => p.entries) ?? []) days.set(day(e.at), [...(days.get(day(e.at)) ?? []), e]);
  return <section className="stack ledger">
    {!data && !error && <Skeleton />}
    {[...days].map(([name, list]) => <div key={name} className="stack"><h2>{name}</h2><ul className="card">{list.map((e) => <li key={e.id}><Row e={e} who={who} /></li>)}</ul></div>)}
    <ErrorNote>{error?.message}</ErrorNote>
    {hasNextPage && <div><Button busy={isFetchingNextPage} onClick={() => void fetchNextPage()}>Show older</Button></div>}
  </section>;
}

function Row({ e, who }: { e: Entry; who?: (home: string) => string }) {
  const Icon = e.agent ? Robot : e.service === "meshy" ? Cube : Sparkle;
  const facts: [string, string][] = e.service === "meshy" ? [["Credits", e.sure ? "Confirmed by Meshy" : "Estimate"]]
    : [...(e.model ? [["Model", e.model.replace(/^claude-/, "").replaceAll("-", " ").replace(/^(\w)/, (c) => c.toUpperCase()).replace(/(\d) (\d)/, "$1.$2")] as [string, string]] : []),
      ...([["Read", e.fresh], ["Kept for later", e.written], ["Read again", e.cached], ["Written", e.answered]] as const).flatMap(([k, n]): [string, string][] => (n ? [[k, `${number(n)} tokens`]] : [])),
      ...(e.calls > 1 ? [["Steps", String(e.calls)] as [string, string]] : []), ...(e.searches ? [["Web searches", String(e.searches)] as [string, string]] : []),
      ...(!e.sure && e.what !== "before" ? [["Price", "Guessed, this model is new"] as [string, string]] : [])];
  return (
    <details>
      <summary><Icon size={22} aria-hidden /><span className="what"><b>{named(e.what)}{e.service === "meshy" ? ", Meshy" : ""}</b>{e.about && <span>{e.about}</span>}
        <small className="soft">{[clock(e.at), e.agent, who?.(e.home)].filter(Boolean).join(", ")}</small></span>
        <b className="cost">{both({ ...e, credits_sure: e.sure })}</b></summary>
      <dl>{facts.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      {e.chat && !who && <Link to="/costs" search={{ chat: e.chat }}>This chat's costs</Link>}
    </details>
  );
}
