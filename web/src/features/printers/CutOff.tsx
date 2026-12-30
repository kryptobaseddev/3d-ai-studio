import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { z } from "zod";
import { api, brand, load } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { nice } from "../../lib/text";
import { Button, ErrorNote } from "../../ui";

const Cut = z.object({ printer: z.string(), job: z.string().nullable(), title: z.string().nullable(), started: z.enum(["no", "unclear"]) });
const cuts = load("/api/printer/cut-off", z.object({ prints: z.array(Cut) }));

/** Prints that were on their way to a printer when the app stopped. They are never sent again by themselves. */
export function CutOff() {
  const may = useMay();
  const { data } = useQuery({ ...cuts, enabled: may("prints"), refetchInterval: (q) => (q.state.data?.prints.length ? 10_000 : false) });
  return <>{data?.prints.map((x) => <One key={x.printer} x={x} />)}</>;
}

function One({ x }: { x: z.infer<typeof Cut> }) {
  const { refetch } = useQuery({ ...cuts, enabled: false });
  const seen = useAction(async () => { await api("/api/printer/cut-off", { printer: x.printer }); await refetch(); });
  return (
    <section className="card">
      <h2>{x.title ? nice(x.title) : "A print"} was cut off</h2>
      <p>{brand.name} restarted while sending it to {x.printer}. {x.started === "no" ? "It did not start." : "It may have started, so look at the printer first."}</p>
      <ErrorNote>{seen.error}</ErrorNote>
      <div className="row">{x.job && <Link className="btn" to="/prints/$job" params={{ job: x.job }}>Open the print</Link>}<Button busy={seen.busy} onClick={() => void seen.run()}>Got it</Button></div>
    </section>
  );
}
