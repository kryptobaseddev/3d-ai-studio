import { Grid, Line, OrbitControls } from "@react-three/drei";
import { Canvas, useThree } from "@react-three/fiber";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { Box3, DoubleSide, FrontSide, Group, Mesh, MeshStandardMaterial, Plane, Quaternion, Raycaster, Shape as Outline, Vector2, Vector3, type Intersection, type PerspectiveCamera } from "three";
import { acceleratedRaycast } from "three-mesh-bvh";
import type { OrbitControls as Controls } from "three-stdlib";
import { box, dims, MARKED, newPaint, paintText, partColors, place, shape, shapes, Skin, tower } from "./shapes";
import type { Cut, Layer, PaintSet, Plate, Thing, Tool } from "./types";

export interface StageProps {
  plate: Plate; tool: Tool; picks: string[]; paint: PaintSet; cut: Cut | null; bad: Set<string>;
  /** `more` adds it to what is picked, or takes it out. */
  pick: (id: string | null, more?: boolean) => void;
  /** Nothing above this height is shown, to see inside. */
  inside: number | null; apart: number;
  /** The points tapped to measure between; null when not measuring. */
  ruler: V3[] | null;
  measure: (at: V3) => void;
  /** The color change tower was tapped. */
  ask: () => void;
  /** Change objects and remember it as one step. */
  edit: (f: (o: Thing) => Thing) => void;
  look: { to: "all" | "plate" | "top"; n: number };
}
export type V3 = [number, number, number];
interface Seen { mesh: Mesh; group: Group; skin: Skin; o: Thing; part: number }
type Seeing = Map<string, Seen>;
const UP = new Vector3(0, 0, 1);
const ZERO = new Vector3();
const LAYER = 0.2;

export default function Stage(p: StageProps) {
  const wrap = useRef<HTMLDivElement>(null), now = useRef(p);
  now.current = p;
  const [w, d] = p.plate.printer.bed;
  return (
    <div className="plate-stage" ref={wrap} role="application" aria-label={`The ${p.plate.printer.model}'s build plate with ${p.plate.objects.length} objects`} data-tool={p.tool}>
      <Canvas flat dpr={[1, 2]} gl={{ localClippingEnabled: true }} frameloop="demand" camera={{ position: [w / 2, -d, d], up: [0, 0, 1], fov: 34, near: 2, far: 6000 }}>
        <hemisphereLight intensity={2.1} color="#ffffff" groundColor="#a4a8ae" />
        <directionalLight position={[w * 1.5, -d, 420]} intensity={1.25} />
        <directionalLight position={[-w, d, 200]} intensity={0.4} />
        <Bed w={w} d={d} />
        <Things {...p} wrap={wrap} now={now} />
        <OrbitControls makeDefault enableDamping dampingFactor={0.15} minDistance={8} maxDistance={2500} />
      </Canvas>
    </div>
  );
}

function Bed({ w, d }: { w: number; d: number }) {
  const outline = useMemo(() => {
    const r = 8, s = new Outline();
    s.moveTo(r, 0).lineTo(w / 2 - 34, 0).lineTo(w / 2 - 28, -9).lineTo(w / 2 + 28, -9).lineTo(w / 2 + 34, 0).lineTo(w - r, 0).quadraticCurveTo(w, 0, w, r).lineTo(w, d - r).quadraticCurveTo(w, d, w - r, d).lineTo(r, d).quadraticCurveTo(0, d, 0, d - r).lineTo(0, r).quadraticCurveTo(0, 0, r, 0);
    return s;
  }, [w, d]);
  return <group raycast={() => null}>
    <mesh position={[0, 0, -0.35]}><shapeGeometry args={[outline]} /><meshBasicMaterial color="#3d434c" side={DoubleSide} /></mesh>
    <Grid args={[w, d]} position={[w / 2, d / 2, -0.12]} rotation={[Math.PI / 2, 0, 0]} cellSize={10} sectionSize={50} cellThickness={0.6} sectionThickness={1} cellColor="#565d68" sectionColor="#7d8592" fadeDistance={2500} />
  </group>;
}

