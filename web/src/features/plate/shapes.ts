import { BufferAttribute, BufferGeometry, Color, Matrix4, Quaternion, Vector3 } from "three";
import { MeshBVH } from "three-mesh-bvh";
import { seen, start, type Core, type Painter, type V } from "../../../../harness/studio3d/plate/core.mjs";
import wasm from "../../../../harness/studio3d/plate/core.wasm?url";
import type { Part, Plate, Thing } from "./types";

export interface Shape { corners: Float32Array; triangles: Uint32Array; at: BufferAttribute; normal: BufferAttribute; tree: MeshBVH }

const file = async (key: string, end: string) => {
  const r = await fetch(`/api/plates/file?key=${key}&end=${end}`, { headers: { "X-App": "1" } });
  if (!r.ok) throw new Error("A shape on this plate is missing.");
  return r.arrayBuffer();
};
function once<T>(make: (key: string) => Promise<T>) {
  const known = new Map<string, Promise<T>>();
  return (key: string) => { let p = known.get(key); if (!p) { p = make(key); known.set(key, p); p.catch(() => known.delete(key)); } return p; };
}

export let core: Core;
const ready = once(async () => { core = await start(await (await fetch(wasm)).arrayBuffer()); });

export const shapes = new Map<string, Shape>();
// indirect: triangles keep their order, because paint is kept by their number
export const shape = once(async (key: string) => {
  const [b] = await Promise.all([file(key, "mesh"), ready("")]);
  const [nv, nf] = new Uint32Array(b, 0, 2), corners = new Float32Array(b, 8, nv * 3), triangles = new Uint32Array(b, 8 + nv * 12, nf * 3);
  const at = new Float32Array(nf * 9);
  for (let i = 0; i < triangles.length; i++) at.set(corners.subarray(triangles[i] * 3, triangles[i] * 3 + 3), i * 3);
  const g = new BufferGeometry().setAttribute("position", new BufferAttribute(at, 3));
  g.computeVertexNormals();
  const s = { corners, triangles, at: g.getAttribute("position") as BufferAttribute, normal: g.getAttribute("normal") as BufferAttribute, tree: new MeshBVH(g, { indirect: true } as object) };
  shapes.set(key, s);
  return s;
});

/* ---- paint: files on the server, and strokes made here that are still to be sent */
const texts = new Map<string, string>(), sent = new Map<string, string>();
let strokes = 0;
export const newPaint = (text: string) => { if (!text) return null; const key = `here-${++strokes}`; texts.set(key, text); return key; };
export const paintText = async (key: string | null) => {
  if (!key) return "";
  if (!texts.has(key)) texts.set(key, new TextDecoder().decode(await file(key, "paint")));
  return texts.get(key)!;
};
/** The plate with every stroke sent and named by the server. */
export async function sendPaint(p: Plate, send: (text: string) => Promise<string | null>): Promise<Plate> {
  const need = new Set(p.objects.flatMap((o) => o.parts.flatMap((q) => [q.paint, q.supports, q.seam])).filter((k): k is string => !!k?.startsWith("here-") && !sent.has(k)));
  await Promise.all([...need].map(async (k) => { const key = await send(texts.get(k)!); if (key) { sent.set(k, key); texts.set(key, texts.get(k)!); } }));
  const named = (k: string | null | undefined) => (k ? sent.get(k) ?? k : null);
  return { ...p, objects: p.objects.map((o) => ({ ...o, parts: o.parts.map((q) => ({ ...q, paint: named(q.paint), supports: named(q.supports), seam: named(q.seam) })) })) };
}

/* ---- where an object is */
const boxes = new Map<string, { lo: V; hi: V }>();
/** Its box around its own middle, sized and turned but not yet set down. */
export function box(o: Thing) {
  const key = JSON.stringify([o.turn, o.size, o.parts.map((p) => p.shape)]);
  let b = boxes.get(key);
  if (!b) {
    const e = new Matrix4().compose(new Vector3(), new Quaternion(...o.turn), new Vector3(...o.size)).elements;
    const lo: V = [Infinity, Infinity, Infinity], hi: V = [-Infinity, -Infinity, -Infinity];
    for (const p of o.parts) {
      const c = shapes.get(p.shape)?.corners;
      if (!c) return { lo: [0, 0, 0] as V, hi: [0, 0, 0] as V };
      for (let i = 0; i < c.length; i += 3) for (let k = 0; k < 3; k++) {
        const x = e[k] * c[i] + e[4 + k] * c[i + 1] + e[8 + k] * c[i + 2];
        if (x < lo[k]) lo[k] = x;
        if (x > hi[k]) hi[k] = x;
      }
    }
    b = { lo, hi };
    if (boxes.size > 500) boxes.clear();
    boxes.set(key, b);
  }
  return b;
}
export const dims = (o: Thing): V => { const { lo, hi } = box(o); return [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]; };
export const place = (o: Thing) => new Vector3(o.at[0], o.at[1], -box(o).lo[2]);

/** Objects in each other's way or over the edge, by id. */
export function clashes(p: Plate): Set<string> {
  if (!core || p.objects.some((o) => o.parts.some((q) => !shapes.has(q.shape)))) return new Set();
  const items = p.objects.map((o) => {
    const e = new Matrix4().compose(place(o), new Quaternion(...o.turn), new Vector3(...o.size)).elements;
    const all = o.parts.map((q) => { const s = shapes.get(q.shape)!; return seen(s.corners, s.triangles, [e[0], e[4], e[8], e[12], e[1], e[5], e[9], e[13]]); });
    const points = new Float32Array(all.reduce((n, a) => n + a.length, 0));
    all.reduce((at, a) => { points.set(a, at); return at + a.length; }, 0);
    return { points };
  });
  const bad = new Set(core.clashes([p.printer.bed[0], p.printer.bed[1]], items).flat().map((i) => p.objects[i].id));
  for (const o of p.objects) if (dims(o)[2] > p.printer.bed[2]) bad.add(o.id);
  return bad;
}

