import { useNavigate } from "@tanstack/react-router";
import { call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Uploaded } from "../../lib/schemas";

export const FILES = ".stl,.3mf,.obj,.ply,.glb";
/** Add a file from this device, then go and get it ready. */
export function useUpload() {
  const navigate = useNavigate();
  return useAction(async (f: File | undefined) => {
    if (f) await navigate({ to: "/print", search: { upload: (await call(Uploaded, "/api/upload", f)).upload } });
  });
}
