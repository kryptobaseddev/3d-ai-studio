import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote } from "../../ui";
import type { Ask, Job } from "../../lib/schemas";
import { nice } from "../../lib/text";
import { useLive } from "../printers/live";
import { CameraView } from "../printers/CameraView";

/** The one place a print is started. Only a person's click gets here. */
export function ApprovePrint({ job, ask, done }: { job: Job; ask: Ask; done: () => void }) {
  const [sent, setSent] = useState<string | null>(null);
  const yes = useAction(async () => setSent((await api<{ text: string }>("/api/print/approve", { job: job.job, ticket: ask.ticket })).text));
  const no = useAction(async () => { await api("/api/print/refuse", { job: job.job }); done(); });
  const [look, setLook] = useState<{ stop: boolean; text: string }>();
  const check = useAction(async () => { setLook(undefined); setLook(await api("/api/printer/plate", { name: ask.printer })); });
  const light = useAction(() => api("/api/printer/control", { name: ask.printer, action: "light", value: "on" }));
  const { live } = useLive(ask.printer);
  const f = ask.filament;
  if (sent) return <section className="card ask" role="status"><h2>Sent to {ask.printer}</h2><p>{sent}</p></section>;
  return (
    <section className="card ask">
      <h2>Print {nice(job.source)} on {ask.printer}?</h2>
      <CameraView name={ask.printer} />
      <p>Is the textured PEI plate on, empty and clean? A bare black bed with markings means it is missing. Check too{f?.label ? <> that {f.label} holds <span className="with-swatch"><i className="swatch" style={{ background: f.color ?? undefined }} />{f.material}</span></> : ` that ${job.material} is loaded`}.</p>
      <div><Button busy={check.busy} onClick={() => void check.run()}>Ask Claude to check the plate</Button></div>
      {look && (look.stop ? <ErrorNote>{look.text}</ErrorNote> : <p role="status">{look.text}</p>)}
      <ErrorNote>{check.error}</ErrorNote>
      {live?.plate_check === false && <p>{ask.printer}'s own plate check is off. Turn it on in the print options on its screen.</p>}
      {live?.light === "off" && <p>The light in {ask.printer} is off. <Button kind="quiet" busy={light.busy} onClick={() => void light.run()}>Turn it on</Button></p>}
      {live?.storage_help && <ErrorNote>{live.storage_help}</ErrorNote>}
      {ask.warning && <ErrorNote>{ask.warning}</ErrorNote>}
      <ErrorNote>{yes.error ?? no.error}</ErrorNote>
      <div className="row"><Button kind="main" busy={yes.busy} onClick={() => void yes.run()}>The plate is on and empty, print it</Button><Button busy={no.busy} onClick={() => void no.run()}>Don't print</Button></div>
    </section>
  );
}
