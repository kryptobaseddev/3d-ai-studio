import { Barcode, ContactlessPayment } from "@phosphor-icons/react";
import { useEffect, useRef, useState } from "react";
import { ApiError, call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field } from "../../ui";
import { Reel } from "./parts";
import { Finds, titleOf, type Found } from "./types";

type Tag = { serialNumber: string; message: { records: { recordType: string; data?: DataView }[] } };
type Reader = { scan(o: { signal: AbortSignal }): Promise<void>; onreading: ((e: Tag) => void) | null };

/** Barcode, product number, photo, camera or NFC tag: all end as one code, looked up once. */
export function Scan({ onFound, onOwn }: { onFound: (f: Found | null, code: string) => void; onOwn?: (id: number) => void }) {
  const [code, setCode] = useState("");
  const [several, setSeveral] = useState<{ code: string; found: Found[] } | null>(null);
  const [said, say] = useState("");
  const [live, setLive] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  const tag = useRef<AbortController>(null);
  useEffect(() => () => tag.current?.abort(), []);

  const take = (r: Finds) => {
    setLive(false); setSeveral(null);
    if (r.spool) { if (onOwn) return onOwn(r.spool); return say(`That is your spool no. ${r.spool}.`); }
    if (!r.code) return say("That code is a web address, not a product code. Try the striped barcode.");
    setCode(r.code);
    if (r.found.length > 1) { setSeveral({ code: r.code, found: r.found }); return say(r.sure ? "This code is on more than one filament. Which is yours?" : "It could be one of these. Which is yours?"); }
    onFound(r.found[0] ?? null, r.code);
    say(r.found[0] ? r.sure ? `Found: ${titleOf(r.found[0])}.` : `Probably ${titleOf(r.found[0])}. Check it against the spool, then add it.` : "New code. Fill in the rest once and it will be remembered.");
  };
  const look = useAction(async (c: string) => take(await call(Finds, "/api/spools/find", { code: c })));
  const photo = useAction(async (f: Blob) => take(await call(Finds, "/api/spools/photo", f)));
  const nfc = useAction(async () => {
    tag.current?.abort();
    const stop = (tag.current = new AbortController());
    const r = new (window.NDEFReader as unknown as new () => Reader)();
    r.onreading = (e) => {
      stop.abort();
      const link = e.message.records.find((x) => x.recordType === "url" && x.data);
      const url = link && new TextDecoder().decode(link.data);
      void look.run(url?.includes("/s/") ? url : `nfc:${e.serialNumber}`);
    };
    await r.scan({ signal: stop.signal });
    say("Hold the spool's tag against the back of the phone.");
  });
  const camera = () => (window.isSecureContext && navigator.mediaDevices ? setLive(!live) : file.current?.click());
  return (
    <div className="stack tight">
      <div className="scan">
        <Field label="Barcode or product code">{(id) => <input id={id} autoComplete="off" value={code} placeholder="Optional" onChange={(e) => { setCode(e.target.value); setSeveral(null); say(""); if (!e.target.value) onFound(null, ""); }}
          onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); if (code.trim()) void look.run(code); } }} onBlur={() => code.trim() && !several && said === "" && void look.run(code)} />}</Field>
        <Button aria-label="Scan a barcode" icon={<Barcode size={22} aria-hidden />} busy={photo.busy && !live} onClick={camera}>Scan</Button>
        {window.NDEFReader && <Button aria-label="Read an NFC tag" icon={<ContactlessPayment size={22} aria-hidden />} busy={nfc.busy} onClick={() => void nfc.run()}>NFC</Button>}
      </div>
      <input ref={file} type="file" accept="image/*" capture="environment" hidden onChange={(e) => { const f = e.target.files?.[0]; if (f) void photo.run(f.slice()); e.target.value = ""; }} />
      {live && <Camera onFound={take} onNone={() => { setLive(false); file.current?.click(); }} />}
      {several && <div className="swatches"><div className="grid">{several.found.map((f, i) => <button type="button" key={i} onClick={() => { onFound(f, several.code); setSeveral(null); say(`Found: ${titleOf(f)}.`); }}><Reel of={f} size={26} /><span>{titleOf(f)}</span></button>)}</div></div>}
      <p role="status" className="soft">{said}</p>
      <ErrorNote>{look.error ?? photo.error ?? nfc.error}</ErrorNote>
    </div>
  );
}

/** Looks through the camera twice a second. Browsers allow this only on localhost or https; elsewhere Scan takes a photo. */
function Camera({ onFound, onNone }: { onFound: (r: Finds) => void; onNone: () => void }) {
  const video = useRef<HTMLVideoElement>(null);
  const [problem, setProblem] = useState("");
  const cb = useRef({ onFound, onNone });
  cb.current = { onFound, onNone };
  useEffect(() => {
    let on = true, stream: MediaStream | null = null;
    const canvas = document.createElement("canvas");
    const look = async () => {
      const v = video.current;
      if (!on || !v) return;
      if (v.videoWidth) {
        canvas.width = v.videoWidth; canvas.height = v.videoHeight;
        canvas.getContext("2d")!.drawImage(v, 0, 0);
        const shot = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, "image/jpeg", .85));
        try {
          const r = shot && await call(Finds, "/api/spools/photo", shot);
          if (on && r?.code) return cb.current.onFound(r);
        } catch (e) { if (on && !(e instanceof ApiError && e.status === 400)) setProblem((e as Error).message); }
      }
      if (on) setTimeout(() => void look(), 500);
    };
    navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment", width: { ideal: 1920 } } }).then((s) => {
      if (!on) return s.getTracks().forEach((t) => t.stop());
      stream = s; video.current!.srcObject = s;
      void look();
    }, () => { if (on) cb.current.onNone(); });
    return () => { on = false; stream?.getTracks().forEach((t) => t.stop()); };
  }, []);
  return <><video ref={video} className="viewfinder" autoPlay playsInline muted aria-label="Camera. Point it at the barcode." /><ErrorNote>{problem}</ErrorNote></>;
}