type Hands = StageProps & { wrap: RefObject<HTMLDivElement | null>; now: RefObject<StageProps> };
function Things(p: Hands) {
  const { plate, tool, picks, cut, bad } = p, layer: Layer = tool === "paint" ? p.paint.layer : "paint";
  const seeing = useRef<Seeing>(new Map());
  const [loaded, setLoaded] = useState(0);
  const { invalidate } = useThree();
  const keys = [...new Set(plate.objects.flatMap((o) => o.parts.map((q) => q.shape)))].sort().join();
  useEffect(() => { let on = true; void Promise.all(keys.split(",").filter(Boolean).map(shape)).then(() => on && setLoaded((n) => n + 1), console.error); return () => { on = false; }; }, [keys]);
  const here = plate.objects.filter((o) => o.parts.every((q) => shapes.has(q.shape)));
  useEffect(() => invalidate());
  const one = picks.length === 1 ? here.find((o) => o.id === picks[0]) : undefined;
  const clip = useMemo(() => (p.inside === null ? null : [new Plane(new Vector3(0, 0, -1), p.inside)]), [p.inside]);
  const ring = useHands(p, seeing);
  const spot = useMemo(() => (here.length === plate.objects.length ? tower(plate) : undefined), [plate, loaded]), tall = here.reduce((n, o) => Math.max(n, dims(o)[2]), 1);         // eslint-disable-line react-hooks/exhaustive-deps
  useCamera(p, here, loaded);
  return <>
    {here.map((o) => <One key={o.id} o={o} plate={plate} seeing={seeing.current} layer={layer} clip={clip} apart={p.apart} />)}
    {!p.apart && here.filter((o) => picks.includes(o.id) || bad.has(o.id)).map((o) => <Edges key={o.id} o={o} color={bad.has(o.id) ? "#ff4d5e" : "#ff642b"} />)}
    {spot && <mesh name="tower" position={[spot.x, spot.y, tall / 2]}><boxGeometry args={[spot.size, spot.size, tall]} /><meshBasicMaterial color="#aeb6c2" transparent opacity={0.32} depthWrite={false} /></mesh>}
    {p.ruler && <Ruler at={p.ruler} />}
    {one && tool === "turn" && <Around o={one} />}
    {one && tool === "cut" && cut && <Knife o={one} cut={cut} />}
    <group ref={ring} visible={false} raycast={() => null}><mesh><ringGeometry args={[0.94, 1, 48]} /><meshBasicMaterial color="#ffffff" side={DoubleSide} depthTest={false} transparent opacity={0.9} /></mesh>
      <mesh><ringGeometry args={[1, 1.05, 48]} /><meshBasicMaterial color="#111418" side={DoubleSide} depthTest={false} transparent opacity={0.7} /></mesh></group>
  </>;
}

/** Two points and the line between them, seen through everything. */
function Ruler({ at }: { at: V3[] }) {
  const { camera } = useThree();
  return <>{at.map((p, i) => <mesh key={i} position={p} scale={camera.position.distanceTo(new Vector3(...p)) * 0.008} renderOrder={5} raycast={() => null}><sphereGeometry args={[1, 16, 12]} /><meshBasicMaterial color="#ff642b" depthTest={false} transparent /></mesh>)}
    {at.length === 2 && <Line points={at} color="#ff642b" lineWidth={3} depthTest={false} transparent renderOrder={5} raycast={() => null} />}</>;
}

interface Look { layer: Layer; clip: Plane[] | null; move?: Vector3 }
/** How far each part moves away from the middle of its model, so one sees how they fit. The lowest stays on the plate. */
function apartBy(o: Thing, much: number): Vector3[] | undefined {
  if (!much || o.parts.length < 2) return;
  const ends = o.parts.map((q) => { const b = new Box3(), c = shapes.get(q.shape)!.corners; for (let i = 0; i < c.length; i += 3) b.expandByPoint(new Vector3(c[i], c[i + 1], c[i + 2])); return b; });
  const all = ends.reduce((a, b) => a.union(b), new Box3()).getCenter(new Vector3()), turn = new Quaternion(...o.turn), size = new Vector3(...o.size), high = dims(o)[2];
  const go = ends.map((b, i) => { const v = b.getCenter(new Vector3()).sub(all).multiply(size); return (v.length() < 0.3 ? new Vector3(0, 0, high * i) : v.applyQuaternion(turn)).multiplyScalar(much * 2); });
  const low = Math.min(...go.map((v) => v.z));
  return go.map((v) => { v.z -= low; return v.applyQuaternion(turn.clone().invert()).divide(size); });
}
function One({ o, plate, seeing, apart, ...look }: { o: Thing; plate: Plate; seeing: Seeing; apart: number } & Look) {
  const go = useMemo(() => apartBy(o, apart), [o, apart]);
  const group = useRef<Group>(null);
  const at = place(o);
  useLayoutEffect(() => { const g = group.current!; g.position.copy(at); g.quaternion.set(...o.turn); g.scale.set(...o.size); });
  return <group ref={group}>{o.parts.map((q, i) => <Piece key={`${i}-${q.shape}`} o={o} part={i} plate={plate} group={group} seeing={seeing} {...look} move={go?.[i]} />)}</group>;
}

