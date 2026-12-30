import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote } from "../../ui";
import type { Ask, Job } from "../../lib/schemas";
import { nice } from "../../lib/text";
import { CameraView } from "../printers/CameraView";

/** The one place a print is started. Only a person's click gets here. */
export function ApprovePrint({ job, ask, done }: { job: Job; ask: Ask; done: () => void }) {
  const [sent, setSent] = useState<string | null>(null);
  const yes = useAction(async () => setSent((await api<{ text: string }>("/api/print/approve", { job: job.job, ticket: ask.ticket })).text));
  const no = useAction(async () => { await api("/api/print/refuse", { job: job.job }); done(); });
  const f = ask.filament;
  if (sent) return <section className="card ask" role="status"><h2>Sent to {ask.printer}</h2><p>{sent}</p></section>;
  return (
    <section className="card ask">
      <h2>Print {nice(job.source)} on {ask.printer}?</h2>
      <CameraView name={ask.printer} />
      <p>Look at the printer: is the textured PEI plate on it, empty and clean? A bare black bed with markings means the plate is missing, and printing on it can damage it. Check too{f?.label ? <> that {f.label} holds <span className="with-swatch"><i className="swatch" style={{ background: f.color ?? undefined }} />{f.material}</span></> : ` that ${job.material} is loaded`}.</p>
      <ErrorNote>{yes.error ?? no.error}</ErrorNote>
      <div className="row"><Button kind="main" busy={yes.busy} onClick={() => void yes.run()}>The plate is on and empty, print it</Button><Button busy={no.busy} onClick={() => void no.run()}>Don't print</Button></div>
    </section>
  );
}
