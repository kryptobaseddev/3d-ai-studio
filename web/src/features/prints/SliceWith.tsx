import type { Slicer } from "../../lib/schemas";
import { Field } from "../../ui";

/** Who slices it. Only asked where there is a choice. */
export function SliceWith({ has, printer, value, onChange }: { has?: Slicer; printer: string; value: string; onChange: (v: string) => void }) {
  if (!canOrca(has, printer)) return null;
  return <Field label="Sliced with" help="Both use the same print settings. Their times and surfaces can differ a little. OrcaSlicer leaves out a few settings it doesn't have, and says which.">
    {(id, d) => <select id={id} aria-describedby={d} value={value} onChange={(e) => onChange(e.target.value)}><option value="bambustudio">Bambu Studio</option><option value="orcaslicer">OrcaSlicer</option></select>}</Field>;
}

export const canOrca = (has: Slicer | undefined, printer: string) => !!has?.orcaslicer.ready && has.orcaslicer.printers.includes(printer.toUpperCase());