function Piece({ o, part, plate, group, seeing, layer, clip, move }: { o: Thing; part: number; plate: Plate; group: RefObject<Group | null>; seeing: Seeing } & Look) {
  const q = o.parts[part], mesh = useRef<Mesh>(null), { invalidate } = useThree();
  const [skin, setSkin] = useState<Skin>();
  useEffect(() => { const s = new Skin(shapes.get(q.shape)!); setSkin(s); return () => s.close(); }, [q.shape]);
  const colors = layer === "paint" ? partColors(plate, q) : MARKED, key = q[layer] ?? null;
  useLayoutEffect(() => {
    if (!skin) return;
    skin.paint(colors);
    seeing.set(`${o.id}-${part}`, { mesh: mesh.current!, group: group.current!, skin, o, part });
    invalidate();
    return () => { seeing.delete(`${o.id}-${part}`); };
  });
  useEffect(() => {
    if (!skin || skin.key === key) return;
    let on = true;
    void paintText(key).then((t) => { if (!on) return; if (t || skin.painter) skin.open(o.size).load(t); skin.key = key; skin.refresh(); invalidate(); }, console.error);
    return () => { on = false; };
  }, [skin, key]);
  const paint = useMemo(() => new MeshStandardMaterial({ vertexColors: true, roughness: 0.68, metalness: 0 }), []);
  const over = useMemo(() => new MeshStandardMaterial({ vertexColors: true, roughness: 0.68, metalness: 0, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2 }), []);
  useEffect(() => { for (const m of [paint, over]) { m.clippingPlanes = clip; m.side = clip ? DoubleSide : FrontSide; m.needsUpdate = true; } invalidate(); }, [clip, paint, over, invalidate]);
  useEffect(() => () => { paint.dispose(); over.dispose(); }, [paint, over]);
  if (!skin) return null;
  return <><mesh ref={mesh} position={move ?? ZERO} geometry={skin.base} material={paint} raycast={acceleratedRaycast} /><mesh position={move ?? ZERO} geometry={skin.over} material={over} raycast={() => null} /></>;
}

/** The box around an object, as short lines at its corners. */
function Edges({ o, color }: { o: Thing; color: string }) {
  const { lo, hi } = box(o), [x, y] = o.at, up = -lo[2], pad = 1;
  const points = useMemo(() => {
    const c = [[lo[0] - pad, hi[0] + pad], [lo[1] - pad, hi[1] + pad], [0, hi[2] - lo[2] + pad]], out: [number, number, number][] = [];
    for (let i = 0; i < 8; i++) {
      const at = [c[0][i & 1], c[1][(i >> 1) & 1], c[2][i >> 2]] as [number, number, number];
      for (let k = 0; k < 3; k++) { const to = [...at] as [number, number, number], other = c[k][at[k] === c[k][0] ? 1 : 0]; to[k] += (other - at[k]) * 0.22; out.push(at, to); }
    }
    return out;
  }, [lo, hi, up]);
  return <Line points={points} segments color={color} lineWidth={2} position={[x, y, 0]} raycast={() => null} />;
}

/** The circle on the plate to turn by. */
function Around({ o }: { o: Thing }) {
  const [a, b] = dims(o), r = Math.hypot(a, b) / 2 + 6;
  const face = new Vector3(1, 0, 0).applyQuaternion(new Quaternion(...o.turn)), way = Math.atan2(face.y, face.x);
  const points = useMemo(() => Array.from({ length: 73 }, (_, i) => [Math.cos((i / 36) * Math.PI) * r, Math.sin((i / 36) * Math.PI) * r, 0.2] as [number, number, number]), [r]);
  return <group position={[o.at[0], o.at[1], 0]}><Line points={points} color="#ff642b" lineWidth={3} raycast={() => null} />
    <mesh name="turner" position={[Math.cos(way) * r, Math.sin(way) * r, 0.5]}><sphereGeometry args={[Math.max(3, r * 0.07), 24, 16]} /><meshBasicMaterial color="#ff642b" /></mesh></group>;
}

