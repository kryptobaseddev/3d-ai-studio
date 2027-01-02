import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import type { Live, Saved } from "../../lib/schemas";
import { optimize } from "../optimize/data";
import { Button, Choices, ErrorNote, Field, Sheet } from "../../ui";

/** What you would do on the printer's own screen: heat, fans, move, load. Only while nothing prints. */
export function Hands({ p, s }: { p: Saved; s: Live }) {
  const [nozzle, setNozzle] = useState("220");
  const [bed, setBed] = useState("55");
  const [step, setStep] = useState("10");
  const [fan, setFan] = useState("part");
  const [ask, setAsk] = useState<"home" | "calibrate">();
  const [said, setSaid] = useState("");
  const act = useAction(async (action: string, value?: unknown) => {
    setSaid("");
    setSaid((await api<{ text: string }>("/api/printer/hands-on", { name: p.name, action, value })).text);
  });
  const move = (axis: string, way: number) => void act.run("move", { axis, mm: way * Number(step) });
  const { data } = useQuery(optimize), m = data?.machines.find((x) => x.key === p.model);
  const heat = (part: "nozzle" | "bed", value: string, set: (v: string) => void, max: number) => (
    <div className="row heat">
      <Field label={part === "nozzle" ? "Nozzle °C" : "Bed °C"}>{(id) => <input id={id} type="number" inputMode="numeric" min={0} max={max} value={value} onChange={(e) => set(e.target.value)} />}</Field>
      <Button busy={act.busy} disabled={!value} onClick={() => void act.run(part, Number(value))}>Heat</Button>
      <Button busy={act.busy} onClick={() => void act.run(part, 0)}>Off</Button>
    </div>
  );
  const fits = s.filaments.filter((f) => f.loaded && f.unit !== 254);
  return (
    <details><summary>More controls</summary>
      <div className="stack">
        {heat("nozzle", nozzle, setNozzle, m?.nozzle_max ?? 300)}
        {heat("bed", bed, setBed, m?.bed_max ?? 80)}
        {m && !m.open && <Choices label="Fan" value={fan} onChange={setFan} options={[["part", "Part"], ["side", "Side"], ["chamber", "Chamber"]].map(([value, label]) => ({ value, label }))} />}
        <div className="row">{[["Fan off", 0], ["Half", 50], ["Full", 100]].map(([label, percent]) => <Button key={label} busy={act.busy} onClick={() => void act.run("fan", { fan, percent })}>{label}</Button>)}</div>
        <Choices label="Move by" value={step} onChange={setStep} options={[{ value: "1", label: "1 mm" }, { value: "10", label: "10 mm" }]} />
        <div className="moves">{(["X", "Y", "Z"] as const).flatMap((a) => [-1, 1].map((w) => <Button key={a + w} busy={act.busy} onClick={() => move(a, w)}>{a} {w < 0 ? "\u2212" : "+"}</Button>))}</div>
        <div className="row"><Button onClick={() => setAsk("home")}>Home</Button><Button onClick={() => setAsk("calibrate")}>Calibrate</Button></div>
        {fits.length > 0 && <><h3>Load into the nozzle</h3><div className="row">{fits.map((f) => <Button key={`${f.unit}-${f.slot}`} busy={act.busy} icon={<i className="swatch" style={{ background: f.color ?? undefined }} />} onClick={() => void act.run("load", [f.unit, f.slot])}>{f.label}</Button>)}
          <Button busy={act.busy} onClick={() => void act.run("unload")}>Unload</Button></div></>}
        {said && <p role="status">{said}</p>}
        <ErrorNote>{act.error}</ErrorNote>
      </div>
      {ask && <Sheet title={ask === "home" ? "Send it home?" : "Calibrate now?"} onClose={() => setAsk(undefined)}>
        <p>The bed and the print head will move. Take any print off the plate first, leave the plate on, and keep hands out.</p>
        <Button kind="main" busy={act.busy} onClick={async () => { await act.run(ask); setAsk(undefined); }}>The plate is empty, go</Button></Sheet>}
    </details>
  );
}
