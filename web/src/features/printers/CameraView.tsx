import { useState } from "react";
import { api } from "../../lib/api";
import { ErrorNote } from "../../ui";
import "./printers.css";

const q = encodeURIComponent;

export function CameraView({ name }: { name: string }) {
  const [src] = useState(() => `/api/printer/camera.mjpg?name=${q(name)}&t=${Date.now()}`);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string>();
  // a broken <img> can't say why, so ask for one picture to get the reason
  const why = () => void api("/api/printer/read", { name, what: "camera" })
    .then(() => setError("The camera stopped. Reload the page to see it again."), (e: Error) => setError(e.message));
  if (error) return <ErrorNote>{error}</ErrorNote>;
  return <>
    {!ready && <div className="skeleton cam" role="status" aria-label="Loading the camera" />}
    <img className="cam" hidden={!ready} src={src} alt={`Live view from ${name}`} onLoad={() => setReady(true)} onError={why} />
  </>;
}
