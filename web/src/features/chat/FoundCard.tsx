import { ArrowSquareOut, Cube } from "@phosphor-icons/react";
import { useState } from "react";
import { Button } from "../../ui";
import { LicenceNote } from "../find/parts";
import { picture, SITE } from "../find/types";
import type { Chat, Found } from "./chat";

/** Models the agent found on other sites. Pressing one asks for it; a site that only lets people download opens beside the app. */
export function FoundCard({ found, over, chat }: { found: Found; over: boolean; chat: Chat }) {
  const [all, setAll] = useState(false), [went, setWent] = useState<string>();
  const rows = all ? found.results : found.results.slice(0, 4);
  const tip = found.sites.find((s) => s.name === went)?.tip;
  if (!rows.length && (over || !found.sites.length)) return null;
  return (
    <section className="card show finds" aria-label={`Models for ${found.words}`}>
      {rows.length > 0 && <ul>{rows.map((r) => (
        <li key={r.site + r.id}>
          <a href={r.page} target="_blank" rel="noopener noreferrer" aria-label={`${r.title} on ${SITE[r.site] ?? r.site}`}>
            {r.picture ? <img src={picture(r.picture)} alt="" loading="lazy" /> : <span className="blank"><Cube size={26} aria-hidden /></span>}</a>
          <span><b>{r.title}</b><small>by {r.creator ?? "unknown"}, {SITE[r.site] ?? r.site}</small><LicenceNote l={r.licence ?? null} /></span>
          {!over && (r.can_import ? <Button disabled={chat.busy} aria-label={`Use ${r.title}`} onClick={() => void chat.send(`Use this one: ${r.title}\n${r.page}`, [])}>Use</Button>
            : <a className="btn" href={r.page} target="_blank" rel="noopener noreferrer" onClick={() => setWent(found.sites.find((s) => s.name === SITE[r.site])?.name)}>Open</a>)}
        </li>))}</ul>}
      {found.results.length > rows.length && <Button kind="quiet" onClick={() => setAll(true)}>Show {found.results.length - rows.length} more</Button>}
      {!over && found.sites.length > 0 && <div className="row">{found.sites.map((s) => (
        <a key={s.name} className="btn" href={s.url} target="_blank" rel="noopener noreferrer" onClick={() => setWent(s.name)}><ArrowSquareOut size={18} aria-hidden /><span>{s.name}</span></a>))}</div>}
      {tip && !over && <p className="soft" role="status">{tip} Then add the file here.</p>}
    </section>
  );
}
