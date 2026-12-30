import { Grid, OrbitControls } from "@react-three/drei";
import { Canvas, useLoader, useThree } from "@react-three/fiber";
import { Component, Suspense, useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, type ReactNode } from "react";
import { Box3, Group, Mesh, MeshStandardMaterial, PerspectiveCamera, Plane, Raycaster, Sphere, Vector2, Vector3, type Object3D } from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { ThreeMFLoader } from "three/addons/loaders/3MFLoader.js";
import { STLLoader } from "three/addons/loaders/STLLoader.js";

// Z is up and the plate is z=0, the same frame the models are made in.
function Stl({ url, color }: { url: string; color: string }) {
  const raw = useLoader(STLLoader, url);
  const geo = useMemo(() => {
    const g = raw.clone();
    g.computeVertexNormals();
    g.computeBoundingBox();
    const b = g.boundingBox!;
    return g.translate(-(b.min.x + b.max.x) / 2, -(b.min.y + b.max.y) / 2, -b.min.z);
  }, [raw]);
  return <mesh geometry={geo} castShadow receiveShadow><meshStandardMaterial color={color} roughness={0.62} metalness={0.02} /></mesh>;
}

function ThreeMf({ url, color }: { url: string; color: string }) {
  const raw = useLoader(ThreeMFLoader, url);
  const copy = useMemo(() => {
    const g = raw.clone();
    const paint = new MeshStandardMaterial({ color, roughness: 0.62, metalness: 0.02 });
    g.traverse((o) => { if (o instanceof Mesh) { o.material = paint; o.castShadow = o.receiveShadow = true; } });
    const b = new Box3().setFromObject(g);
    g.position.set(-(b.min.x + b.max.x) / 2, -(b.min.y + b.max.y) / 2, -b.min.z);
    return g;
  }, [raw, color]);
  return <primitive object={copy} />;
}

type Move = (part: string, dx: number, dy: number) => void;

/** Drag a named part over its own flat face. It moves at once; `onMove` hears how far when it is let go. */
function useDrag(copy: Group, parts: string, onMove?: Move) {
  const { gl, camera, invalidate } = useThree();
  const tell = useRef(onMove);
  tell.current = onMove;
  useEffect(() => {
    if (!parts) return;
    const el = gl.domElement, ray = new Raycaster(), names = parts.split(" ");
    const found: { part: string; o: Object3D; box: Box3 }[] = [];
    copy.updateWorldMatrix(true, true);
    copy.traverse((o) => { const part = names.find((n) => new RegExp(`^\\d+_${n}$`).test(o.name)); if (part) found.push({ part, o, box: new Box3().setFromObject(o) }); });
    let on: { part: string; o: Object3D; z: number; from: Vector3; home: Vector3; id: number; by: Vector3 } | null = null;
    const at = (e: PointerEvent, z: number) => {
      const r = el.getBoundingClientRect();
      ray.setFromCamera(new Vector2(((e.clientX - r.left) / r.width) * 2 - 1, 1 - ((e.clientY - r.top) / r.height) * 2), camera);
      return ray.ray.intersectPlane(new Plane(new Vector3(0, 0, 1), -z), new Vector3());
    };
    const under = (e: PointerEvent) => {                       // the whole box counts, so a fingertip needn't hit a thin letter
      for (const f of found) {
        const p = at(e, f.box.max.z), room = e.pointerType === "touch" ? 6 : 2;
        if (camera.position.z > f.box.max.z && p && p.x > f.box.min.x - room && p.x < f.box.max.x + room && p.y > f.box.min.y - room && p.y < f.box.max.y + room) return { ...f, p };
      }
    };
    const down = (e: PointerEvent) => {
      if (on || !e.isPrimary || e.button) return;
      const f = under(e);
      if (!f) return;
      on = { part: f.part, o: f.o, z: f.box.max.z, from: f.p, home: f.o.position.clone(), id: e.pointerId, by: new Vector3() };
      el.setPointerCapture(e.pointerId);
      el.style.cursor = "grabbing";
      e.stopImmediatePropagation();
    };
    const move = (e: PointerEvent) => {
      if (!on) { if (e.pointerType === "mouse" && !e.buttons) el.style.cursor = under(e) ? "grab" : ""; return; }
      e.stopImmediatePropagation();
      const p = e.pointerId === on.id && at(e, on.z), holder = on.o.parent;
      if (!p || !holder) return;
      on.by = p.sub(on.from);
      on.o.position.copy(on.home).add(holder.worldToLocal(on.by.clone()).sub(holder.worldToLocal(new Vector3())));
      invalidate();
    };
    const up = (e: PointerEvent) => {
      if (!on || e.pointerId !== on.id) return;
      const { part, by, o, home } = on;
      on = null;
      el.style.cursor = "";
      e.stopImmediatePropagation();
      if (e.type === "pointerup" && by.length() > 0.5) tell.current?.(part, by.x, by.y); else { o.position.copy(home); invalidate(); }
    };
    const all = [["pointerdown", down], ["pointermove", move], ["pointerup", up], ["pointercancel", up]] as const;
    for (const [k, f] of all) el.addEventListener(k, f, true);
    return () => { for (const [k, f] of all) el.removeEventListener(k, f, true); el.style.cursor = ""; };
  }, [copy, parts, gl, camera, invalidate]);
}

