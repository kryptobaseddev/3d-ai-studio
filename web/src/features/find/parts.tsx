import { ArrowSquareOut, Cube, Cursor, FileZip, Scales } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link as To, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { call, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Uploaded } from "../../lib/schemas";
import { ago } from "../../lib/text";
import { Button, ErrorNote, Sheet, Skeleton } from "../../ui";
import { Model, SITE, picture, type Download, type Licence, type Link, type Result, type Site } from "./types";

/** Bring a model in, then get it ready like any other file. */
function useBring() {
  const navigate = useNavigate();
  return useAction(async (path: string, body: Record<string, unknown>) => navigate({ to: "/print", search: { upload: (await call(Uploaded, path, body)).upload } }));
}
const size = (n: number | null | undefined) => (n ? n > 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1e3))} KB` : null);

/** Short on a card, spelled out on a model. `undefined` is still loading, `null` is not known. */
export function LicenceNote({ l, full }: { l: Licence | null | undefined; full?: boolean }) {
  if (l === undefined) return <span className="lic">Checking the licence</span>;
  if (full) return <div className="lic-full"><Scales size={22} aria-hidden /><div><b>What you may do with it</b>
    <p>{l ? l.plain : "The licence isn't known. Read it on the model's page before you sell or share anything."}</p>{l && <small>{l.name}</small>}</div></div>;
  return <span className="lic">{!l ? "Licence: see its page" : l.sell ? "Free to print and sell" : l.sell === false ? "For yourself, not for selling" : l.name}</span>;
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
      <p>{l.site === "thingiverse" ? "Connect Thingiverse in Settings and the app can fetch this for you. Until then, download it there." : `${l.name} only lets people download, not apps. It takes two steps:`}</p>
      <ol className="steps"><li>Open the page. {l.tip}</li><li>Come back here. It shows up under Your downloads.</li></ol>
      <div className="row"><a className="btn main" href={l.page} target="_blank" rel="noopener noreferrer"><ArrowSquareOut size={20} aria-hidden /><span>Open {l.name}</span></a>
        {l.site === "thingiverse" && <To to="/settings" className="btn">Go to Settings</To>}</div>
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
          <span><b>{q && s.searches ? `Search ${s.name} for "${q}"` : `Open ${s.name}`}</b><small>{s.about}</small></span><ArrowSquareOut size={22} aria-hidden />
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
        {d.licence ? <LicenceNote l={d.licence} /> : <small>{d.page ? <>Licence: <a href={d.page} target="_blank" rel="noopener noreferrer">see its page</a></> : "No creator or licence in this file"}</small>}
        <ErrorNote>{!choose && use.error}</ErrorNote>
      </span>
      <Button kind={fresh ? "main" : "plain"} busy={use.busy} onClick={() => (many ? setChoose(true) : void use.run())}>{many ? "Choose" : "Print this"}</Button>
      {choose && <Sheet title="Which one?" onClose={() => setChoose(false)}>
        <ErrorNote>{use.error}</ErrorNote>
        <ul className="find-files">{d.inside.map((n) => <li key={n}><span className="blank"><Cube size={22} aria-hidden /></span><span><b>{n.split("/").pop()}</b></span><Button disabled={use.busy} onClick={() => void use.run(n)}>Print this</Button></li>)}</ul>
      </Sheet>}
    </li>
  );
}
