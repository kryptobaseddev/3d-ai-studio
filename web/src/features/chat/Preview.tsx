import { ArrowCounterClockwise } from "@phosphor-icons/react";
import { lazy, Suspense, useEffect, useState, type ReactNode } from "react";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote } from "../../ui";
import type { Chat, Item, Model } from "./chat";

const Viewer = lazy(() => import("../../ui/Viewer"));
export function View({ m }: { m: Model }) {
  const src = m.glb ?? m.stl;
  return src ? <Suspense fallback={<div className="viewer-wait" />}><Viewer url={src} glb={!!m.glb} /></Suspense> : null;
}

export const modelsOf = (items: Item[]) => items.flatMap((i) => (i.type === "model" ? [i.model] : []));
/** What to hold the newest model against: the one there was when the person last asked for something, or the one that was opened to change. */
function before(items: Item[]): Model | undefined {
  const last = items.findLastIndex((i) => i.type === "user");
  const all = modelsOf(items), was = modelsOf(items.slice(0, last)).at(-1) ?? all[0];
  return was && was.version !== all.at(-1)?.version ? was : undefined;
}

export function Pair({ a, b }: { a: Model; b: Model }) {
  return <div className="pair">{[a, b].map((m, i) => <figure key={m.version}><img src={m.preview} alt="" /><figcaption>{i ? "After" : "Before"}</figcaption></figure>)}</div>;
}

type Which = "was" | "now" | "both";
/** `more` is a button that shares the row with the choice of version.
 * The model, with the one it came from a tap away or beside it. `picked` is an earlier version chosen in the chat. */
export function Preview({ chat, picked, unpick, more }: { chat: Chat; picked: number | null; unpick: () => void; more?: ReactNode }) {
  const [which, setWhich] = useState<Which>("now");
  const all = modelsOf(chat.items), now = all.at(-1);
  const old = picked ? all.find((m) => m.version === picked) : before(chat.items);
  const back = useAction(async () => { await chat.goBack(old!.version); setWhich("now"); unpick(); });
  useEffect(() => { if (picked) setWhich("was"); }, [picked]);
  useEffect(() => { setWhich((w) => (w === "was" ? "now" : w)); }, [now?.version]);
  if (!now) return null;
  const w = old && old !== now ? which : "now";
  const choose = (x: Which) => { setWhich(x); if (x === "now") unpick(); };
  return (
    <div className="preview">
      <div className={w === "both" ? "preview-views two" : "preview-views"}>
        {w !== "now" && <div><View m={old!} /></div>}
        {w !== "was" && <div><View m={now} /></div>}
      </div>
      <div className="preview-bar">
        {old && old !== now && <div className="toggle" role="group" aria-label="Which version">{([["was", picked ? "Earlier" : "Before"], ["now", "Now"], ["both", "Both"]] as const).map(([k, t]) =>
          <button key={k} type="button" aria-pressed={w === k} onClick={() => choose(k)}>{t}</button>)}</div>}
        {w === "was" && <Button icon={<ArrowCounterClockwise size={18} />} busy={back.busy} disabled={chat.busy} onClick={() => void back.run()}>Use this one</Button>}
        {more}
      </div>
      <ErrorNote>{back.error}</ErrorNote>
    </div>
  );
}
