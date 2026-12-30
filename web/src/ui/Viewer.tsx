import { Grid, OrbitControls } from "@react-three/drei";
import { Canvas, useLoader, useThree } from "@react-three/fiber";
import { Component, Suspense, useLayoutEffect, useMemo, useRef, type ReactNode } from "react";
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

/** Move the camera so all of the model shows, whatever its size or the shape of the frame. */
function Fit({ children }: { children: ReactNode }) {
  const ref = useRef<Group>(null);
  const { camera, controls, size, invalidate } = useThree();
  useLayoutEffect(() => {
    const s = new Box3().setFromObject(ref.current!).getBoundingSphere(new Sphere());
    if (!(s.radius > 0) || !(camera instanceof PerspectiveCamera)) return;
    const half = (camera.fov * Math.PI) / 360;
    const narrow = Math.min(half, Math.atan(Math.tan(half) * (size.width / size.height)));
    camera.position.copy(new Vector3(0.5, -0.75, 0.5).normalize().multiplyScalar((s.radius * 1.05) / Math.sin(narrow)).add(s.center));
    camera.lookAt(s.center);
    const c = controls as unknown as { target: Vector3; update: () => void } | null;
    c?.target.copy(s.center); c?.update();
    invalidate();
  }, [camera, controls, size.width, size.height, invalidate]);
  return <group ref={ref}>{children}</group>;
}

class Guard extends Component<{ children: ReactNode; fallback: ReactNode }, { bad: boolean }> {
  state = { bad: false };
  static getDerivedStateFromError() { return { bad: true }; }
  render() { return this.state.bad ? this.props.fallback : this.props.children; }
}

/** Turn a model with a finger or the mouse. `url` is an .stl, unless `kind` or `glb` says otherwise. */
export default function Viewer({ url, glb, kind = glb ? "glb" : "stl", color = "#ff6b35", bed = 256 }: { url: string; glb?: boolean; kind?: "stl" | "glb" | "3mf"; color?: string; bed?: number }) {
  return (
    <Guard key={url} fallback={<p className="viewer-note">This model can't be shown in 3D on this device.</p>}>
      <div className="viewer" role="img" aria-label="3D model. Drag to turn it.">
        <Canvas shadows dpr={[1, 2]} frameloop="demand" camera={{ position: [bed * 0.5, -bed * 0.75, bed * 0.5], up: [0, 0, 1], fov: 36, near: 1, far: bed * 14 }}>
          <hemisphereLight intensity={1.1} color="#ffffff" groundColor="#6b7078" />
          <directionalLight position={[bed * 0.6, -bed * 0.8, bed * 1.3]} intensity={2.1} castShadow shadow-mapSize={[1024, 1024]} />
          <directionalLight position={[-bed, bed * 0.4, bed * 0.6]} intensity={0.6} />
          <Suspense fallback={null}><Fit>{kind === "glb" ? <Glb url={url} /> : kind === "3mf" ? <ThreeMf url={url} color={color} /> : <Stl url={url} color={color} />}</Fit></Suspense>
          <Grid args={[bed, bed]} position={[0, 0, -0.05]} rotation={[Math.PI / 2, 0, 0]} cellSize={10} sectionSize={50} cellThickness={0.6}
            sectionThickness={1} cellColor="#8b919b" sectionColor="#737985" fadeDistance={bed * 5} />
          <OrbitControls makeDefault enableDamping minDistance={5} />
        </Canvas>
      </div>
    </Guard>
  );
}