function Knife({ o, cut }: { o: Thing; cut: Cut }) {
  const [a, b, c] = dims(o), { lo } = box(o), pad = 6, k = "xyz".indexOf(cut.axis);
  const at = [o.at[0] + lo[0] + a / 2, o.at[1] + lo[1] + b / 2, c / 2];
  at[k] = [o.at[0] + lo[0], o.at[1] + lo[1], 0][k] + cut.at;
  const args: [number, number] = k === 2 ? [a + pad * 2, b + pad * 2] : k === 0 ? [c + pad, b + pad * 2] : [a + pad * 2, c + pad];
  return <mesh position={at as [number, number, number]} rotation={k === 2 ? [0, 0, 0] : k === 0 ? [0, Math.PI / 2, 0] : [Math.PI / 2, 0, 0]} raycast={() => null}>
    <planeGeometry args={args} /><meshBasicMaterial color="#ff642b" transparent opacity={0.35} side={DoubleSide} depthWrite={false} /></mesh>;
}

function useCamera({ look, plate }: StageProps, here: Thing[], loaded: number) {
  const { camera, controls, size, invalidate } = useThree();
  const done = useRef("");
  useEffect(() => {
    const c = controls as unknown as Controls | null, k = `${look.to}${look.n}`;
    if (!c || !size.width || done.current === k || (plate.objects.length > 0 && !here.length)) return;
    const first = done.current === "";
    done.current = k;
    const [w, d] = plate.printer.bed, mid = new Vector3(w / 2, d / 2, 0);
    let r = Math.hypot(w, d) / 2;
    if (look.to !== "plate" && here.length) {
      const lo = new Vector3(Infinity, Infinity, 0), hi = new Vector3(-Infinity, -Infinity, 0);
      for (const o of here) { const b = box(o); lo.min(new Vector3(o.at[0] + b.lo[0], o.at[1] + b.lo[1], 0)); hi.max(new Vector3(o.at[0] + b.hi[0], o.at[1] + b.hi[1], b.hi[2] - b.lo[2])); }
      mid.addVectors(lo, hi).multiplyScalar(0.5);
      r = Math.max(35, lo.distanceTo(hi) / 2);
    }
    const way = look.to === "top" ? new Vector3(0, -0.001, 1) : first || look.to === "plate" ? new Vector3(0.28, -0.8, 0.75) : camera.position.clone().sub(c.target);
    const half = ((camera as PerspectiveCamera).fov * Math.PI) / 360, narrow = Math.min(half, Math.atan(Math.tan(half) * (size.width / size.height)));
    camera.position.copy(way.normalize().multiplyScalar((r * 1.04) / Math.sin(narrow)).add(mid));
    c.target.copy(mid); c.update(); invalidate();
  }, [look, controls, size.width, size.height, here.length, loaded]);           // eslint-disable-line react-hooks/exhaustive-deps
}

