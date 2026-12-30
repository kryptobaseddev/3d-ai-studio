import { ArrowLeft, Eye, EyeSlash, MagnifyingGlass, PencilSimple, Plus, ShareNetwork, Star, Trash } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { Button, ErrorNote, Page, Skeleton } from "../../ui";
import { ScrollRow } from "../../ui/ScrollRow";
import { AddTemplate, DeleteTemplate, EditTemplate } from "./Keep";
import { catalogQuery, Picture, useMark, type Tool } from "./catalog";
import "./tools.css";

type Show = "" | "mine" | "star" | "hide";

export function Manage() {
  const { data, error } = useQuery(catalogQuery);
  const [q, setQ] = useState("");
  const [show, setShow] = useState<Show>("");
  const [open, setOpen] = useState<{ what: "add" | "edit" | "delete"; tool?: Tool } | null>(null);
  const mark = useMark();
  const close = () => setOpen(null);
  if (error) return <Page title="Manage templates"><ErrorNote>{error.message}</ErrorNote></Page>;
  if (!data) return <Page title="Manage templates"><Skeleton rows={6} /></Page>;
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const count = (s: Show) => data.tools.filter((t) => !s || t[s]).length;
  const list = data.tools.filter((t) => (!show || t[show]) && words.every((w) => `${t.name} ${t.blurb}`.toLowerCase().includes(w)))
    .sort((a, b) => Number(!!b.mine) - Number(!!a.mine));
  return (
    <Page title="Manage templates" action={<div className="row">
      <Link className="btn quiet" to="/tools"><ArrowLeft size={20} />Templates</Link>
      {count("mine") > 1 && <a className="btn" href="/api/templates/share" download><ShareNetwork size={20} aria-hidden />Share all mine</a>}
      <Button icon={<Plus size={20} aria-hidden />} onClick={() => setOpen({ what: "add" })}>Add</Button></div>}>
      <div className="search"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search templates" value={q} onChange={(e) => setQ(e.target.value)} /></div>
      <ScrollRow label="Which templates">
        {([["", "All"], ["mine", "Mine"], ["star", "Starred"], ["hide", "Hidden"]] as [Show, string][]).map(([id, name]) =>
          <button key={id} type="button" aria-pressed={show === id} onClick={() => setShow(id)}>{name} {count(id)}</button>)}
      </ScrollRow>
      <ErrorNote>{mark.error}</ErrorNote>
      {!list.length && <p className="soft">Nothing here.</p>}
      <ul className="keep-list">{list.map((t) => (
        <li key={t.id} className={t.hide ? "off" : ""}>
          <Link to="/tools/$id" params={{ id: t.id }}><Picture tool={t} /><span><b>{t.name}</b><small>{data.groups.find((g) => g.id === t.group)?.name}</small></span></Link>
          <div>
            {t.mine && <>
              <Icon label={`Edit ${t.name}`} onClick={() => setOpen({ what: "edit", tool: t })}><PencilSimple size={20} /></Icon>
              <a className="btn quiet" href={`/api/templates/share?ids=${t.id}`} download aria-label={`Share ${t.name}`} title="Share"><ShareNetwork size={20} /></a>
              <Icon label={`Delete ${t.name}`} onClick={() => setOpen({ what: "delete", tool: t })}><Trash size={20} /></Icon></>}
            <Icon label={`Star ${t.name}`} on={!!t.star} onClick={() => void mark.run(t.id, { star: !t.star })}><Star size={20} weight={t.star ? "fill" : "regular"} /></Icon>
            <Icon label={`Hide ${t.name}`} on={!!t.hide} onClick={() => void mark.run(t.id, { hide: !t.hide })}>{t.hide ? <EyeSlash size={20} /> : <Eye size={20} />}</Icon>
          </div>
        </li>))}</ul>
      {open?.what === "add" && <AddTemplate onClose={close} onAdded={() => setShow("mine")} />}
      {open?.what === "edit" && open.tool && <EditTemplate tool={open.tool} groups={data.groups} onClose={close} />}
      {open?.what === "delete" && open.tool && <DeleteTemplate tool={open.tool} onClose={close} />}
    </Page>
  );
}

function Icon({ label, on, onClick, children }: { label: string; on?: boolean; onClick: () => void; children: React.ReactNode }) {
  return <button type="button" className="btn quiet" aria-label={label} title={label.split(" ")[0]} aria-pressed={on} onClick={onClick}>{children}</button>;
}
