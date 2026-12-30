import { Cube, MagnifyingGlass, Plus } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { z } from "zod";
import { call, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { jobs, Uploaded } from "../../lib/schemas";
import { ago, nice } from "../../lib/text";
import { Empty, ErrorNote, Page, Skeleton } from "../../ui";
import { ApprovePrint } from "./Approve";
import { FILES, useUpload } from "./upload";

export function Prints() {
  const { data, error, isPending, refetch } = useQuery({ ...jobs, refetchInterval: 15_000 });
  const up = useUpload();
  const add = <label className="btn main"><Plus size={20} aria-hidden />{up.busy ? "Opening it" : "Open a file"}<input type="file" accept={FILES} disabled={up.busy} onChange={(e) => void up.run(e.target.files?.[0])} /></label>;
  return (
    <Page title="My prints" intro="Models you have made ready. Open one to print it, or print it again." action={
      <div className="row"><Link to="/find" className="btn"><MagnifyingGlass size={20} />Find a model</Link>{add}</div>}>
      <ErrorNote>{up.error ?? error?.message}</ErrorNote>
      {data?.jobs.filter((j) => j.waiting).map((j) => <ApprovePrint key={j.waiting!.ticket} job={j} ask={j.waiting!} done={() => void refetch()} />)}
      {isPending ? <Skeleton rows={2} height={180} /> : data?.jobs.length === 0 ? (
        <Empty icon={<Cube />} title="Nothing here yet">Pick a model and choose what you want it for. It lands here, ready to print.</Empty>
      ) : (
        <div className="grid">{data?.jobs.map((j) => (
          <Link key={j.job} to="/prints/$job" params={{ job: j.job }} className="tile">
            {j.files.preview ? <img src={`/files/${j.job}/preview.png?t=${j.made}`} alt="" loading="lazy" /> : <div className="blank"><Cube size={32} /></div>}
            <b>{nice(j.source)}</b>
            <span>{j.material} on the {j.printer}</span>
            <span>{j.slice.sliced ? j.slice.print_time ? `Takes ${j.slice.print_time}` : "Ready to print" : "Finish it in Bambu Studio"}</span>
          </Link>))}
        </div>
      )}
      <Designs />
    </Page>
  );
}

const designs = load("/api/designs", z.object({ designs: z.array(z.object({ id: z.string(), ready: z.boolean(), issues: z.array(z.string()), made: z.number(), picture: z.boolean() })) }));
/** Models an agent made outside the app's own chat. */
function Designs() {
  const navigate = useNavigate();
  const { data } = useQuery({ ...designs, refetchInterval: 10_000 });
  const use = useAction(async (id: string) => navigate({ to: "/print", search: { upload: (await call(Uploaded, "/api/designs/use", { id })).upload } }));
  if (!data?.designs.length) return null;
  return (
    <section className="stack">
      <h2>Made by your agents</h2><p className="soft">Claude or another agent you connected made these. Pick one to get it ready.</p><ErrorNote>{use.error}</ErrorNote>
      <div className="grid">{data.designs.map((d) => (
        <button key={d.id} type="button" className="tile" disabled={use.busy} onClick={() => void use.run(d.id)}>
          {d.picture ? <img src={`/api/designs/picture?id=${d.id}&t=${d.made}`} alt="" loading="lazy" /> : <div className="blank"><Cube size={32} /></div>}
          <b>{d.id.replace(/[-_]/g, " ")}</b><span>{d.ready ? "Passed the print check" : d.issues[0] ?? "Needs a look before printing"}</span><span>{ago(d.made)}</span>
        </button>))}
      </div>
    </section>
  );
}
