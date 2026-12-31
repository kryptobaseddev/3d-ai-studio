import { ArrowSquareOut, Cube, Cursor, FileZip, Scales, UploadSimple } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link as To, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { call, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Uploaded } from "../../lib/schemas";
import { ago } from "../../lib/text";
import { Button, ErrorNote, Sheet, Skeleton } from "../../ui";
import { Download as Card, Fetched, Model, SITE, picture, type Download, type Licence, type Link, type Result, type Site } from "./types";

/** Bring a model in, then get it ready like any other file. */
function useBring() {
  const navigate = useNavigate();
  return useAction(async (path: string, body: Record<string, unknown>) => navigate({ to: "/print", search: { upload: (await call(Uploaded, path, body)).upload } }));
}
const size = (n: number | null | undefined) => (n ? n > 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1e3))} KB` : null);

/** Short on a card, spelled out on a model. `undefined` is still loading, `null` is not known. */
export function LicenceNote({ l, full }: { l: Licence | null | undefined; full?: boolean }) {
  if (l === undefined) return <span className="lic">Checking the license</span>;
  if (full) return <div className="lic-full"><Scales size={22} aria-hidden /><div><b>What you may do with it</b>
    <p>{l ? l.plain : "The license isn't known. Read it on the model's page before you sell or share anything."}</p>{l && <small>{l.name}</small>}</div></div>;
  return <span className="lic">{!l ? "License: see its page" : l.sell ? "Free to print and sell" : l.sell === false ? "For yourself, not for selling" : l.name}</span>;
}

export function ResultCard({ r, licence, open }: { r: Result; licence: Licence | null | undefined; open: () => void }) {
  return (
    <button type="button" className="tile find-tile" onClick={open}>
      {r.picture ? <img src={picture(r.picture)} alt="" loading="lazy" /> : <div className="blank"><Cube size={32} aria-hidden /></div>}
      <b>{r.title}</b>
      <span>by {r.creator ?? "unknown"}, {SITE[r.site]}</span>
      <LicenceNote l={licence} />
    </button>
  );
}

/** One model: its picture, who made it, what is allowed, and its files. */
export function ModelView({ m }: { m: Model }) {
  const get = useBring();
  const [which, setWhich] = useState<string | null>(null);
  return (
    <div className="stack find-model">
      {m.picture && <img className="find-hero" src={picture(m.picture)} alt={m.title} />}
      <p>Made by {m.creator_page ? <a href={m.creator_page} target="_blank" rel="noopener noreferrer">{m.creator}</a> : m.creator ?? "an unknown creator"} on {SITE[m.site]}{m.makes ? `. ${m.makes.toLocaleString()} people shared their print of it` : ""}.</p>
      <LicenceNote l={m.licence} full />
      <h3>{m.files.length === 1 ? "One file" : m.files.length ? `${m.files.length} files. Pick the part you want first.` : "No printable files"}</h3>
      {m.files.length === 0 && <p className="soft">This model has no STL, 3MF, OBJ, PLY or GLB file. Look on its page for other formats.</p>}
      <ErrorNote>{get.error}</ErrorNote>
      <ul className="find-files">{m.files.map((f) => (
        <li key={f.id}>
          {f.picture ? <img src={picture(f.picture)} alt="" loading="lazy" /> : <span className="blank"><Cube size={22} aria-hidden /></span>}
          <span><b>{f.name}</b><small>{size(f.size)}</small></span>
          <Button kind={m.files.length === 1 ? "main" : "plain"} busy={get.busy && which === f.id} disabled={get.busy} onClick={() => { setWhich(f.id); void get.run("/api/find/fetch", { model: m.id, file: f.id }); }}>Print this</Button>
        </li>))}
      </ul>
      <a className="btn" href={m.page} target="_blank" rel="noopener noreferrer"><ArrowSquareOut size={20} aria-hidden /><span>See it on {SITE[m.site]}</span></a>
    </div>
  );
}

export function ModelSheet({ id, title, onClose }: { id: string; title: string; onClose: () => void }) {
  const { data, error } = useQuery({ ...load(`/api/find/model?id=${id}`, Model), staleTime: 300_000 });
  return <Sheet title={title} onClose={onClose}>{data ? <ModelView m={data} /> : error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton rows={3} />}</Sheet>;
}

/** A pasted address. Either the model itself, or the two things to do to get it. */
export function LinkView({ l }: { l: Link }) {
  if (l.model) return <section className="card"><h2>{l.model.title}</h2><ModelView m={l.model} /></section>;
  return (
    <section className="card">
      <h2>{l.id ? `A model on ${l.name}` : `A page on ${l.name}`}</h2>
      <GetIt site={l.name} page={l.page} tip={l.tip} />
      {l.site === "thingiverse" && <div className="row"><To to="/settings/$section" params={{ section: "ai" }} hash="finding" className="btn">Connect Thingiverse to skip this</To></div>}
    </section>
  );
}

/** Two steps for a site that only lets people download: open it, then hand over the file. The page is kept as its credit. */
export function GetIt({ site, page, tip }: { site: string; page: string; tip: string }) {
  const bring = useBring();
  const [zip, setZip] = useState<Download | null>(null);
  const add = useAction(async (f?: File) => {
    if (!f) return;
    const d = await call(Card, "/api/find/add", f);
    if (d.inside.length > 1) setZip(d);
    else await bring.run("/api/find/use", { where: "added", file: d.file, page });
  });
  const busy = add.busy || bring.busy;
  return (
    <div className="stack">
      <ol className="steps">
        <li>{tip}<a className="btn main" href={page} target="_blank" rel="noopener noreferrer"><ArrowSquareOut size={20} aria-hidden /><span>Open {site}</span></a></li>
        <li>Come back and choose the file. On a phone it is in Downloads.<label className="btn"><UploadSimple size={20} aria-hidden />{busy ? "Adding" : "Choose the file"}
          <input type="file" disabled={busy} onChange={(e) => { void add.run(e.target.files?.[0]); e.target.value = ""; }} /></label></li>
      </ol>
      <ErrorNote>{add.error ?? bring.error}</ErrorNote>
      {zip && <Inside d={zip} busy={bring.busy} pick={(inside) => void bring.run("/api/find/use", { where: "added", file: zip.file, inside, page })} />}
    </div>
  );
}

function Inside({ d, busy, pick }: { d: Download; busy: boolean; pick: (name: string) => void }) {
  return <ul className="find-files">{d.inside.map((n) => <li key={n}><span className="blank"><Cube size={22} aria-hidden /></span><span><b>{n.split("/").pop()}</b></span><Button disabled={busy} onClick={() => pick(n)}>Print this</Button></li>)}</ul>;
}

/** The address of a file somewhere on the web. */
export function DirectLink({ url }: { url: string }) {
  const navigate = useNavigate();
  const bring = useBring();
  const [zip, setZip] = useState<Download | null>(null);
  const get = useAction(async () => {
    const r = await call(Fetched, "/api/find/link", { link: url });
    if ("choose" in r) setZip(r.choose);
    else await navigate({ to: "/print", search: { upload: r.upload } });
  });
  return (
    <section className="card">
      <h2>{zip ? "Which one?" : "Get the file at this address"}</h2>
      <p className="soft find-address">{url}</p>
      <ErrorNote>{get.error ?? bring.error}</ErrorNote>
      {zip ? <Inside d={zip} busy={bring.busy} pick={(inside) => void bring.run("/api/find/use", { where: "added", file: zip.file, inside })} />
        : <div className="row"><Button kind="main" busy={get.busy} onClick={() => void get.run()}>{get.busy ? "Getting it" : "Get this model"}</Button></div>}
    </section>
  );
}

/** The sites that must be opened. Pressing one says what to do there and that the app is waiting. */
export function SiteList({ sites, q }: { sites: Site[]; q: string }) {
  const [went, setWent] = useState<string | null>(null);
  return (
    <ul className="find-sites">{sites.map((s) => (
      <li key={s.site}>
        <a href={s.url} target="_blank" rel="noopener noreferrer" onClick={() => setWent(s.site)}>
          <span><b>{q && s.searches ? `Search ${s.name} for "${q}"` : `Open ${s.name}`}</b></span><ArrowSquareOut size={22} aria-hidden />
        </a>
        {went === s.site && <p className="find-tip" role="status"><Cursor size={20} aria-hidden /><span>{s.tip} Then come back here.</span></p>}
      </li>))}
    </ul>
  );
}

export function DownloadCard({ d, fresh }: { d: Download; fresh: boolean }) {
  const [choose, setChoose] = useState(false);
  const bring = useBring();
  const use = { ...bring, run: (inside?: string) => bring.run("/api/find/use", { where: d.where, file: d.file, inside }) };
  const many = d.inside.length > 1;
  return (
    <li className={fresh ? "fresh" : undefined}>
      {d.picture ? <img src={`/api/find/picture?where=${d.where}&file=${encodeURIComponent(d.file)}&t=${d.modified}`} alt="" loading="lazy" /> : <span className="blank">{d.inside.length ? <FileZip size={26} aria-hidden /> : <Cube size={26} aria-hidden />}</span>}
      <span>
        <b>{d.title}</b>
        <small>{[fresh ? "Just arrived" : ago(d.modified), d.creator && `by ${d.creator}`, d.site && SITE[d.site], many && `${d.inside.length} models in a zip`].filter(Boolean).join(", ")}</small>
        {d.licence ? <LicenceNote l={d.licence} /> : <small>{d.page ? <>License: <a href={d.page} target="_blank" rel="noopener noreferrer">see its page</a></> : "No creator or license in this file"}</small>}
        <ErrorNote>{!choose && use.error}</ErrorNote>
      </span>
      <Button kind={fresh ? "main" : "plain"} busy={use.busy} onClick={() => (many ? setChoose(true) : void use.run())}>{many ? "Choose" : "Print this"}</Button>
      {choose && <Sheet title="Which one?" onClose={() => setChoose(false)}>
        <ErrorNote>{use.error}</ErrorNote>
        <Inside d={d} busy={use.busy} pick={(n) => void use.run(n)} />
      </Sheet>}
    </li>
  );
}