function Glb({ url, parts, onMove }: { url: string; parts: string; onMove?: Move }) {
  const { scene } = useLoader(GLTFLoader, url);
  const copy = useMemo(() => scene.clone(), [scene]);
  useDrag(copy, parts, onMove);
  return <group rotation={[Math.PI / 2, 0, 0]}><primitive object={copy} /></group>;   // glTF files are Y-up
}

/** Move the camera so all of the model shows, whatever its size or the shape of the frame. A model that changes in place
    keeps the angle someone turned it to, and the camera moves only when the size is very different. */
export function Fit({ of, children }: { of: string; children: ReactNode }) {
  const ref = useRef<Group>(null);
  const last = useRef<{ r: number; w: number; h: number; c: unknown } | null>(null);
  const { camera, controls, size, invalidate } = useThree();
  useLayoutEffect(() => {
    const box = new Box3().setFromObject(ref.current!), s = box.getBoundingSphere(new Sphere());
    if (!(s.radius > 0) || !(camera instanceof PerspectiveCamera)) return;
    const was = last.current, same = was?.w === size.width && was.h === size.height && was.c === controls;
    if (was && same && s.radius / was.r > 0.8 && s.radius / was.r < 1.12) { invalidate(); return; }
    const c = controls as unknown as { target: Vector3; update: () => void } | null;
    const way = was?.c && c ? camera.position.clone().sub(c.target) : new Vector3(0.5, -0.75, 0.5);
    last.current = { r: s.radius, w: size.width, h: size.height, c: controls };
    way.normalize();
    const tall = Math.tan((camera.fov * Math.PI) / 360), wide = (tall * size.width) / size.height;
    const right = new Vector3().crossVectors(camera.up, way).normalize(), up = new Vector3().crossVectors(way, right);
    let far = s.radius;                                      // the nearest spot from which all eight corners show
    for (let i = 0; i < 8; i++) {
      const p = new Vector3(i & 1 ? box.max.x : box.min.x, i & 2 ? box.max.y : box.min.y, i & 4 ? box.max.z : box.min.z).sub(s.center);
      far = Math.max(far, p.dot(way) + Math.max(Math.abs(p.dot(right)) / wide, Math.abs(p.dot(up)) / tall));
    }
    camera.position.copy(way.multiplyScalar(far * 1.12).add(s.center));
    camera.lookAt(s.center);
    c?.target.copy(s.center); c?.update();
    invalidate();
  }, [of, camera, controls, size.width, size.height, invalidate]);
  return <group ref={ref}>{children}</group>;
}

/** The model on screen stays until the next one has loaded, so changing a size doesn't blink. */
function Model({ url, kind, color, parts, onMove }: { url: string; kind: "stl" | "glb" | "3mf"; color: string; parts: string; onMove?: Move }) {
  const shown = useDeferredValue(url);
  useEffect(() => () => useLoader.clear(kind === "glb" ? GLTFLoader : kind === "3mf" ? ThreeMFLoader : STLLoader, shown), [shown, kind]);
  return <Fit of={shown}>{kind === "glb" ? <Glb url={shown} parts={parts} onMove={onMove} /> : kind === "3mf" ? <ThreeMf url={shown} color={color} /> : <Stl url={shown} color={color} />}</Fit>;
}

class Guard extends Component<{ url: string; children: ReactNode; fallback: ReactNode }, { bad: boolean }> {
  state = { bad: false };
  static getDerivedStateFromError() { return { bad: true }; }
  componentDidUpdate(was: { url: string }) { if (this.state.bad && was.url !== this.props.url) this.setState({ bad: false }); }
  render() { return this.state.bad ? this.props.fallback : this.props.children; }
}

/** Turn a model with a finger or the mouse. `parts` are the ones that can be dragged about. `url` is an .stl, unless `kind` or `glb` says otherwise. */
export default function Viewer({ url, glb, kind = glb ? "glb" : "stl", color = "#ff6b35", bed = 256, parts = [], onMove }: { url: string; glb?: boolean; kind?: "stl" | "glb" | "3mf"; color?: string; bed?: number; parts?: string[]; onMove?: Move }) {
  return (
    <Guard url={url} fallback={<p className="viewer-note">This model can't be shown in 3D on this device.</p>}>
      <div className="viewer" role="img" aria-label="3D model. Drag to turn it.">
        <Canvas shadows dpr={[1, 2]} frameloop="demand" camera={{ position: [bed * 0.5, -bed * 0.75, bed * 0.5], up: [0, 0, 1], fov: 36, near: 1, far: bed * 14 }}>
          <hemisphereLight intensity={1.1} color="#ffffff" groundColor="#6b7078" />
          <directionalLight position={[bed * 0.6, -bed * 0.8, bed * 1.3]} intensity={2.1} castShadow shadow-mapSize={[1024, 1024]} />
          <directionalLight position={[-bed, bed * 0.4, bed * 0.6]} intensity={0.6} />
          <Suspense fallback={null}><Model key={kind} url={url} kind={kind} color={color} parts={[...new Set(parts)].join(" ")} onMove={onMove} /></Suspense>
          <Grid args={[bed, bed]} position={[0, 0, -0.05]} rotation={[Math.PI / 2, 0, 0]} cellSize={10} sectionSize={50} cellThickness={0.6}
            sectionThickness={1} cellColor="#8b919b" sectionColor="#737985" fadeDistance={bed * 5} />
          <OrbitControls makeDefault enableDamping minDistance={5} />
        </Canvas>
      </div>
    </Guard>
  );
}
