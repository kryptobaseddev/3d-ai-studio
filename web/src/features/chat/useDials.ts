import { useEffect, useMemo, useRef, useState } from "react";
import type { Param as Setting } from "../tools/catalog";
import { filled, start, useLiveWork, type Values } from "../tools/Controls";
import type { Chat, Model, Param } from "./chat";

/** Models made before 2027-01-02 kept their choices as plain words, and called every number a size in mm. */
function setting(p: Param): Setting {
  const s = { type: "number", default: p.value, ...p } as Setting;
  const choices = s.choices?.map((c: unknown) => { if (typeof c !== "string") return c as { value: string; label: string }; const w = c.replaceAll("_", " "); return { value: c, label: w.charAt(0).toUpperCase() + w.slice(1) }; });
  const count = s.unit === "mm" && /^(number of|how many)\b|^\w+ (columns|rows)\b/i.test(s.label);
  return { ...s, choices, ...(count ? { type: "integer", unit: null, step: 1 } : {}) };
}
const settings = (m: Model) => (m.params ?? []).map(setting);
const values = (m: Model) => start(settings(m), Object.fromEntries((m.params ?? []).map((p) => [p.name, p.value])));

/** A model's settings, changing it as they move. Used beside the model and inside answers, so one follows the other. */
export function useDials(m: Model, chat: Chat) {
  const params = useMemo(() => settings(m), [m.params]);
  const [now, setNow] = useState<Values>(() => values(m));
  const [usual, setUsual] = useState<Values>(now);           // what it was before they moved anything
  const moved = useRef(new Set<string>());
  const live = useLiveWork(async (v: Values) => {
    await chat.adjust(filled(params.filter((p) => moved.current.has(p.name)), v));
  });
  const busy = useRef(false);
  busy.current = live.busy;
  useEffect(() => { if (!m.by_hand) setUsual(values(m)); if (!busy.current) { moved.current.clear(); setNow(values(m)); } }, [m.version]);
  const other = params.filter((p) => p.name in usual && String(now[p.name]) !== String(usual[p.name])).map((p) => p.name);
  const put = (v: Values) => { Object.keys(v).forEach((k) => moved.current.add(k)); const all = { ...now, ...v }; setNow(all); live.push(all); };
  return {
    params, values: now, changed: other, busy: live.busy, error: live.error,
    move: (name: string, x: unknown) => put({ [name]: x }),
    /** Puts these settings back to what they were before the person moved them. */
    undo: (names = other) => put(Object.fromEntries(names.map((n) => [n, usual[n]]))),
  };
}
export type Dials = ReturnType<typeof useDials>;
