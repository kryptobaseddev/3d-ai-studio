import { useEffect, useMemo, useRef, useState } from "react";
import type { Param as Setting } from "../tools/catalog";
import { filled, start, useLiveWork, type Values } from "../tools/Controls";
import type { Chat, Model } from "./chat";

const settings = (m: Model) => (m.params ?? []).map((p) => ({ type: "number", default: p.value, ...p }) as Setting);
const values = (m: Model) => start(settings(m), Object.fromEntries((m.params ?? []).map((p) => [p.name, p.value])));

/** A model's settings, changing it as they move. Used beside the model and inside answers, so one follows the other. */
export function useDials(m: Model, chat: Chat) {
  const params = useMemo(() => settings(m), [m.params]);
  const [now, setNow] = useState<Values>(() => values(m));
  const moved = useRef(new Set<string>());
  const live = useLiveWork(async (v: Values) => {
    await chat.adjust(filled(params.filter((p) => moved.current.has(p.name)), v));
  });
  const busy = useRef(false);
  busy.current = live.busy;
  useEffect(() => { if (!busy.current) { moved.current.clear(); setNow(values(m)); } }, [m.version]);
  return {
    params, values: now, busy: live.busy, error: live.error,
    move: (name: string, x: unknown) => { const v = { ...now, [name]: x }; moved.current.add(name); setNow(v); live.push(v); },
  };
}
