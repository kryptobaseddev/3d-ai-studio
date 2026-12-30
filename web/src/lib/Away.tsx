import { ArrowClockwise, CloudSlash } from "@phosphor-icons/react";
import { Button } from "../ui";
import { brand } from "./api";
import { look, useReach, type Why } from "./reach";
import { useAction } from "./hooks";

const WORDS: Record<Why, string> = {
  device: "This device is offline.",
  updating: `${brand.name} is updating, back shortly.`,
  starting: `${brand.name} is starting.`,
  unknown: `Can't reach ${brand.name}.`,
};
const when = (t: number) => new Date(t).toLocaleString([], new Date(t).toDateString() === new Date().toDateString() ? { timeStyle: "short" } : { dateStyle: "medium", timeStyle: "short" });

/** Over every page while the server is away, or when there is a new version that this page may not load by itself. */
export function Away() {
  const { away, heard, newer } = useReach();
  const again = useAction(() => look(true));
  if (!away) return newer ? <div className="away new" role="status"><span><b>There is a new version of {brand.name}.</b></span><Button onClick={() => location.reload()}>Load it</Button></div> : null;
  return (
    <div className="away" role="status">
      <CloudSlash size={22} aria-hidden /><span><b>{WORDS[away]}</b> {heard > 0 && <small>As of {when(heard)}. Prints carry on.</small>}</span>
      <Button kind="quiet" icon={<ArrowClockwise size={20} aria-hidden />} aria-label="Try now" disabled={again.busy} onClick={() => void again.run()} />
    </div>
  );
}
