import { useNavigate } from "@tanstack/react-router";
import { useAction } from "../../lib/hooks";
import { sendModel } from "../../lib/upload";

/** Add a file from this device, then go and get it ready. */
export function useUpload() {
  const navigate = useNavigate();
  return useAction(async (f: File | undefined) => {
    if (f) await navigate({ to: "/print", search: { upload: await sendModel(f) } });
  });
}
