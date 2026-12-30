/** Files a person picked or dropped, with the folder each one was in. */
export interface Picked { file: File; folder: string }

export const TAKES = [".stl", ".3mf", ".obj", ".ply", ".glb", ".template", ".zip"];
export const MOST = 200 * 1024 * 1024;
const wanted = (n: string) => !n.startsWith(".") && !/\.gcode\.3mf$/i.test(n) && TAKES.some((e) => n.toLowerCase().endsWith(e));
const up = (path: string) => path.split("/").slice(0, -1).join("/");

export const fromInput = (list: FileList): Picked[] => [...list].filter((f) => wanted(f.name)).map((file) => ({ file, folder: up(file.webkitRelativePath) }));

/** Folders that are dropped have to be walked by hand. Ask for the entries before the first await, or the browser forgets them. */
export async function fromDrop(d: DataTransfer): Promise<Picked[]> {
  const entries = [...d.items].map((i) => i.webkitGetAsEntry()).filter((e) => !!e);
  const out: Picked[] = [];
  const walk = async (e: FileSystemEntry): Promise<void> => {
    if (e.name.startsWith(".")) return;
    if (e.isFile) {
      if (wanted(e.name)) out.push({ file: await new Promise<File>((ok, no) => (e as FileSystemFileEntry).file(ok, no)), folder: up(e.fullPath).replace(/^\//, "") });
      return;
    }
    const r = (e as FileSystemDirectoryEntry).createReader();
    for (;;) {                                              // a folder answers a hundred at a time
      const some = await new Promise<FileSystemEntry[]>((ok, no) => r.readEntries(ok, no));
      if (!some.length) break;
      for (const x of some) await walk(x);
    }
  };
  for (const e of entries) await walk(e);
  return out;
}
