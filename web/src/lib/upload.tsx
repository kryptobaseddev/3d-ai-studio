import { api, call } from "./api";
import { modelFile } from "./files";
import { Uploaded } from "./schemas";

/** Send a model from this device and get the name the engine keeps it under. A zip is fine when it holds one model. */
export const sendModel = async (given: File): Promise<string> => (await send(await modelFile(given, true))).upload;
/** The same for a file to print, which may be sliced already. */
export const sendPrint = async (given: File) => send(await modelFile(given, true, true));

async function send(f: File): Promise<{ upload: string; sliced: boolean }> {
  if (!f.name.toLowerCase().endsWith(".zip")) return call(Uploaded, "/api/upload", f);
  const d = await api<{ file: string; where: string; inside: string[] }>("/api/find/add", f);
  if (d.inside.length > 1) throw new Error(`That zip holds ${d.inside.length} models. Add it to your Library to get them all, or on the Find screen to choose one.`);
  return (await call(Uploaded, "/api/find/use", { where: d.where, file: d.file }));
}

/** The input inside a file button for models. No `accept`, on purpose: see files.ts. */
export const ModelInput = ({ run, disabled }: { run: (f: File) => unknown; disabled?: boolean }) =>
  <input type="file" disabled={disabled} onChange={(e) => { const f = e.target.files?.[0]; if (f) void run(f); e.target.value = ""; }} />;
