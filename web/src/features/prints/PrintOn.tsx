import { Printer } from "@phosphor-icons/react";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import type { Job, Saved, Slot } from "../../lib/schemas";
import { Button, ErrorNote, Sheet } from "../../ui";
import { useLive } from "../printers/live";

/** Only for printers that accept prints from here. This asks; the next card is where a person says yes. When it can't ask, it says why. */
export function PrintOn({ job: j, p, want, done }: { job: Job; p: Saved; want?: string; done: () => void }) {
  const { live, error } = useLive(p.name);
  const [choosing, setChoosing] = useState(false);
  const ask = useAction(async (s?: Slot) => {
    await api("/api/print/request", { name: p.name, job: j.job, slot: s && [s.unit, s.slot] });
    setChoosing(false); done();
  });
  if (!live) return error ? <div className="cant" role="status"><b>{p.name} can't be reached right now</b><p>{error}</p></div>
    : <Button kind="main" className="wide" busy>Connecting to {p.name}</Button>;
  if (live.developer_mode === false) return <div className="cant" role="status"><b>{p.name} doesn't take prints from here yet</b><p>On the printer's own screen, turn on LAN Only, then Developer Mode. The print button then appears here.</p></div>;
  if (live.busy) return <div className="cant" role="status"><b>{p.name} is busy: {live.state_text.toLowerCase()}</b><p>You can start this when it is done.</p></div>;
  if (live.problems.length) return <div className="cant" role="status"><b>{p.name} reports a problem</b><p>{/^https:/.test(live.problems[0]!.help) ? <a href={live.problems[0]!.help} target="_blank" rel="noreferrer">What it means</a> : live.problems[0]!.help}</p><p>Clear it on the printer's screen, then print from here.</p></div>;
  if (live.storage_help) return <ErrorNote>{live.storage_help}</ErrorNote>;
  const fits = live.filaments.filter((s) => s.loaded && s.material?.toUpperCase() === j.material);
  const one = fits.find((s) => `${s.unit}-${s.slot}` === want) ?? (fits.length === 1 ? fits[0] : undefined);
  return <>
    {!choosing && <ErrorNote>{ask.error}</ErrorNote>}
    <Button kind="main" className="wide" icon={<Printer size={20} />} busy={ask.busy} onClick={() => (one || j.colors ? void ask.run(j.colors ? undefined : one) : setChoosing(true))}>Print on {p.name}</Button>
    {choosing && <Sheet title={`Which ${j.material}?`} onClose={() => setChoosing(false)}>
      {fits.length === 0 && <p>No {j.material} is loaded in {p.name}. Load some, then try again.</p>}
      <div className="stack">{fits.map((s) => <Button key={`${s.unit}-${s.slot}`} className="wide" busy={ask.busy} icon={<i className="swatch" style={{ background: s.color ?? undefined }} />} onClick={() => void ask.run(s)}>{s.label}</Button>)}</div>
      <ErrorNote>{ask.error}</ErrorNote>
    </Sheet>}
  </>;
}
