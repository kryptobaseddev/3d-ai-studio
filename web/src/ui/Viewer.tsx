import { Grid, OrbitControls } from "@react-three/drei";
import { Canvas, useLoader, useThree } from "@react-three/fiber";
import { Component, Suspense, useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, type ReactNode } from "react";
import { Box3, Group, Mesh, MeshStandardMaterial, PerspectiveCamera, Sphere, Vector3 } from "three";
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

function Glb({ url }: { url: string }) {
  const { scene } = useLoader(GLTFLoader, url);
  const copy = useMemo(() => scene.clone(), [scene]);
  return <group rotation={[Math.PI / 2, 0, 0]}><primitive object={copy} /></group>;   // glTF files are Y-up
}

/** Move the camera so all of the model shows, whatever its size or the shape of the frame. A model that changes in place
    keeps the angle someone turned it to, and the camera moves only when the size is very different. */
export function Fit({ of, children }: { of: string; children: ReactNode }) {
  const ref = useRef<Group>(null);
  const last = useRef<{ r: number; w: number; h: number } | null>(null);
  const { camera, controls, size, invalidate } = useThree();
  useLayoutEffect(() => {
    const s = new Box3().setFromObject(ref.current!).getBoundingSphere(new Sphere());
    if (!(s.radius > 0) || !(camera instanceof PerspectiveCamera)) return;
    const was = last.current, same = was?.w === size.width && was.h === size.height;
    if (was && same && s.radius / was.r > 0.6 && s.radius / was.r < 1.12) { invalidate(); return; }
    const c = controls as unknown as { target: Vector3; update: () => void } | null;
    const way = was && c ? camera.position.clone().sub(c.target) : new Vector3(0.5, -0.75, 0.5);
    last.current = { r: s.radius, w: size.width, h: size.height };
    const half = (camera.fov * Math.PI) / 360;
    const narrow = Math.min(half, Math.atan(Math.tan(half) * (size.width / size.height)));
    camera.position.copy(way.normalize().multiplyScalar((s.radius * 1.05) / Math.sin(narrow)).add(s.center));
    camera.lookAt(s.center);
    c?.target.copy(s.center); c?.update();
    invalidate();
  }, [of, camera, controls, size.width, size.height, invalidate]);
  return <group ref={ref}>{children}</group>;
}

/** The model on screen stays until the next one has loaded, so changing a size doesn't blink. */
function Model({ url, kind, color }: { url: string; kind: "stl" | "glb" | "3mf"; color: string }) {
  const shown = useDeferredValue(url);
  useEffect(() => () => useLoader.clear(kind === "glb" ? GLTFLoader : kind === "3mf" ? ThreeMFLoader : STLLoader, shown), [shown, kind]);
  return <Fit of={shown}>{kind === "glb" ? <Glb url={shown} /> : kind === "3mf" ? <ThreeMf url={shown} color={color} /> : <Stl url={shown} color={color} />}</Fit>;
}

class Guard extends Component<{ url: string; children: ReactNode; fallback: ReactNode }, { bad: boolean }> {
  state = { bad: false };
  static getDerivedStateFromError() { return { bad: true }; }
  componentDidUpdate(was: { url: string }) { if (this.state.bad && was.url !== this.props.url) this.setState({ bad: false }); }
  render() { return this.state.bad ? this.props.fallback : this.props.children; }
}

/** Turn a model with a finger or the mouse. `url` is an .stl, unless `kind` or `glb` says otherwise. */
export default function Viewer({ url, glb, kind = glb ? "glb" : "stl", color = "#ff6b35", bed = 256 }: { url: string; glb?: boolean; kind?: "stl" | "glb" | "3mf"; color?: string; bed?: number }) {
  return (
    <Guard url={url} fallback={<p className="viewer-note">This model can't be shown in 3D on this device.</p>}>
      <div className="viewer" role="img" aria-label="3D model. Drag to turn it.">
        <Canvas shadows dpr={[1, 2]} frameloop="demand" camera={{ position: [bed * 0.5, -bed * 0.75, bed * 0.5], up: [0, 0, 1], fov: 36, near: 1, far: bed * 14 }}>
          <hemisphereLight intensity={1.1} color="#ffffff" groundColor="#6b7078" />
          <directionalLight position={[bed * 0.6, -bed * 0.8, bed * 1.3]} intensity={2.1} castShadow shadow-mapSize={[1024, 1024]} />
          <directionalLight position={[-bed, bed * 0.4, bed * 0.6]} intensity={0.6} />
          <Suspense fallback={null}><Model key={kind} url={url} kind={kind} color={color} /></Suspense>
          <Grid args={[bed, bed]} position={[0, 0, -0.05]} rotation={[Math.PI / 2, 0, 0]} cellSize={10} sectionSize={50} cellThickness={0.6}
            sectionThickness={1} cellColor="#8b919b" sectionColor="#737985" fadeDistance={bed * 5} />
          <OrbitControls makeDefault enableDamping minDistance={5} />
        </Canvas>
      </div>
    </Guard>
  );
}
