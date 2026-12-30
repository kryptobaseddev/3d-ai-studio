import { Books, Cube, Image as Photo } from "@phosphor-icons/react";
import { useState } from "react";
import { api, call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Uploaded } from "../../lib/schemas";
import { ErrorNote, Sheet } from "../../ui";
import { PickModel } from "../library";
import type { Attachment } from "./chat";

/** What can go with a message: a photo, a model from this device, or one from the Library. */
export function AddFiles({ onClose, files, add }: { onClose: () => void; files: (list: File[]) => void; add: (a: Attachment) => void }) {
  const [kept, setKept] = useState(false);
  const take = useAction(async (id: string) => {
    const { upload } = await call(Uploaded, "/api/shelf/use", { id });
    const r = await api<{ attachment: string; name: string }>("/api/maker/attach-kept", { upload });
    add({ id: r.attachment, photo: false, name: r.name }); onClose();
  });
  const pick = (e: React.ChangeEvent<HTMLInputElement>) => { const list = [...e.target.files ?? []]; e.target.value = ""; if (list.length) { files(list); onClose(); } };
  return (
    <Sheet title="Add" onClose={onClose}>
      <div className="stack">
        {!kept && <>
          <label className="found add-way"><Photo size={26} aria-hidden /><b>Photo</b><input type="file" accept="image/*" multiple onChange={pick} /></label>
          <label className="found add-way"><Cube size={26} aria-hidden /><span><b>3D file</b><small>STL, 3MF, OBJ, PLY, GLB or zip</small></span><input type="file" multiple onChange={pick} /></label>
          <button type="button" className="found add-way" onClick={() => setKept(true)}><Books size={26} aria-hidden /><b>From your Library</b></button>
        </>}
        {kept && <PickModel onPick={(id) => void take.run(id)} busy={take.busy} empty="Your Library has no models yet." />}
        <ErrorNote>{take.error}</ErrorNote>
      </div>
    </Sheet>
  );
}
