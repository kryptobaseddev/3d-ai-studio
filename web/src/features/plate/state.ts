import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { z } from "zod";
import { call } from "../../lib/api";
import { sendPaint } from "./shapes";
import { Plate, plates, type Thing } from "./types";

type Op = Record<string, unknown> & { do: string };
const one = (id: string) => call(Plate, `/api/plates/one?id=${encodeURIComponent(id)}`);
const Key = z.object({ key: z.string().nullable() });

/** The plate on screen. Every change shows at once, is one step to undo, and is saved a moment later. */
export function usePlate(first: Plate) {
  const qc = useQueryClient();
  const [plate, show] = useState(first);
  const [past, setPast] = useState<Plate[]>([]), [next, setNext] = useState<Plate[]>([]);
  const [error, setError] = useState<string | null>(null), [busy, setBusy] = useState(false);
  const at = useRef(first), saved = useRef(first), rev = useRef(first.rev), line = useRef<Promise<unknown>>(Promise.resolve()), timer = useRef(0);
  const put = useCallback((p: Plate) => { at.current = p; show(p); }, []);

  /** Work with the server happens one at a time, in order. */
  const queue = useCallback(<T,>(f: () => Promise<T>) => { const r = line.current.then(f); line.current = r.catch(() => {}); return r; }, []);
  const save = useCallback(() => queue(async () => {
    const p = at.current;
    if (p === saved.current) return;
    try {
      const sent = await sendPaint(p, async (t) => (await call(Key, "/api/plates/paint", new Blob([t]))).key);
      rev.current = (await call(z.object({ rev: z.number() }), "/api/plates/save", { id: p.id, rev: rev.current, plate: sent })).rev;
      saved.current = p; setError(null);
    } catch (e) {
      const said = (e as Error).message;
      if (/changed somewhere else/i.test(said)) { const p = await one(first.id); rev.current = p.rev; saved.current = p; put(p); setPast([]); setNext([]); setError("This plate was just changed somewhere else, so the newest one is shown."); }
      else { setError(said); throw e; }
    }
  }), [first.id, put, queue]);
  const soon = useCallback(() => { clearTimeout(timer.current); timer.current = window.setTimeout(() => void save().catch(() => {}), 700); }, [save]);

  const step = useCallback((p: Plate) => { const was = at.current; setPast((x) => [...x.slice(-60), was]); setNext([]); put(p); }, [put]);
  const change = useCallback((f: (p: Plate) => Plate) => { const p = f(at.current); if (p !== at.current) { step(p); soon(); } }, [step, soon]);
  const edit = useCallback((f: (o: Thing) => Thing) => change((p) => { const objects = p.objects.map(f); return objects.every((o, i) => o === p.objects[i]) ? p : { ...p, objects }; }), [change]);
  const go = useCallback((from: Plate[], set: typeof setPast, other: typeof setPast) => { const p = from.at(-1); if (!p) return; const was = at.current; set(from.slice(0, -1)); other((x) => [...x, was]); put(p); soon(); }, [put, soon]);

  /** Work the server does: cutting, copying, finding places. */
  const run = useCallback(async (...ops: Op[]) => {
    setBusy(true); setError(null);
    clearTimeout(timer.current);
    try {
      await save();
      const got = await queue(() => call(Plate, "/api/plates/change", { id: first.id, rev: rev.current, ops }));
      rev.current = got.rev; step(got); saved.current = got;
      // what went to another plate can't be taken back from here
      if (ops.some((o) => o.do === "send") || (got.plates?.length ?? 1) !== (first.plates?.length ?? 1)) { setPast([]); setNext([]); }
      return got;
    } catch (e) { setError((e as Error).message); return null; } finally { setBusy(false); }
  }, [first.id, first.plates?.length, queue, save, step]);

  useEffect(() => {
    // the agent or another screen may change it too
    const t = setInterval(() => {
      if (document.hidden || at.current !== saved.current) return;
      void queue(async () => {
        if (at.current !== saved.current) return;
        const p = await one(first.id);
        if (p.rev !== rev.current && at.current === saved.current) { rev.current = p.rev; step(p); saved.current = p; }
      }).catch(() => {});
    }, 4000);
    const leave = () => { if (at.current !== saved.current) void save().catch(() => {}); };
    const hide = () => { if (document.hidden) leave(); };               // a phone may end the app any time after this
    document.addEventListener("visibilitychange", hide); addEventListener("pagehide", leave); addEventListener("server-back", leave);
    return () => { clearInterval(t); clearTimeout(timer.current); document.removeEventListener("visibilitychange", hide); removeEventListener("pagehide", leave); removeEventListener("server-back", leave); leave(); void qc.invalidateQueries({ queryKey: plates.queryKey }); };
  }, [first.id, qc, queue, save, step]);

  return { plate, change, edit, run, save, busy, error, setError, undo: past.length ? () => go(past, setPast, setNext) : undefined, redo: next.length ? () => go(next, setNext, setPast) : undefined };
}
export type Hold = ReturnType<typeof usePlate>;
