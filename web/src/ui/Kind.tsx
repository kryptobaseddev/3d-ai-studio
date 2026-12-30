import { Cube, SlidersHorizontal } from "@phosphor-icons/react";
import "./kind.css";

/** The two kinds of model. Change the words here and they change everywhere on screen. */
export const KIND = { fixed: "Fixed", adjustable: "Custom", copy: "Make a Custom copy" };

/** A finished shape, or a model built from settings that can still change. */
export function Kind({ adjustable }: { adjustable?: boolean }) {
  return <span className="kind-mark">{adjustable ? <SlidersHorizontal size={14} aria-hidden /> : <Cube size={14} aria-hidden />}{adjustable ? KIND.adjustable : KIND.fixed}</span>;
}
