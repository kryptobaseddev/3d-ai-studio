import { api, call } from "./api";
import { modelFile } from "./files";
import { Uploaded } from "./schemas";

/** Send a model from this device and get the name the engine keeps it under. A zip is fine when it holds one model. */
export async function sendModel(given: File): Promise<string> {
  const f = await modelFile(given, true);
  if (!f.name.toLowerCase().endsWith(".zip")) return (await call(Uploaded, "/api/upload", f)).upload;
  const d = await api<{ file: string; where: string; inside: string[] }>("/api/find/add", f);
  if (d.inside.length > 1) throw new Error(`That zip holds ${d.inside.length} models. Add it to your Library to get them all, or on the Find screen to choose one.`);
  return (await call(Uploaded, "/api/find/use", { where: d.where, file: d.file })).upload;
}

/** The input inside a file button for models. No `accept`, on purpose: see files.ts. */
export const ModelInput = ({ run, disabled }: { run: (f: File) => unknown; disabled?: boolean }) =>
  <input type="file" disabled={disabled} onChange={(e) => { const f = e.target.files?.[0]; if (f) void run(f); e.target.value = ""; }} />;