/** Where the tower for color changes will stand: undefined when none is needed, null when there is no room. The engine
 * (easy/colors.py, room) picks the spot the same way when it slices. */
export function tower(p: Plate): { x: number; y: number; size: number } | null | undefined {
  const parts = p.objects.flatMap((o) => o.parts);
  const colors = new Set(parts.map((q) => q.color)).size + (parts.some((q) => q.paint) ? 1 : 0);
  if (colors < 2) return undefined;
  const at = p.objects.map((o) => { const { lo, hi } = box(o); return [o.at[0] + lo[0] - 6, o.at[1] + lo[1] - 6, o.at[0] + hi[0] + 6, o.at[1] + hi[1] + 6]; });
  const [mx, my] = [0, 1].map((k) => at.reduce((n, b) => n + b[k] + b[k + 2], 0) / 2 / at.length);
  for (const w of [46, 36]) {
    let best: { x: number; y: number; far: number } | null = null;
    for (let x = 8; x <= p.printer.bed[0] - 8 - w + 0.01; x += 4) for (let y = 8; y <= p.printer.bed[1] - 8 - w + 0.01; y += 4) {
      const far = Math.hypot(x + w / 2 - mx, y + w / 2 - my);
      if ((!best || far < best.far) && !at.some((b) => x < b[2] && x + w > b[0] && y < b[3] && y + w > b[1])) best = { x: x + w / 2, y: y + w / 2, far };
    }
    if (best) return { x: best.x, y: best.y, size: Math.min(w, 22 + 5 * colors) };
  }
  return null;
}

/** Which of its own axes runs along each axis of the plate. */
export function along(o: Thing): [number, number, number] {
  const e = new Matrix4().makeRotationFromQuaternion(new Quaternion(...o.turn)).elements, left = [0, 1, 2];
  return [0, 1, 2].map((k) => { const best = left.reduce((a, b) => (Math.abs(e[b * 4 + k]) > Math.abs(e[a * 4 + k]) + 1e-6 ? b : a)); left.splice(left.indexOf(best), 1); return best; }) as [number, number, number];
}

/** One part on screen: its triangles in the colors they are painted. */
export class Skin {
  readonly base = new BufferGeometry();
  /** Triangles that are painted in smaller pieces are drawn again, over the whole ones. */
  readonly over = new BufferGeometry();
  painter: Painter | null = null;
  key: string | null = null;
  private shown: Uint8Array = new Uint8Array(0);
  private colors: BufferAttribute;
  private palette: Uint16Array[] = [];
  constructor(readonly s: Shape) {
    this.colors = new BufferAttribute(new Uint16Array(s.at.array.length), 3, true);
    this.base.setAttribute("position", s.at).setAttribute("normal", s.normal).setAttribute("color", this.colors);
    this.base.boundsTree = s.tree;
    this.base.computeBoundingSphere();
    this.over.boundingSphere = this.base.boundingSphere;
  }
  open(size: V) { this.painter ??= core.painter(this.s.corners, this.s.triangles, size); this.painter.size(...size); return this.painter; }
  paint(colors: string[]) {
    const p = colors.map((c) => Uint16Array.from(new Color(c).toArray(), (x) => Math.round(x * 65535)));
    if (p.length === this.palette.length && p.every((c, i) => c.every((x, k) => x === this.palette[i][k]))) return;
    this.palette = p; this.shown = new Uint8Array(0);
    this.refresh();
  }
  refresh() {
    if (!this.palette.length) return;
    const n = this.s.triangles.length / 3, now = this.painter?.colors() ?? new Uint8Array(n), all = this.shown.length !== n, to = this.colors.array;
    const of = (c: number) => this.palette[c] ?? this.palette[0];
    let lo = n, hi = -1;
    for (let i = 0; i < n; i++) if (all || now[i] !== this.shown[i]) {
      const c = of(now[i] === 255 ? 0 : now[i]);
      for (let k = 0; k < 9; k += 3) to.set(c, i * 9 + k);
      if (i < lo) lo = i;
      hi = i;
    }
    if (hi >= 0) { this.colors.clearUpdateRanges(); this.colors.addUpdateRange(lo * 9, (hi - lo + 1) * 9); this.colors.needsUpdate = true; }
    this.shown = now;
    const small = this.painter?.pieces(), m = small?.colors.length ?? 0;
    const paint = new Uint16Array(m * 9);
    for (let i = 0; i < m; i++) for (let k = 0; k < 9; k += 3) paint.set(of(small!.colors[i]), i * 9 + k);
    this.over.setAttribute("position", new BufferAttribute(small?.corners ?? new Float32Array(0), 3)).setAttribute("color", new BufferAttribute(paint, 3, true));
    if (m) this.over.computeVertexNormals();
    this.over.boundingSphere = this.base.boundingSphere;
  }
  close() { this.painter?.close(); this.painter = null; this.base.boundsTree = undefined; this.base.dispose(); this.over.dispose(); }
}

/** Plain gray, green for here, red for never. */
export const MARKED = ["#c3c8d0", "#1fa463", "#e5484d"];
export const partColors = (p: Plate, q: Part) => [p.colors[q.color - 1]?.color ?? "#ff6b35", ...p.colors.map((c) => c.color)];
declare module "three" { interface BufferGeometry { boundsTree?: MeshBVH } }
