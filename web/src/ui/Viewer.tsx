import { Bounds, Grid, OrbitControls } from "@react-three/drei";
import { Canvas, useLoader } from "@react-three/fiber";
import { Component, Suspense, useMemo, type ReactNode } from "react";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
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

function Glb({ url }: { url: string }) {
  const { scene } = useLoader(GLTFLoader, url);
  const copy = useMemo(() => scene.clone(), [scene]);
  return <primitive object={copy} />;
}

class Guard extends Component<{ children: ReactNode; fallback: ReactNode }, { bad: boolean }> {
  state = { bad: false };
  static getDerivedStateFromError() { return { bad: true }; }
  render() { return this.state.bad ? this.props.fallback : this.props.children; }
}

/** Turn a model with a finger or the mouse. `url` is an .stl, or a .glb when `glb` is set. */
export default function Viewer({ url, glb, color = "#ff6b35", bed = 256 }: { url: string; glb?: boolean; color?: string; bed?: number }) {
  return (
    <Guard key={url} fallback={<p className="viewer-note">This model can't be shown in 3D on this device.</p>}>
      <div className="viewer" role="img" aria-label="3D model. Drag to turn it.">
        <Canvas shadows dpr={[1, 2]} frameloop="demand" camera={{ position: [bed * 0.5, -bed * 0.75, bed * 0.5], up: [0, 0, 1], fov: 36, near: 1, far: bed * 14 }}>
          <hemisphereLight intensity={1.1} color="#ffffff" groundColor="#6b7078" />
          <directionalLight position={[bed * 0.6, -bed * 0.8, bed * 1.3]} intensity={2.1} castShadow shadow-mapSize={[1024, 1024]} />
          <directionalLight position={[-bed, bed * 0.4, bed * 0.6]} intensity={0.6} />
          <Suspense fallback={null}><Bounds fit clip observe margin={1.25}>{glb ? <Glb url={url} /> : <Stl url={url} color={color} />}</Bounds></Suspense>
          <Grid args={[bed, bed]} position={[0, 0, -0.05]} rotation={[Math.PI / 2, 0, 0]} cellSize={10} sectionSize={50} cellThickness={0.6}
            sectionThickness={1} cellColor="#8b919b" sectionColor="#737985" fadeDistance={bed * 5} />
          <OrbitControls makeDefault enableDamping minDistance={5} />
        </Canvas>
      </div>
    </Guard>
  );
}
