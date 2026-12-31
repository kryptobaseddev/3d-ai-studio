import { ArrowClockwise, CheckCircle, CircleNotch, Copy, DownloadSimple } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { z } from "zod";
import { brand, call, load } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, ErrorNote, Sheet } from "../../ui";
import { called, changes, Version, when } from "./changes";
import "./updates.css";

const State = z.object({
  here: Version.nullable(), new: Version.nullable(), changes: z.string().nullable(), checked: z.number().nullable(), problem: z.string().nullable(),
  button: z.boolean(), state: z.enum(["idle", "downloading", "waiting", "installing"]), percent: z.number(), why: z.string().nullable(), failed: z.string().nullable(),
});
type State = z.infer<typeof State>;
const updates = { ...load("/api/updates", State), staleTime: 60_000, retry: false,
  refetchInterval: (q: { state: { data?: State } }) => (q.state.data && q.state.data.state !== "idle" ? 1500 : 30 * 60_000) };

/** A dot on the settings button, for admins, when there is something to update to. */
export function UpdateDot() {
  const { data } = useQuery({ ...updates, enabled: useMay()("admin") });
  return data?.new ? <><i className="update-dot" aria-hidden /><span className="sr">, update available</span></> : null;
}

export function Updates() {
  const qc = useQueryClient();
  const { data, error } = useQuery(updates);
  const [how, setHow] = useState(false);
  const say = (path: string) => async () => { qc.setQueryData(updates.queryKey, await call(State, `/api/updates/${path}`, {})); };
  const check = useAction(say("check")), install = useAction(say("install")), cancel = useAction(say("cancel"));

  // while it is replaced the app doesn't answer. Back with another version, this page is an old one
  const from = useRef<string>(null);
  if (data && data.state !== "idle" && data.here) from.current ??= data.here.revision;
  const moved = !!from.current && !!data?.here && data.here.revision !== from.current;
  useEffect(() => { if (moved) location.reload(); }, [moved]);

  if (!data?.here) return null;
  const { new: fresh, state } = data;
  const loading = state === "downloading" && !error && !moved;
  const failed = !!data.failed && data.failed !== data.here.revision && (fresh ? data.failed === fresh.revision : !data.checked);
  return (
    <section className="card updates">
      <h2>Updates</h2>
      {state !== "idle" ? <>
        <p role="status">{!loading && <CircleNotch className="spin" size={20} aria-hidden />}<span>{moved || error || state === "installing" ? `Updating. ${brand.name} is back in a minute or two, and prints carry on.` : state === "waiting" ? data.why ? `Waiting for ${data.why}` : "Almost ready" : `Downloading, ${data.percent}%`}</span></p>
        {loading && <progress max={100} value={data.percent} aria-label="Update" />}
        {state !== "installing" && !error && <div><Button kind="quiet" busy={cancel.busy} onClick={() => void cancel.run()}>Cancel</Button></div>}
      </> : <>
        <dl className="versions">
          <One label="You have" v={data.here}>{!fresh && data.checked && !data.problem && <span className="health good"><CheckCircle size={18} weight="fill" aria-hidden />Up to date</span>}</One>
          {fresh && <One label="Ready to install" v={fresh}><Brings /></One>}
        </dl>
        <ErrorNote>{failed ? "The new version didn't start, so the one before is back with your data as it was." : data.why ?? install.error ?? check.error ?? data.problem}</ErrorNote>
        <div className="row">
          {fresh && (data.button || !data.changes ? <Button kind="main" icon={<DownloadSimple size={20} />} busy={install.busy} onClick={() => void install.run()}>{failed ? "Try again" : "Update"}</Button>
            : <Button kind="main" onClick={() => setHow(true)}>How to update</Button>)}
          {!fresh && <Button icon={<ArrowClockwise size={20} />} busy={check.busy} onClick={() => void check.run()}>Check now</Button>}
          <Link to="/settings/whats-new" className="btn plain"><span>What's new</span></Link>
        </div>
      </>}
      {how && data.changes && <How repo={data.changes.split("/compare/")[0]!} onClose={() => setHow(false)} />}
    </section>
  );
}

function One({ label, v, children }: { label: string; v: z.infer<typeof Version>; children?: ReactNode }) {
  return <div><dt>{label}</dt><dd><b>{called(v)}</b>{v.at && <span className="soft">{when(v.at)}</span>}{children}</dd></div>;
}

/** The names of the versions between this one and the one on offer. */
function Brings() {
  const { data } = useQuery(changes);
  const list = data?.coming ?? [];
  return list.length ? <ul>{list.slice(0, 3).map((r) => <li key={r.at}>{r.title}</li>)}{list.length > 3 && <li>{list.length - 3} more</li>}</ul> : null;
}

const LINES = "docker compose pull\ndocker compose up -d";

function How({ repo, onClose }: { repo: string; onClose: () => void }) {
  const [copied, setCopied] = useState(false);
  return (
    <Sheet title="How to update" onClose={onClose}>
      <p>Run this on the machine {brand.name} runs on, in the folder with its compose file. Your prints, people and settings stay.</p>
      <pre>{LINES}</pre>
      <Button kind="main" icon={<Copy size={20} />} onClick={() => void navigator.clipboard?.writeText(LINES).then(() => setCopied(true))}>{copied ? "Copied" : "Copy"}</Button>
      <p><a href={`${repo}/blob/main/docs/UPDATES.md`} target="_blank" rel="noreferrer">Get a button for this</a></p>
    </Sheet>
  );
}
