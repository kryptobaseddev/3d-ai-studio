import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { useSeen } from "../../lib/notify";
import { Button, ErrorNote, Field } from "../../ui";
import type { Ask, Job, Slot } from "../../lib/schemas";
import { useLive } from "../printers/live";
import { CameraView } from "../printers/CameraView";

/** The one place a print is started. Only a person's click gets here. */
export function ApprovePrint({ job, ask, done }: { job: Job; ask: Ask; done: () => void }) {
  const [sent, setSent] = useState<string | null>(null);
  useSeen(`job:${job.job}`, ask.ticket);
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
      <h2>Print {job.name} on {ask.printer}?</h2>
      <CameraView name={ask.printer} />
      <p>Is the textured PEI plate on, empty and clean? A bare black bed with markings means it is missing. Check too{ask.filaments ? " that the slots below hold these colors" : f?.label ? <> that {f.label} holds <span className="with-swatch"><i className="swatch" style={{ background: f.color ?? undefined }} />{f.material}</span></> : ` that ${job.material} is loaded`}.</p>
      {ask.filaments && <SlotForEach job={job} ask={ask} loaded={live?.filaments ?? []} done={done} />}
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

/** Which slot each color comes from. Another choice asks again, so what a person says yes to is always what they see. */
function SlotForEach({ job, ask, loaded, done }: { job: Job; ask: Ask; loaded: Slot[]; done: () => void }) {
  const all = ask.filaments ?? [];
  const made = (n: number) => job.colors?.find((c) => c.filament === n)?.material;
  const mixed = new Set(all.map((m) => made(m.filament))).size > 1;
  const key = (s: number[]) => s.join("-");
  const pick = useAction(async (filament: number, to: string) => {
    const old = all.find((m) => m.filament === filament)!;
    const slots = Object.fromEntries(all.map((m) => [m.filament, m.filament === filament ? to.split("-").map(Number) : key(m.slot) === to ? old.slot : m.slot]));     // taken already: the two swap
    await api("/api/print/request", { name: ask.printer, job: job.job, slots });
    done();
  });
  return (
    <div className="stack slot-each">
      {all.map((m, i) => {
        const fits = loaded.filter((s) => s.loaded && s.material?.toUpperCase() === made(m.filament));
        return <div key={m.filament}><i className="swatch" style={{ background: m.wants }} />
          <Field label={`Color ${i + 1}${mixed ? `, ${made(m.filament)},` : ""} from`}>{(id) => <select id={id} disabled={pick.busy} value={key(m.slot)} onChange={(e) => void pick.run(m.filament, e.target.value)}>
            {(fits.length ? fits : [{ unit: m.slot[0], slot: m.slot[1], label: m.label, filament: null, name: null }]).map((s) => <option key={`${s.unit}-${s.slot}`} value={`${s.unit}-${s.slot}`}>{[s.label, s.filament || s.name].filter(Boolean).join(", ")}</option>)}</select>}</Field>
          <i className="swatch" title="What is loaded" style={{ background: m.color ?? undefined }} /></div>; })}
      <ErrorNote>{pick.error}</ErrorNote>
    </div>
  );
}
