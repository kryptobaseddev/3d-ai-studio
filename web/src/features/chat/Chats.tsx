import { CaretRight, ChatCircleDots, MagnifyingGlass, NotePencil, PencilSimple } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { api, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { ago } from "../../lib/text";
import { Button, Empty, ErrorNote, Field, Page, Sheet, Skeleton } from "../../ui";

const One = z.object({ chat: z.string(), title: z.string(), said: z.string().nullable().optional(), at: z.number(), preview: z.string().nullable(), busy: z.boolean().optional() });
type One = z.infer<typeof One>;
export const chats = load("/api/chats", z.object({ chats: z.array(One) }));
export const ChatsSearch = z.object({ q: z.string().optional() }).catch({});

/** On Home: the newest few, and the way to all of them. */
export function Recent() {
  const { data, error } = useQuery(chats);
  if (!data) return error ? <section className="stack"><h2>Your chats</h2><ErrorNote>{error.message}</ErrorNote></section> : null;
  if (!data.chats.length) return null;
  return (
    <section className="stack"><div className="chats-head"><h2>Your chats</h2><Link to="/chats" className="btn quiet"><span>All chats</span><CaretRight size={18} aria-hidden /></Link></div>
      <div className="grid">{data.chats.slice(0, 8).map((c) => (
        <Link key={c.chat} to="/chat/$chatId" params={{ chatId: c.chat }} className="tile">
          {c.preview ? <img src={c.preview} alt="" loading="lazy" /> : <div className="blank">No model yet</div>}<b>{c.title}</b><span>{ago(c.at)}</span></Link>))}</div>
    </section>
  );
}

const has = (c: One, q: string) => { const all = `${c.title} ${c.said ?? ""}`.toLowerCase(); return q.toLowerCase().split(/\s+/).every((w) => all.includes(w)); };

/** Every chat there is. */
export function Chats({ q }: { q: string }) {
  const go = useNavigate();
  const set = (v: string) => void go({ to: "/chats", search: { q: v || undefined }, replace: true, resetScroll: false });
  return <Page title="Chats" action={<Link to="/" className="btn"><NotePencil size={20} aria-hidden /><span>New design</span></Link>}><List q={q} set={set} /></Page>;
}

/** The chats with a search above them. `pick` opens one in place, for the chat beside a page. */
export function List({ q, set, pick, here }: { q: string; set: (q: string) => void; pick?: (chat: string) => void; here?: string | null }) {
  const { data, error, refetch, isFetching } = useQuery(chats);
  const [naming, setNaming] = useState<One>();
  if (!data) return error ? <><ErrorNote>{error.message}</ErrorNote><div><Button busy={isFetching} onClick={() => void refetch()}>Try again</Button></div></> : <Skeleton />;
  if (!data.chats.length) return <Empty icon={<ChatCircleDots aria-hidden />} title="No chats yet" />;
  const found = data.chats.filter((c) => has(c, q.trim()));
  return <>
    {(data.chats.length > 6 || q) && <label className="p-search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search your chats" placeholder="Search" value={q} onChange={(e) => set(e.target.value)} /></label>}
    {found.length ? <ul className="chats">{found.map((c) => {
      const what = <>{c.preview ? <img src={c.preview} alt="" loading="lazy" /> : <span className="blank"><ChatCircleDots size={24} aria-hidden /></span>}
        <span><b>{c.title}</b>{c.said && c.said !== c.title && <small>{c.said}</small>}<small>{c.busy ? "Working now" : ago(c.at)}</small></span></>;
      return <li key={c.chat}>
        {pick ? <button type="button" className="chat-row" aria-current={here === c.chat || undefined} onClick={() => pick(c.chat)}>{what}</button> : <Link to="/chat/$chatId" params={{ chatId: c.chat }} className="chat-row">{what}</Link>}
        <button type="button" className="shut" aria-label={`Rename ${c.title}`} title="Rename" onClick={() => setNaming(c)}><PencilSimple size={20} aria-hidden /></button></li>; })}</ul>
      : <p className="soft">Nothing found.</p>}
    {naming && <Rename c={naming} done={() => setNaming(undefined)} />}
  </>;
}

function Rename({ c, done }: { c: One; done: () => void }) {
  const [name, setName] = useState(c.title);
  const all = useQueryClient();
  const save = useAction(async () => { await api("/api/chats", { chat: c.chat, name }); await all.invalidateQueries({ queryKey: chats.queryKey }); done(); });
  return <Sheet title="Rename" onClose={done}>
    <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
      <Field label="Name">{(id) => <input id={id} value={name} maxLength={60} autoFocus onFocus={(e) => e.target.select()} onChange={(e) => setName(e.target.value)} />}</Field>
      <ErrorNote>{save.error}</ErrorNote>
      <div><Button kind="main" type="submit" busy={save.busy} disabled={!name.trim()}>Save</Button></div>
    </form></Sheet>;
}
