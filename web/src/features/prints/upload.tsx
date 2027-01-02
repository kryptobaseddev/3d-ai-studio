import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { jobs } from "../../lib/schemas";
import { sendPrint } from "../../lib/upload";
import { Button, ErrorNote, Sheet } from "../../ui";

const Kept = z.object({ job: z.string().nullish(), plates: z.array(z.number()).nullish() });

/** Add a file from this device, then go and get it ready. One that is sliced already goes straight to its own page; `sheet` asks which plate when it has several. */
export function useUpload() {
  const navigate = useNavigate();
  const qc = useQueryClient();
  const [several, setSeveral] = useState<{ upload: string; plates: number[] }>();
  const keep = async (upload: string, plate?: number) => {
    const d = await call(Kept, "/api/prints/sliced", { upload, plate });
    if (!d.job) return setSeveral({ upload, plates: d.plates ?? [] });
    setSeveral(undefined);
    await qc.invalidateQueries({ queryKey: jobs.queryKey });
    await navigate({ to: "/prints/$job", params: { job: d.job } });
  };
  const up = useAction(async (f: File | undefined) => {
    if (!f) return;
    const { upload, sliced } = await sendPrint(f);
    await (sliced ? keep(upload) : navigate({ to: "/print", search: { upload } }));
  });
  const pick = useAction(async (plate: number) => keep(several!.upload, plate));
  const sheet = several && <Sheet title="Which plate?" onClose={() => setSeveral(undefined)}>
    <div className="stack">{several.plates.map((n) => <Button key={n} className="wide" busy={pick.busy} onClick={() => void pick.run(n)}>Plate {n}</Button>)}</div>
    <ErrorNote>{pick.error}</ErrorNote>
  </Sheet>;
  return { ...up, sheet };
}
