import { BufferAttribute, BufferGeometry, Matrix4, Vector3 } from "three";
import { ApiError } from "../../lib/api";

export type P3 = [number, number, number];
export type Style = "raised" | "cut" | "level";
/** Words or a picture on the model. `at` is on the surface and `out` is the way it faces there; an agent may give a side instead. */
export interface Item { id: string; text?: string; font?: string; picture?: string; look?: string; invert?: boolean; at?: P3; out?: P3; side?: string; across?: number; up?: number; size: number; depth: number; turn: number; style: Style; color: string }
/** What the engine says about one item. `frame` is its right, up and out. */
export interface Told { at?: P3; frame?: [P3, P3, P3]; outline?: P3[]; warnings?: string[]; error?: string }
export interface Seen { items: Told[]; shapes: Record<string, BufferGeometry> }

/** For the engine: without what only this page knows. */
export const plain = (items: Item[]) => items.map(({ id: _, ...x }) => x);

/** The engine's shapes: a length, a line of JSON, then corners and triangles as they are in memory. */
export async function shapes(path: string, body?: unknown, signal?: AbortSignal): Promise<Seen> {
  const r = await fetch(path, { method: body ? "POST" : "GET", signal, headers: { "X-App": "1" }, body: body ? JSON.stringify(body) : undefined })
    .catch((e) => { if (e instanceof DOMException) throw e; throw new ApiError("Can't reach the app. Check that it is still running.", 0); });
  if (r.status === 401) dispatchEvent(new Event("signed-out"));
  if (!r.ok) throw new ApiError((await r.json().catch(() => ({}))).error || "Something went wrong.", r.status);
  const raw = await r.arrayBuffer(), n = new DataView(raw).getUint32(0, true);
  const { items = [], shapes: at } = JSON.parse(new TextDecoder().decode(new Uint8Array(raw, 4, n))) as { items?: Told[]; shapes: Record<string, [number, number, number, number]> };
  return { items, shapes: Object.fromEntries(Object.entries(at).map(([k, [a, v, b, f]]) => {
    const g = new BufferGeometry();
    g.setAttribute("position", new BufferAttribute(new Float32Array(raw, 4 + n + a, v * 3), 3));
    g.setIndex(new BufferAttribute(new Uint32Array(raw, 4 + n + b, f * 3), 1));
    return [k, g];
  })) };
}

/** The same rule as `frame` in rust/tools/src/onto.rs: up is up on walls, and away from you on flat tops. */
export function frame(out: P3, turn: number): [Vector3, Vector3, Vector3] {
  const n = new Vector3(...out).normalize();
  const u = Math.abs(n.z) > 0.95 ? new Vector3(0, 1, 0) : new Vector3(0, 0, 1);
  u.addScaledVector(n, -u.dot(n)).normalize();
  const r = new Vector3().crossVectors(u, n), a = (turn * Math.PI) / 180, c = Math.cos(a), s = Math.sin(a);
  return [r.clone().multiplyScalar(c).addScaledVector(u, s), u.clone().multiplyScalar(c).addScaledVector(r, -s), n];
}

const place = (at: P3, [r, u, n]: Vector3[]) => new Matrix4().makeBasis(r, u, n).setPosition(...at);

/** How far an item has moved since the engine last drew it, so it follows a finger without waiting. */
export function moved(was: { told: Told; item: Item } | undefined, now: Item): Matrix4 {
  const t = was?.told;
  if (!was || !t?.at || !t.frame || !now.at || !now.out || (was.item.at === now.at && was.item.turn === now.turn && was.item.size === now.size)) return new Matrix4();
  const k = now.size / was.item.size;
  const [r, u, n] = t.frame.map((v) => new Vector3(...v));
  // turned about its own direction when it stays put, which keeps the engine's evened-out direction
  const to = was.item.out === now.out ? turned(r, u, n, now.turn - was.item.turn) : frame(now.out, now.turn);
  return place(now.at, to).scale(new Vector3(k, k, 1)).multiply(place(t.at, [r, u, n]).invert());
}
function turned(r: Vector3, u: Vector3, n: Vector3, by: number) {
  const a = (by * Math.PI) / 180;
  return [r.clone().applyAxisAngle(n, a), u.clone().applyAxisAngle(n, a), n];
}
