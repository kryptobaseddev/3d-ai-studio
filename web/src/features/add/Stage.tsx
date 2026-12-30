import { ArrowsClockwise } from "@phosphor-icons/react";
import { Grid, Html, Line, OrbitControls } from "@react-three/drei";
import { Canvas, useFrame, useThree } from "@react-three/fiber";
import { useEffect, useImperativeHandle, useMemo, useRef, type PointerEvent as Press, type Ref } from "react";
import { BackSide, Color, FrontSide, Matrix4, Mesh, MeshStandardMaterial, Raycaster, Vector2, Vector3, type BufferGeometry, type Camera } from "three";
import { acceleratedRaycast, MeshBVH } from "three-mesh-bvh";
import { Fit } from "../../ui/Viewer";
import { moved, type Item, type P3, type Seen, type Told } from "./shape";

export interface Spot { at: P3; out: P3 }
export interface Drawn { seen: Seen; items: Item[] }
export interface StageHandle { /** A free place on the model in the middle of what is on screen. */ middle: () => Spot | null }
interface Props {
  ref?: Ref<StageHandle>;
  base: BufferGeometry; tint: string; items: Item[]; drawn?: Drawn; picked?: string;
  onPick: (id: string) => void;
  /** `done` is false while a finger is still moving it. */
  onChange: (id: string, change: Partial<Item>, done: boolean) => void;
}

/** The model with everything on it. Drag an item to move it over the surface, tap a place to send it there, and drag its
 * handle or pinch it to change size and turn. Anywhere else turns the view. */
export default function Stage(p: Props) {
  return (
    <Canvas dpr={[1, 2]} frameloop="demand" camera={{ position: [100, -200, 90], up: [0, 0, 1], fov: 36, near: 1, far: 6000 }}>
      <hemisphereLight intensity={1.2} color="#ffffff" groundColor="#6b7078" />
      <directionalLight position={[160, -220, 330]} intensity={2} />
      <directionalLight position={[-250, 100, 150]} intensity={0.7} />
      <Inside {...p} />
      <Grid args={[320, 320]} position={[0, 0, -0.05]} rotation={[Math.PI / 2, 0, 0]} cellSize={10} sectionSize={50} cellThickness={0.5} sectionThickness={0.8} cellColor="#8b919b" sectionColor="#737985" fadeDistance={1500} />
      <OrbitControls makeDefault enableDamping minDistance={5} />
    </Canvas>
  );
}

const xy = (e: { clientX: number; clientY: number }) => new Vector2(e.clientX, e.clientY);
/** Quarter turns are easy to hit. */
const neat = (a: number) => { const d = ((((a + 180) % 360) + 360) % 360) - 180, q = Math.round(d / 90) * 90; return Math.round(Math.abs(d - q) < 5 ? (q === -180 ? 180 : q) : d); };