/** Fingers and mouse. What starts on a model works on the model; what starts beside it, or has two fingers, moves the view. */
function useHands(props: Hands, seeing: RefObject<Seeing>) {
  const { camera, controls, gl, invalidate, scene } = useThree();
  const { now } = props;         // always the newest choice, even before this has drawn again
  const ring = useRef<Group>(null);
  useEffect(() => {
    const el = props.wrap.current!, orbit = controls as unknown as Controls | null;
    if (!orbit) return;
    const ray = new Raycaster(); ray.firstHitOnly = true;
    type Hit = Intersection & { on: Seen };
    type Work = { move: (e: PointerEvent) => void; end: (keep: boolean) => void };
    let work: Work | null = null, down: { id: number; x: number; y: number; hit: Hit | null } | null = null, frame = 0;
    const fingers = new Set<number>();

    const aim = (x: number, y: number) => { const b = gl.domElement.getBoundingClientRect(); ray.setFromCamera(new Vector2(((x - b.left) / b.width) * 2 - 1, 1 - ((y - b.top) / b.height) * 2), camera); };
    const find = (x: number, y: number): Hit | null => {
      aim(x, y);
      let best: Hit | null = null;
      const top = now.current.inside;
      ray.firstHitOnly = top === null;             // what is cut away can't be touched
      for (const on of seeing.current.values()) { const h = ray.intersectObject(on.mesh, false).find((x) => top === null || x.point.z <= top); if (h && (!best || h.distance < best.distance)) best = { ...h, on }; }
      return best;
    };
    const onPlane = (x: number, y: number, z: number) => { aim(x, y); return ray.ray.intersectPlane(new Plane(UP, -z), new Vector3()); };
    const inside = (h: Hit, p = h.point) => p.clone().sub(h.on.group.position).applyQuaternion(h.on.group.quaternion.clone().invert()).toArray();
    /** Where it was tapped, or the corner right beside that. */
    const corner = (h: Hit, x: number, y: number): V3 => {
      const b = gl.domElement.getBoundingClientRect(), at = h.on.mesh.geometry.getAttribute("position");
      let best = h.point, near = 14;
      for (let k = 0; k < 3; k++) {
        const p = new Vector3().fromBufferAttribute(at, h.faceIndex! * 3 + k).applyMatrix4(h.on.mesh.matrixWorld), s = p.clone().project(camera);
        const far = Math.hypot(((s.x + 1) / 2) * b.width + b.left - x, ((1 - s.y) / 2) * b.height + b.top - y);
        if (far < near) { near = far; best = p; }
      }
      return best.toArray();
    };
    const show = (h: Hit | null) => {
      const g = ring.current, s = now.current;
      if (!g) return;
      const on = !!h && s.tool === "paint" && s.paint.brush === "brush";
      if (on) {
        const n = h.face!.normal.clone().divide(h.on.group.scale).normalize().applyQuaternion(h.on.group.quaternion);
        g.position.copy(h.point).addScaledVector(n, 0.05); g.quaternion.setFromUnitVectors(UP, n); g.scale.setScalar(s.paint.radius);
      }
      if (g.visible || on) { g.visible = on; invalidate(); }
    };

    const painting = (h: Hit, e: PointerEvent): Work => {
      const { paint, plate } = now.current, { layer } = paint, color = layer === "paint" ? paint.color : paint.mark, touched = new Map<Seen, string>(), o = h.on.o;
      const open = (on: Seen) => { const p = on.skin.open(on.o.size); if (!touched.has(on)) touched.set(on, p.save()); return p; };
      const soon = () => { frame ||= requestAnimationFrame(() => { frame = 0; touched.forEach((_, on) => on.skin.refresh()); invalidate(); }); };
      const face = (x: Hit) => x.faceIndex!;
      let last = { x: e.clientX, y: e.clientY };
      const from = Math.round(h.point.z / LAYER) * LAYER;
      const family = [...seeing.current.values()].filter((s) => s.o.id === o.id);
      const layers = (to: number) => {
        const [a, b] = to >= from ? [from - LAYER, to] : [to - LAYER, from];
        for (const on of family) {
          const p = open(on), up = on.group.position.z;
          p.load(touched.get(on)!);
          p.band(new Vector3(0, 0, 1).applyQuaternion(on.group.quaternion.clone().invert()).toArray(), (a < LAYER ? -1 : a) - up, b - up, color);
        }
        el.dispatchEvent(new CustomEvent("layers", { detail: [Math.max(0, a), b] }));
        soon();
      };
      const dab = (x: Hit) => { open(x.on).dab(face(x), inside(x), paint.radius, color, paint.through); soon(); };
      if (paint.brush === "brush") dab(h);
      if (paint.brush === "layers") layers(from);
      if (paint.brush === "fill") { open(h.on).fill(face(h), inside(h), paint.degrees, color); soon(); }
      if (paint.brush === "gaps") { family.forEach((on) => open(on).gaps(paint.gap ?? 4)); soon(); }
      if (paint.brush === "part" && layer !== "paint") { open(h.on).all(color); soon(); }
      return {
        move: (m) => {
          if (paint.brush === "layers") {
            const across = new Vector3().subVectors(camera.position, h.point).setZ(0).normalize();
            aim(m.clientX, m.clientY);
            const at = ray.ray.intersectPlane(new Plane().setFromNormalAndCoplanarPoint(across, h.point), new Vector3());
            if (at) layers(Math.round(Math.min(Math.max(at.z, 0), dims(o)[2]) / LAYER) * LAYER);
          }
          if (paint.brush !== "brush") return;
          for (const q of m.getCoalescedEvents?.().length ? m.getCoalescedEvents() : [m]) {
            const far = Math.hypot(q.clientX - last.x, q.clientY - last.y), n = Math.min(60, Math.ceil(far / 5));
            for (let i = 1; i <= n; i++) { const x = find(last.x + ((q.clientX - last.x) * i) / n, last.y + ((q.clientY - last.y) * i) / n); if (x) dab(x); if (i === n) show(x); }
            last = { x: q.clientX, y: q.clientY };
          }
        },
        end: (keep) => {
          el.dispatchEvent(new CustomEvent("layers"));
          if (!keep) { touched.forEach((was, on) => { on.skin.painter!.load(was); on.skin.refresh(); }); invalidate(); return; }
          if (paint.brush === "part" && layer === "paint") {
            if (paint.color) now.current.edit((x) => (x.id === o.id ? { ...x, parts: x.parts.map((q, i) => (i === h.on.part ? { ...q, color: paint.color, paint: null } : q)) } : x));
            else now.current.edit((x) => (x.id === o.id ? { ...x, parts: x.parts.map((q, i) => (i === h.on.part ? { ...q, paint: null } : q)) } : x));
            return;
          }
          const made = new Map<string, string | null>();
          touched.forEach((was, on) => { const t = on.skin.painter!.save(); if (t !== was) made.set(`${on.o.id}-${on.part}`, on.skin.key = newPaint(t)); });
          if (made.size && plate) now.current.edit((x) => (x.id === o.id || [...made.keys()].some((k) => k.startsWith(`${x.id}-`)) ? { ...x, parts: x.parts.map((q, i) => (made.has(`${x.id}-${i}`) ? { ...q, [layer]: made.get(`${x.id}-${i}`)! } : q)) } : x));
        },
      };
    };

    const moving = (h: Hit, e: PointerEvent): Work => {
      const g = h.on.group, z = h.point.z, from = onPlane(e.clientX, e.clientY, z), was = g.position.clone();
      let at: [number, number] | null = null;
      // all that are picked move with it
      const { picks } = now.current, rest = new Map<Group, { id: string; was: Vector3 }>();
      if (picks.includes(h.on.o.id)) for (const s of seeing.current.values()) if (s.group !== g && !s.o.locked && picks.includes(s.o.id)) rest.set(s.group, { id: s.o.id, was: s.group.position.clone() });
      const shift = (x: number, y: number) => rest.forEach((r, o) => o.position.set(r.was.x + x, r.was.y + y, r.was.z));
      return {
        move: (m) => {
          const to = onPlane(m.clientX, m.clientY, z);
          if (!from || !to) return;
          at = [Math.round((was.x + to.x - from.x) * 2) / 2, Math.round((was.y + to.y - from.y) * 2) / 2];
          g.position.set(at[0], at[1], was.z); shift(at[0] - was.x, at[1] - was.y); invalidate();
        },
        end: (keep) => { const ids = new Set([...rest.values()].map((r) => r.id));
          if (keep && at) now.current.edit((x) => (x.id === h.on.o.id ? { ...x, at: at! } : ids.has(x.id) ? { ...x, at: [x.at[0] + at![0] - was.x, x.at[1] + at![1] - was.y] } : x)); else { g.position.copy(was); shift(0, 0); invalidate(); } },
      };
    };

    const turning = (on: Seen, z: number, e: PointerEvent): Work => {
      const g = on.group, was = g.quaternion.clone(), mid = g.position.clone();
      const angle = (m: PointerEvent) => { const p = onPlane(m.clientX, m.clientY, z); return p ? Math.atan2(p.y - mid.y, p.x - mid.x) : null; };
      const from = angle(e);
      let to: Quaternion | null = null;
      return {
        move: (m) => {
          const a = angle(m);
          if (a === null || from === null) return;
          let deg = ((a - from) * 180) / Math.PI;
          deg = Math.abs(deg - Math.round(deg / 45) * 45) < 4 ? Math.round(deg / 45) * 45 : Math.round(deg);
          to = new Quaternion().setFromAxisAngle(UP, (deg * Math.PI) / 180).multiply(was);
          g.quaternion.copy(to); invalidate();
        },
        end: (keep) => { if (keep && to) { const q = to.normalize().toArray() as Thing["turn"]; now.current.edit((x) => (x.id === on.o.id ? { ...x, turn: q } : x)); } else { g.quaternion.copy(was); invalidate(); } },
      };
    };

    const laying = (h: Hit) => {
      const n = h.face!.normal.clone().divide(h.on.group.scale).normalize().applyQuaternion(h.on.group.quaternion);
      const q = new Quaternion().setFromUnitVectors(n, new Vector3(0, 0, -1)).multiply(h.on.group.quaternion).normalize().toArray() as Thing["turn"];
      now.current.edit((x) => (x.id === h.on.o.id ? { ...x, turn: q } : x));
    };

    const stop = (keep: boolean) => { const w = work; work = null; orbit.enableRotate = true; w?.end(keep); };
    const press = (e: PointerEvent) => {
      if (e.target !== gl.domElement) return;
      fingers.add(e.pointerId);
      if (fingers.size > 1) { if (work) stop(false); down = null; show(null); return; }        // two fingers: zoom and pan
      if (e.pointerType === "mouse" && e.button !== 0 || e.ctrlKey || e.metaKey) return;
      const { tool, picks, ruler } = now.current, hit = find(e.clientX, e.clientY);
      down = { id: e.pointerId, x: e.clientX, y: e.clientY, hit };
      const knob = tool === "turn" && scene.getObjectByName("turner"), on = [...seeing.current.values()].find((s) => picks.length === 1 && s.o.id === picks[0]);
      if (ruler) return;
      if (knob && on && ray.intersectObject(knob, false).length) work = turning(on, 0.5, e);
      else if (hit && tool === "paint") work = painting(hit, e);
      else if (hit && !hit.on.o.locked && (tool === "move" || tool === "size")) work = moving(hit, e);
      else if (hit && tool === "turn") work = turning(hit.on, hit.point.z, e);
      if (work) { orbit.enableRotate = false; gl.domElement.setPointerCapture(e.pointerId); }
    };
    const move = (e: PointerEvent) => {
      if (work && down?.id === e.pointerId) { if (now.current.tool === "paint" || Math.hypot(e.clientX - down.x, e.clientY - down.y) > 4) work.move(e); }
      else if (e.pointerType === "mouse" && !e.buttons && now.current.tool === "paint") show(find(e.clientX, e.clientY));
    };
    const lift = (e: PointerEvent) => {
      fingers.delete(e.pointerId);
      if (down?.id !== e.pointerId) return;
      const tap = Math.hypot(e.clientX - down.x, e.clientY - down.y) < 6, { hit } = down, { tool } = now.current;
      down = null;
      if (work) stop(e.type === "pointerup");
      if (e.pointerType !== "mouse") show(null);
      if (e.type !== "pointerup") return;
      if (now.current.ruler) { if (hit && tap) now.current.measure(corner(hit, e.clientX, e.clientY)); return; }
      if (hit && (tap || tool !== "cut" && !now.current.picks.includes(hit.on.o.id))) now.current.pick(hit.on.o.id, e.shiftKey);
      if (!hit && tap && tool !== "paint" && tool !== "cut") {
        const t = scene.getObjectByName("tower");
        if (t && ray.intersectObject(t, false).length) now.current.ask();
        now.current.pick(null);
      }
      if (hit && tap && tool === "lay") laying(hit);
    };
    const leave = () => show(null);
    el.addEventListener("pointerdown", press, true); el.addEventListener("pointermove", move, true); el.addEventListener("pointerup", lift, true); el.addEventListener("pointercancel", lift, true); el.addEventListener("pointerleave", leave);
    return () => { if (work) stop(false); cancelAnimationFrame(frame); el.removeEventListener("pointerdown", press, true); el.removeEventListener("pointermove", move, true); el.removeEventListener("pointerup", lift, true); el.removeEventListener("pointercancel", lift, true); el.removeEventListener("pointerleave", leave); };
  }, [controls, camera, gl, invalidate, scene]);         // eslint-disable-line react-hooks/exhaustive-deps
  return ring;
}
