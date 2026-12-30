// Runs core.wasm for the Python engine: one JSON request on stdin, one JSON answer on stdout. See core.py.
import { readFileSync, writeFileSync } from "node:fs";
import { seen, start } from "./core.mjs";

const core = await start(readFileSync(new URL("./core.wasm", import.meta.url)));
const ask = JSON.parse(readFileSync(0, "utf8"));
const mesh = (path) => {
  const b = readFileSync(path), a = b.buffer.slice(b.byteOffset, b.byteOffset + b.length), n = new Uint32Array(a, 0, 2);
  return { corners: new Float32Array(a, 8, n[0] * 3), triangles: new Uint32Array(a, 8 + n[0] * 12, n[1] * 3) };
};
const open = (p) => {
  const m = mesh(p.mesh), k = core.painter(m.corners, m.triangles, p.scale);
  if (p.paint && !k.load(p.paint)) throw new Error("this paint belongs to another shape");
  return k;
};
const known = new Map();
const items = () => ask.items.map((i) => {
  const key = JSON.stringify([i.parts, i.m]), was = known.get(key);
  if (was) return { points: was, fixed: i.fixed };
  const all = i.parts.map((p) => { const m = mesh(p); return seen(m.corners, m.triangles, i.m); });
  const points = new Float32Array(all.reduce((n, a) => n + a.length, 0));
  all.reduce((at, a) => { points.set(a, at); return at + a.length; }, 0);
  known.set(key, points);
  return { points, fixed: i.fixed };
});
const todo = {
  /** Paint steps, [name, ...inputs] as in core.d.mts. */
  paint: () => { const p = open(ask); for (const [name, ...inputs] of ask.steps) p[name](...inputs); return { paint: p.save(), areas: p.areas() }; },
  /** The paint of `from` on another mesh in the same place. Parts of `from` with their own color count as painted in it. */
  take: () => { const p = open(ask); for (const f of ask.from) { const o = open(f); if (f.color) o.swap([f.color]); p.takeMore(o); o.close(); } return { paint: p.save(), areas: p.areas() }; },
  /** Every painted piece as its own triangle, for a picture: nine floats each, then a color number each. */
  leaves: () => {
    const m = mesh(ask.mesh), p = open(ask), all = p.colors(), small = p.pieces(), whole = [...all.keys()].filter((i) => all[i] !== 255);
    const at = new Float32Array((whole.length + small.colors.length) * 9), color = new Uint8Array(at.length / 9);
    whole.forEach((f, k) => { for (let c = 0; c < 3; c++) at.set(m.corners.subarray(m.triangles[f * 3 + c] * 3, m.triangles[f * 3 + c] * 3 + 3), k * 9 + c * 3); color[k] = all[f]; });
    at.set(small.corners, whole.length * 9); color.set(small.colors, whole.length);
    writeFileSync(ask.to, Buffer.concat([Buffer.from(at.buffer), color]));
    return { count: color.length };
  },
  arrange: () => core.arrange(ask.bed, ask.gap, ask.turn, items()),
  clashes: () => core.clashes(ask.bed, items()),
};
process.stdout.write(JSON.stringify(todo[ask.do]()));