function Inside({ ref, base, tint, items, drawn, picked, onPick, onChange }: Props) {
  const { camera, controls, gl, invalidate, size } = useThree();
  const solid = useMemo(() => {
    const m = new Mesh(base, new MeshStandardMaterial({ side: FrontSide }));
    base.boundsTree ??= new MeshBVH(base);
    m.raycast = acceleratedRaycast;
    return m;
  }, [base]);
  const ray = useMemo(() => Object.assign(new Raycaster(), { firstHitOnly: true }), []);
  const was = (i: number) => { const j = drawn?.items.findIndex((x) => x.id === items[i].id) ?? -1; return j < 0 ? undefined : { told: drawn!.seen.items[j], item: drawn!.items[j], j }; };
  const now = items.map((x, i) => { const w = was(i); return { x, i, told: w?.told, j: w?.j ?? -1, m: moved(w, x) }; });
  const box = () => gl.domElement.getBoundingClientRect();
  const onScreen = (v: Vector3) => { const b = box(), q = v.clone().project(camera); return new Vector2(b.left + ((q.x + 1) / 2) * b.width, b.top + ((1 - q.y) / 2) * b.height); };
  const hit = (at: Vector2): Spot | null => {
    const b = box();
    ray.setFromCamera(new Vector2(((at.x - b.left) / b.width) * 2 - 1, 1 - ((at.y - b.top) / b.height) * 2), camera);
    const h = ray.intersectObject(solid)[0];
    return h?.face ? { at: h.point.toArray().map((n) => Math.round(n * 1000) / 1000) as P3, out: h.face.normal.toArray() as P3 } : null;
  };
  const over = (at: Vector2) => now.filter(({ told, m }) => {
    if (!told?.outline || !told.frame || !told.at) return false;
    const mid = new Vector3(...told.at).applyMatrix4(m), out = new Vector3(...told.frame[2]).transformDirection(m);
    return out.dot(camera.position.clone().sub(mid)) > 0 && within(at, told.outline.map((q) => onScreen(new Vector3(...q).applyMatrix4(m))));
  });
  useImperativeHandle(ref, () => ({
    middle: () => {
      const b = box(), c = new Vector2(b.left + b.width / 2, b.top + b.height / 2), k = Math.min(b.width, b.height);
      const spots = [[0, 0], [0, 0.18], [0, -0.18], [0.2, 0], [-0.2, 0], [0, 0.3], [0, -0.3]].map(([x, y]) => c.clone().add(new Vector2(x * k, y * k)));
      return spots.filter((s) => !over(s).length).map(hit).find(Boolean) ?? spots.map(hit).find(Boolean) ?? null;
    },
  }));

  // the listeners stay the same while the page redraws under a moving finger
  const live = useRef({ now, picked, hit, over, onScreen, onPick, onChange });
  live.current = { now, picked, hit, over, onScreen, onPick, onChange };
  useEffect(() => {
    // the frame, not the canvas, so a finger that lands on the handle can be half of a pinch
    const el = gl.domElement.closest<HTMLElement>(".add-stage") ?? gl.domElement, c = controls as unknown as { enabled: boolean } | null;
    const down = new Map<number, Vector2>();
    let drag: { id: string; off: Vector2; last?: Partial<Item> } | null = null, pinch: ReturnType<typeof grip> | null = null, tap: { at: Vector2; t: number } | null = null, frame = 0, knob = -1;
    const middle = (id: string) => { const n = live.current.now.find((q) => q.x.id === id); return n?.told?.at ? live.current.onScreen(new Vector3(...n.told.at).applyMatrix4(n.m)) : new Vector2(); };
    const press = (e: PointerEvent) => {
      if (e.button) return;
      if (knob >= 0) { e.stopImmediatePropagation(); return; }
      if (!down.size && (e.target as Element).closest(".add-grip")) { knob = e.pointerId; return; }
      down.set(e.pointerId, xy(e));
      const l = live.current;
      if (down.size === 2 && drag) {                                  // a second finger on the same item: size and turn
        const [a, b] = [...down.values()], x = l.now.find((q) => q.x.id === drag!.id)?.x;
        if (x) pinch = grip(x, a, b);
        e.stopImmediatePropagation();
        return;
      }
      if (down.size > 1) { tap = null; return; }
      const on = l.over(xy(e)), n = on.find((q) => q.x.id === l.picked) ?? on.at(-1);
      if (!n) { tap = { at: xy(e), t: e.timeStamp }; return; }
      e.stopImmediatePropagation();                                   // the view stays still
      if (c) c.enabled = false;
      gl.domElement.setPointerCapture(e.pointerId);
      drag = { id: n.x.id, off: xy(e).sub(middle(n.x.id)) };
      if (n.x.id !== l.picked) l.onPick(n.x.id);
    };
    const step = () => {
      frame = 0;
      if (!drag) return;
      const [a, b] = [...down.values()], l = live.current;
      const change = pinch && b ? pinch(a, b) : a && !pinch ? l.hit(a.clone().sub(drag.off)) : null;
      if (change) { drag.last = change; l.onChange(drag.id, sideless(change), false); }
    };
    const move = (e: PointerEvent) => {
      if (!down.has(e.pointerId)) return;
      const from = down.get(e.pointerId)!;
      if (drag && !drag.last && !pinch && from.distanceTo(xy(e)) < 4) return;
      down.set(e.pointerId, xy(e));
      if (drag) { e.stopImmediatePropagation(); frame ||= requestAnimationFrame(step); }
    };
    const up = (e: PointerEvent) => {
      if (e.pointerId === knob) knob = -1;
      if (!down.delete(e.pointerId)) return;
      const l = live.current;
      if (drag && !down.size) {
        if (frame) { cancelAnimationFrame(frame); frame = 0; }
        if (drag.last) l.onChange(drag.id, sideless(drag.last), true);
        drag = null; pinch = null;
        if (c) c.enabled = true;
      } else if (tap && l.picked && e.type === "pointerup" && tap.at.distanceTo(xy(e)) < 6 && e.timeStamp - tap.t < 500) {
        const s = l.hit(tap.at);
        if (s) l.onChange(l.picked, sideless(s), true);
      }
      tap = null;
    };
    el.addEventListener("pointerdown", press, true); el.addEventListener("pointermove", move, true);
    el.addEventListener("pointerup", up, true); el.addEventListener("pointercancel", up, true);
    return () => {
      cancelAnimationFrame(frame); if (c) c.enabled = true;
      el.removeEventListener("pointerdown", press, true); el.removeEventListener("pointermove", move, true);
      el.removeEventListener("pointerup", up, true); el.removeEventListener("pointercancel", up, true);
    };
  }, [gl, controls]);
  useEffect(() => invalidate(), [items, drawn, picked, tint, size, invalidate]);

  const cut = drawn?.seen.shapes.model;
  const dark = useMemo(() => new Color(tint).multiplyScalar(0.35), [tint]);
  return <>
    <Fit of={base.uuid}><mesh geometry={cut ?? base} raycast={() => null}><meshStandardMaterial color={tint} roughness={0.65} metalness={0.02} flatShading /></mesh></Fit>
    {now.map(({ x, j, m, told }) => {
      const g = drawn?.seen.shapes[`item-${j}`], hole = !!cut && x.style === "cut";
      return <group key={x.id} matrixAutoUpdate={false} matrix={m}>
        {g && j >= 0 && <mesh geometry={g} raycast={() => null}><meshStandardMaterial color={x.style === "cut" ? dark : x.color} roughness={0.65} metalness={0.02} flatShading key={String(hole)} side={hole ? BackSide : FrontSide} polygonOffset={hole} polygonOffsetFactor={-1} polygonOffsetUnits={-1} /></mesh>}
        {x.id === picked && told?.outline && <Around told={told} item={x} m={m} camera={camera} onScreen={onScreen} onChange={(c, done) => onChange(x.id, c, done)} />}
      </group>;
    })}
  </>;
}

