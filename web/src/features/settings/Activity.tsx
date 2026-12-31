import { ArrowLeft, CheckCircle, Info, Warning, WarningCircle } from "@phosphor-icons/react";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { z } from "zod";
import { call } from "../../lib/api";
import { Button, Choices, Empty, ErrorNote, Field, Page, Skeleton } from "../../ui";
import "./activity.css";

const Kind = z.enum(["error", "alert", "info"]);
const Entry = z.object({
  id: z.string(), at: z.number(), last: z.number(), count: z.number(), kind: Kind, part: z.string(), code: z.string(), says: z.string(),
  fields: z.record(z.string(), z.union([z.string(), z.number(), z.boolean()])), version: z.string().nullable(),
  printer: z.object({ id: z.number(), model: z.string().nullable(), name: z.string().nullish() }).nullable(),
});
type Entry = z.infer<typeof Entry>;
const Log = z.object({ entries: z.array(Entry), next: z.string().nullable(), parts: z.array(z.string()) });

export const ActivitySearch = z.object({ kind: Kind.optional(), part: z.string().optional() }).catch({});
type Search = z.infer<typeof ActivitySearch>;

const SHOW: { value: z.infer<typeof Kind> | "all"; label: string }[] = [{ value: "all", label: "All" }, { value: "error", label: "Errors" }, { value: "alert", label: "Alerts" }, { value: "info", label: "Info" }];
const LOOK = { error: { Icon: WarningCircle, word: "Error" }, alert: { Icon: Warning, word: "Alert" }, info: { Icon: Info, word: "Info" } };
const named = (s: string) => s[0]!.toUpperCase() + s.slice(1).replaceAll("_", " ");
const day = (s: number) => {
  const d = new Date(s * 1000), today = new Date(), before = new Date();
  before.setDate(today.getDate() - 1);
  return d.toDateString() === today.toDateString() ? "Today" : d.toDateString() === before.toDateString() ? "Yesterday"
    : d.toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" });
};
const clock = (s: number) => new Date(s * 1000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });

/** What went wrong and what happened, newest first. The engine decides who sees what (harness/studio3d/journal.py). */
export function Activity({ search }: { search: Search }) {
  const navigate = useNavigate();
  const show = (s: Search) => void navigate({ to: "/log", search: { ...search, ...s }, replace: true, resetScroll: false });
  const { data, error, hasNextPage, isFetchingNextPage, fetchNextPage } = useInfiniteQuery({
    queryKey: ["/api/log", search.kind ?? "", search.part ?? ""], initialPageParam: "",
    queryFn: ({ pageParam, signal }) => call(Log, `/api/log?${new URLSearchParams({ kind: search.kind ?? "", part: search.part ?? "", before: pageParam })}`, undefined, { signal }),
    getNextPageParam: (p) => p.next ?? undefined,
    placeholderData: (was) => was,
  });
  // one that happened again while more was loaded is in two pages
  const list = [...new Map(data?.pages.flatMap((p) => p.entries).map((e) => [e.id, e])).values()];
  const days = new Map<string, Entry[]>();
  for (const e of list) days.set(day(e.last), [...(days.get(day(e.last)) ?? []), e]);
  const parts = data?.pages[0]?.parts ?? [];
  return (
    <Page title="Activity" action={<Link to="/settings" className="btn quiet"><ArrowLeft size={20} aria-hidden /><span>Settings</span></Link>}>
      <ErrorNote>{error?.message}</ErrorNote>
      {!data ? !error && <Skeleton /> : <>
        <div className="activity-pick">
          <Choices label="Show" value={search.kind ?? "all"} options={SHOW} onChange={(k) => show({ kind: k === "all" ? undefined : k })} />
          <Field label="Part">{(id) => <select id={id} value={search.part ?? ""} onChange={(e) => show({ part: e.target.value || undefined })}>
            <option value="">All parts</option>{parts.map((p) => <option key={p} value={p}>{named(p)}</option>)}</select>}</Field>
        </div>
        {[...days].map(([name, entries]) => <section key={name} className="stack"><h2>{name}</h2><ul className="card activity">{entries.map((e) => <Row key={e.id} e={e} />)}</ul></section>)}
        {!list.length && <Empty icon={<CheckCircle aria-hidden />} title={search.kind || search.part ? "Nothing of this kind" : "Nothing has happened yet"}
          action={search.kind || search.part ? <Button onClick={() => show({ kind: undefined, part: undefined })}>Show everything</Button> : undefined} />}
        {hasNextPage && <div><Button busy={isFetchingNextPage} onClick={() => void fetchNextPage()}>Show older</Button></div>}
      </>}
    </Page>
  );
}

function Row({ e }: { e: Entry }) {
  const { Icon, word } = LOOK[e.kind];
  const facts = Object.entries(e.fields).map(([k, v]) => `${named(k)}: ${v === true ? "yes" : v === false ? "no" : v}`);
  return (
    <li>
      <Icon className={e.kind} size={22} weight="fill" role="img" aria-label={word} />
      <div>
        <p><b>{e.says}</b></p>
        {e.printer && <p>{e.printer.name ?? `${e.printer.model?.toUpperCase() ?? "A printer"} that was removed`}</p>}
        {facts.length > 0 && <p>{facts.join(", ")}</p>}
        {e.count > 1 && <p>{e.count} times since {day(e.at) === day(e.last) ? clock(e.at) : `${day(e.at)}, ${clock(e.at)}`}</p>}
        <small className="soft"><time dateTime={new Date(e.last * 1000).toISOString()}>{clock(e.last)}</time><span>{named(e.part)}</span><code>{e.code}</code>{e.version && <span>{e.version}</span>}</small>
      </div>
    </li>
  );
}
