import { ArrowClockwise, ArrowSquareOut, CheckCircle, CircleNotch, Copy, DownloadSimple } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { z } from "zod";
import { brand, call, load } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, ErrorNote, Sheet } from "../../ui";
import "./updates.css";

const Version = z.object({ revision: z.string(), at: z.string().nullish() });
const State = z.object({
  here: Version.nullable(), new: Version.nullable(), changes: z.string().nullable(), checked: z.number().nullable(), problem: z.string().nullable(),
  button: z.boolean(), state: z.enum(["idle", "downloading", "waiting", "installing"]), percent: z.number(), why: z.string().nullable(), failed: z.string().nullable(),
});
type State = z.infer<typeof State>;
const updates = { ...load("/api/updates", State), staleTime: 60_000, retry: false,
  refetchInterval: (q: { state: { data?: State } }) => (q.state.data && q.state.data.state !== "idle" ? 1500 : 30 * 60_000) };

const when = (v: z.infer<typeof Version>) => (v.at ? new Date(v.at).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }) : v.revision.slice(0, 7));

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
        <p role="status">{!loading && <CircleNotch className="spin" size={20} aria-hidden />}<span>{moved || error || state === "installing" ? `Updating. ${brand.name} is back in a minute or two.` : state === "waiting" ? data.why ? `Waiting for ${data.why}` : "Almost ready" : `Downloading, ${data.percent}%`}</span></p>
        {loading && <progress max={100} value={data.percent} aria-label="Update" />}
        {state !== "installing" && !error && <div><Button kind="quiet" busy={cancel.busy} onClick={() => void cancel.run()}>Cancel</Button></div>}
      </> : <>
        {fresh ? <p><b>Update available</b><br /><span className="soft">{when(fresh)}</span></p>
          : <p><span className="health good"><CheckCircle size={18} weight="fill" aria-hidden />{data.checked && !data.problem ? "Up to date" : "Running"}</span><span className="soft">{when(data.here)}</span></p>}
        <ErrorNote>{failed ? "The new version didn't start, so the one before is back with your data as it was." : data.why ?? install.error ?? check.error ?? data.problem}</ErrorNote>
        <div className="row">
          {fresh && (data.button || !data.changes ? <Button kind="main" icon={<DownloadSimple size={20} />} busy={install.busy} onClick={() => void install.run()}>{failed ? "Try again" : "Update"}</Button>
            : <Button kind="main" onClick={() => setHow(true)}>How to update</Button>)}
          {fresh && data.changes && <a className="btn plain" href={data.changes} target="_blank" rel="noreferrer"><ArrowSquareOut size={20} aria-hidden /><span>What changed</span></a>}
          {!fresh && <Button icon={<ArrowClockwise size={20} />} busy={check.busy} onClick={() => void check.run()}>Check now</Button>}
        </div>
      </>}
      {how && data.changes && <How repo={data.changes.split("/compare/")[0]!} onClose={() => setHow(false)} />}
    </section>
  );
}

const LINES = "docker compose -f compose.nas.yaml pull\ndocker compose -f compose.nas.yaml up -d";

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