const sideless = (c: Partial<Item>): Partial<Item> => (c.at ? { ...c, side: undefined, across: undefined, up: undefined } : c);

/** Two points held on an item. Moving them apart makes it bigger, and turning them turns it. */
function grip(x: Item, a: Vector2, b: Vector2) {
  const d = b.clone().sub(a), far = Math.max(d.length(), 8), way = Math.atan2(d.y, d.x);
  return (a: Vector2, b: Vector2): Partial<Item> => {
    const e = b.clone().sub(a);
    return { size: Math.round(Math.min(1000, Math.max(1, (x.size * e.length()) / far)) * 10) / 10, turn: neat(x.turn - ((Math.atan2(e.y, e.x) - way) * 180) / Math.PI) };
  };
}

function within(p: Vector2, ring: Vector2[]) {
  let inside = false;
  const near = 10;                                     // a little around it counts too, for fingers
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const a = ring[i], b = ring[j];
    if (a.y > p.y !== b.y > p.y && p.x < ((b.x - a.x) * (p.y - a.y)) / (b.y - a.y) + a.x) inside = !inside;
    const ab = b.clone().sub(a), t = Math.min(1, Math.max(0, p.clone().sub(a).dot(ab) / (ab.lengthSq() || 1)));
    if (a.clone().addScaledVector(ab, t).distanceTo(p) < near) return true;
  }
  return inside;
}

/** The line round the picked item, and its handle. */
function Around({ told, item, m, onScreen, onChange }: { told: Told; item: Item; m: Matrix4; camera: Camera; onScreen: (v: Vector3) => Vector2; onChange: (c: Partial<Item>, done: boolean) => void }) {
  const held = useRef<{ mid: Vector2; go: ReturnType<typeof grip>; last?: Partial<Item> } | null>(null);
  const ring = told.outline!;
  const knob = useRef<HTMLButtonElement>(null);
  const { gl, invalidate } = useThree();
  // just outside the corner so it never covers a small item, and always inside the frame
  useFrame(() => {
    if (!knob.current) return;
    const b = gl.domElement.getBoundingClientRect(), corner = onScreen(new Vector3(...ring[24]).applyMatrix4(m)), mid = onScreen(new Vector3(...told.at!).applyMatrix4(m));
    const to = corner.clone().add(corner.clone().sub(mid).setLength(20));
    to.set(Math.min(b.right - 20, Math.max(b.left + 20, to.x)), Math.min(b.bottom - 20, Math.max(b.top + 20, to.y))).sub(corner);
    knob.current.style.transform = `translate(${to.x.toFixed(1)}px, ${to.y.toFixed(1)}px)`;
  });
  const press = (e: Press<HTMLButtonElement>) => {
    e.preventDefault(); e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const mid = onScreen(new Vector3(...told.at!).applyMatrix4(m));
    held.current = { mid, go: grip(item, mid, xy(e)) };
  };
  const move = (e: Press<HTMLButtonElement>) => { const h = held.current; if (h) { h.last = h.go(h.mid, xy(e)); onChange(h.last, false); } };
  const up = () => { const h = held.current; held.current = null; if (h?.last) onChange(h.last, true); };
  return <>
    <Line points={[...ring, ring[0]]} color="#ff642b" lineWidth={2} depthTest={false} transparent renderOrder={5} raycast={() => null} />
    <Html position={ring[24]} zIndexRange={[5, 5]}><button ref={(el) => { knob.current = el; if (el) invalidate(); }} type="button" className="add-grip" tabIndex={-1} aria-hidden onPointerDown={press} onPointerMove={move} onPointerUp={up} onPointerCancel={up}><ArrowsClockwise size={16} weight="bold" /></button></Html>
  </>;
}
