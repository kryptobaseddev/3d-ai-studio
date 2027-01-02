/**
 * Picking model files. Never put an `accept` on a file button that takes models: iPhones and iPads don't know what an STL or a
 * 3MF is, so they gray the files out and nothing can be chosen. The file is looked at after it is picked instead.
 */
export const MODELS = [".stl", ".3mf", ".obj", ".ply", ".glb"];
const PHOTOS = /\.(png|jpe?g|webp|heic|heif|bmp|gif)$/i;
export const isPhoto = (f: File) => f.type.startsWith("image/") || PHOTOS.test(f.name);
export const TYPES = "STL, 3MF, OBJ, PLY or GLB";
const ends = (n: string, all: string[]) => all.some((e) => n.toLowerCase().endsWith(e));
const read = async (f: File, from: number, to?: number) => new TextDecoder("latin1").decode(await f.slice(from, to).arrayBuffer());

/** What a file is, from its first bytes. Phones sometimes save a 3MF as a .zip, or an STL as a .txt. */
async function kind(f: File): Promise<string | null> {
  const head = await read(f, 0, 1024);
  if (head.startsWith("PK\x03\x04")) return /3D\/[^/]*\.model/i.test(await read(f, Math.max(0, f.size - 65536))) ? ".3mf" : ".zip";
  if (head.startsWith("glTF")) return ".glb";
  if (/^ply\r?\n/.test(head)) return ".ply";
  if (/^\s*solid\b/.test(head) && /\bfacet\b/.test(head)) return ".stl";
  if (f.size >= 134) {
    const n = new DataView(await f.slice(80, 84).arrayBuffer()).getUint32(0, true);
    if (84 + n * 50 === f.size) return ".stl";
  }
  return null;
}

const WHY: [RegExp, string][] = [
  [/\.b?gcode$/i, "holds only instructions for a printer. Add the 3MF your slicer saves, or the model itself."],
  [/\.(step|stp|iges|igs|f3d|sldprt|scad|blend|fbx|ipt|skp|3ds|dxf)$/i, `is a design program's own file. Save it there as 3MF or STL, then add that.`],
  [/\.(rar|7z|tar|gz)$/i, "is packed in a way that can't be opened here. Unpack it first, or use a zip."],
];

const SLICED = /\.gcode\.3mf$/i;

/** The file, under a name that says what it is, or an error a person can act on. `sliced` also takes a print that is ready for the printer. */
export async function modelFile(f: File, zip = false, sliced = false): Promise<File> {
  const no = WHY.find(([r]) => r.test(f.name));
  if (no) throw new Error(`${f.name} ${no[1]}`);
  if (!sliced && SLICED.test(f.name)) throw new Error(`${f.name} is sliced already. Open it under My prints to print it as it is, or add the model itself here.`);
  if (!f.size) throw new Error(`${f.name} is empty. If it is still downloading, wait until it is done.`);
  const is = await kind(f), good = zip ? [...MODELS, ".zip"] : MODELS;
  if (is ? !ends(f.name, [is]) : false) {
    const stem = f.name.replace(/\.(txt|zip|bin|dat|stl|3mf|obj|ply|glb)$/i, "");
    f = new File([f], (ends(stem, [is!]) ? stem : stem + is), { type: f.type });
  }
  if (is === ".zip" && !zip) throw new Error("That is a zip. Add it on the Find screen or in the Library, which open zips.");
  if (!ends(f.name, good)) throw new Error(`${f.name} isn't a 3D model. Use ${TYPES}${zip ? ", or a zip of them" : ""}.`);
  return f;
}
