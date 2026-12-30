import { Eyedropper } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useId } from "react";
import { load } from "../../lib/api";
import { Data, hueOf } from "../spools/types";

export interface Swatch { value: string; label: string }

/** The colors in the printers now, by name. */
export function useLoaded(): Swatch[] {
  const { data: d } = useQuery({ ...load("/api/spools", Data), staleTime: 30_000 });
  const all = d?.printers.flatMap((p) => p.slots.flatMap((s) => {
    const mine = d.spools.find((x) => x.id === s.spool), value = (mine?.color ?? s.color)?.slice(0, 7).toLowerCase();
    return s.present && value && /^#[0-9a-f]{6}$/.test(value) ? [{ value, label: mine?.name ?? s.name ?? hueOf(value) }] : [];
  })) ?? [];
  return all.filter((x, i) => all.findIndex((y) => y.value === x.value) === i);
}

/** Pick a color: from what is offered, or any other. */
export function Swatches({ label, value, options, set }: { label: string; value: string; options: Swatch[]; set: (v: string) => void }) {
  const name = useId(), now = value.toLowerCase(), hit = options.find((o) => o.value.toLowerCase() === now);
  return (
    <fieldset className="swatches"><legend>{label}<small>{hit?.label ?? (/^#[0-9a-f]{6}$/.test(now) ? hueOf(now) : "")}</small></legend>
      <div>
        {options.map((o) => <label key={o.value} title={o.label}><input type="radio" name={name} aria-label={o.label} checked={o === hit} onChange={() => set(o.value)} /><i style={{ background: o.value }} /></label>)}
        <label title="Another color" className={!hit && value ? "on" : undefined}><input type="color" aria-label={`${label}, another color`} value={now || "#ff6b35"} onChange={(e) => set(e.target.value)} />
          <i style={!hit && value ? { background: value } : undefined}><Eyedropper size={18} aria-hidden /></i></label>
      </div>
    </fieldset>
  );
}
