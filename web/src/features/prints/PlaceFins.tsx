import { ArrowCounterClockwise, ArrowDown, Cube } from "@phosphor-icons/react";
import { Grid, OrbitControls } from "@react-three/drei";
import { Canvas, useLoader, useThree, type ThreeEvent } from "@react-three/fiber";
import { Suspense, useEffect, useMemo, useState } from "react";
import { BufferAttribute, BufferGeometry, Color, type Vector3 } from "three";
import { STLLoader } from "three/addons/loaders/STLLoader.js";
import { z } from "zod";
import { call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { work } from "../../lib/work";
import type { Job } from "../../lib/schemas";
import { Button, ErrorNote, Sheet, Switch } from "../../ui";
import { Fit } from "../../ui/Viewer";

type Point = [number, number, number];
type Line = [Point, Point];
type Own = { line: Line; triangles: number[] };
const Tried = z.object({ fins: z.array(z.object({ triangles: z.array(z.number()).optional(), reason: z.string().optional() })) });
const FLAT = -0.64;                       // facing down more than this needs a fin

/** Stand snap-off fins by tapping two points under the part. */
export default function PlaceFins({ job: j, onClose, done }: { job: Job; onClose: () => void; done: () => void }) {
  const key = `fins:${j.job} ${j.made}`, [was] = useState(() => work.read<{ own: Own[]; auto: boolean }>(key));      // placed when the app was closed
  const [own, setOwn] = useState<Own[]>(was?.own ?? []);
  const [from, setFrom] = useState<Point>();
  const [note, setNote] = useState<string>();
  const [auto, setAuto] = useState(was?.auto ?? j.asked?.fins ?? true);
  const [ready, setReady] = useState(!!was), shut = () => { work.drop(key); onClose(); };
  useEffect(() => { if (ready) work.save(key, { own, auto }); }, [key, ready, own, auto]);
  const [below, setBelow] = useState(true);
  const [hangs, setHangs] = useState(true);
  const attempt = (lines: Line[]) => call(Tried, "/api/fins/try", { job: j.job, lines });
  const load = useAction(async () => {
    const lines = (j.asked?.own_fins ?? []) as Line[];
    if (!lines.length) return setReady(true);
    const { fins } = await attempt(lines);
    setReady(true);
    setOwn(fins.flatMap((f, i) => (f.triangles ? [{ line: lines[i], triangles: f.triangles }] : [])));
  });
  useEffect(() => { if (!was) void load.run(); }, []);       // eslint-disable-line react-hooks/exhaustive-deps
  const add = useAction(async (line: Line) => {
    const { fins: [f] } = await attempt([line]);
    if (f.triangles) { setOwn((o) => [...o, { line, triangles: f.triangles! }]); setNote(undefined); }
    else setNote(`No fin fits there: ${f.reason}.`);
  });
  const save = useAction(async () => { await call(z.object({ job: z.string() }), "/api/fins/place", { job: j.job, lines: own.map((o) => o.line), automatic: auto }); done(); shut(); });
  const tap = (p: Vector3, down: boolean) => {
    if (add.busy || save.busy) return;
    if (!down) return setNote("Tap a colored area. Those hang in the air and need holding up.");
    const at = p.toArray().map((n) => Math.round(n * 100) / 100) as Point;
    if (!from) { setFrom(at); setNote(undefined); return; }
    setFrom(undefined);
    void add.run([from, at]);
  };
  const files = `/files/${j.job}`;
  return (
    <Sheet wide title="Place fins" onClose={shut} foot={<Button kind="main" busy={save.busy} disabled={add.busy || load.busy} onClick={() => void save.run()}>{save.busy ? "Getting it ready" : "Use these fins"}</Button>}>
      <p role="status">{add.busy ? "Trying it" : note ?? (from ? "Now tap where the fin should end." : own.length ? `${own.length} placed. Tap a fin to remove it.` : hangs ? "Tap where a fin should start, on a colored area." : "Nothing on this part hangs in the air, so it needs no fins.")}</p>
      <div className="place-view">
        <Canvas dpr={[1, 2]} frameloop="demand" camera={{ position: [100, -150, 100], up: [0, 0, 1], fov: 36, near: 1, far: 4000 }}>
          <hemisphereLight intensity={1.6} color="#ffffff" groundColor="#c8ccd4" />
          <directionalLight position={[150, -200, 330]} intensity={1.4} />
          <directionalLight position={[-150, 100, -300]} intensity={1.1} />
          <Suspense fallback={null}>
            <Fit of={j.job}><Part url={`${files}/part.stl?view=${j.made}`} tap={tap} seen={setHangs} /></Fit>
            {auto && j.fins?.file && <Auto url={`${files}/fins.stl?view=${j.made}`} />}
            <Look below={below} />
          </Suspense>
          {own.map((o) => <Wall key={JSON.stringify(o.line)} triangles={o.triangles} remove={() => { if (!from) setOwn((all) => all.filter((x) => x !== o)); }} />)}
          {from && <Dot at={from} />}
          <Grid args={[320, 320]} position={[0, 0, -0.05]} rotation={[Math.PI / 2, 0, 0]} cellSize={10} sectionSize={50} cellThickness={0.5} sectionThickness={0.8} cellColor="#8b919b" sectionColor="#737985" fadeDistance={1500} />
          <OrbitControls makeDefault enableDamping minDistance={5} />
        </Canvas>
      </div>
      <div className="row">
        <Button icon={below ? <Cube size={20} aria-hidden /> : <ArrowDown size={20} aria-hidden />} onClick={() => setBelow(!below)}>{below ? "Look from above" : "Look from below"}</Button>
        <Button icon={<ArrowCounterClockwise size={20} aria-hidden />} disabled={!from && !own.length} onClick={() => (from ? setFrom(undefined) : setOwn(own.slice(0, -1)))}>Undo</Button>
      </div>
      <Switch label="Automatic fins too" checked={auto} onChange={setAuto} />
      <ErrorNote>{load.error ?? add.error ?? save.error}</ErrorNote>
    </Sheet>
  );
}

/** The part as it lies on the plate, with everything that hangs in the air colored. */
function Part({ url, tap, seen }: { url: string; seen: (hangs: boolean) => void; tap: (p: Vector3, down: boolean) => void }) {
  const raw = useLoader(STLLoader, url);
  const [geo, any] = useMemo(() => {
    let any = false;
    const g = raw.clone();
    g.computeVertexNormals();
    const at = g.getAttribute("position"), n = g.getAttribute("normal"), paint = new Float32Array(at.count * 3);
    const calm = new Color("#aab0ba"), hangs = new Color("#ff642b");
    for (let i = 0; i < at.count; i += 3) {
      const up = n.getZ(i) < FLAT && Math.max(at.getZ(i), at.getZ(i + 1), at.getZ(i + 2)) > 0.6, c = up ? hangs : calm;
      any ||= up;
      for (let k = 0; k < 3; k++) c.toArray(paint, (i + k) * 3);
    }
    return [g.setAttribute("color", new BufferAttribute(paint, 3)), any] as const;
  }, [raw]);
  useEffect(() => seen(any), [any, seen]);
  const hit = (e: ThreeEvent<MouseEvent>) => { if (e.delta > 6) return; e.stopPropagation(); tap(e.point, (e.face?.normal.z ?? 0) < FLAT && e.point.z > 0.3); };
  return <mesh geometry={geo} onClick={hit}><meshStandardMaterial vertexColors roughness={0.7} metalness={0} /></mesh>;
}

function Auto({ url }: { url: string }) {
  const geo = useLoader(STLLoader, url);
  return <mesh geometry={geo} raycast={() => null}><meshStandardMaterial color="#8b919b" transparent opacity={0.45} depthWrite={false} /></mesh>;
}

function Wall({ triangles, remove }: { triangles: number[]; remove: () => void }) {
  const geo = useMemo(() => { const g = new BufferGeometry(); g.setAttribute("position", new BufferAttribute(new Float32Array(triangles), 3)); g.computeVertexNormals(); return g; }, [triangles]);
  useEffect(() => () => geo.dispose(), [geo]);
  return <mesh geometry={geo} onClick={(e) => { if (e.delta > 6) return; e.stopPropagation(); remove(); }}><meshStandardMaterial color="#2f9e6e" roughness={0.6} side={2} /></mesh>;
}

function Dot({ at }: { at: Point }) {
  return <mesh position={at} raycast={() => null}><sphereGeometry args={[0.9, 20, 14]} /><meshBasicMaterial color="#2f9e6e" depthTest={false} /></mesh>;
}

function Look({ below }: { below: boolean }) {
  const { camera, controls, invalidate } = useThree();
  useEffect(() => {
    const c = controls as unknown as { target: Vector3; update: () => void } | null;
    if (!c) return;
    const way = camera.position.clone().sub(c.target);
    way.z = Math.abs(way.z) * (below ? -1 : 1);
    camera.position.copy(c.target).add(way);
    c.update(); invalidate();
  }, [below, camera, controls, invalidate]);
  return null;
}
