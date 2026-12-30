import { Bell, CheckCircle } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouteContext } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { brand } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { state, tryOut, turnOff, turnOn } from "../../lib/notify";
import { installed } from "../../lib/place";
import { Button, ErrorNote, Switch } from "../../ui";

const KEY = ["notify-here"];
function useNotify() {
  const { me } = useRouteContext({ from: "/_app" });
  const qc = useQueryClient(), look = () => qc.invalidateQueries({ queryKey: KEY });
  const { data } = useQuery({ queryKey: [...KEY, me.id], queryFn: () => state(me.id), networkMode: "always", staleTime: 0, enabled: typeof window !== "undefined" });
  const set = useAction(async (on: boolean) => { try { await (on ? turnOn(me.id) : turnOff()); } finally { await look(); } });
  return { how: data, set };
}

const apple = () => /iPhone|iPad/.test(navigator.userAgent) || (/Mac/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);

/** Tells this device when a print ends. */
export function Notifications() {
  const { how, set } = useNotify();
  const test = useAction(tryOut);
  const [tried, setTried] = useState(false);
  useEffect(() => { if (how !== "on") setTried(false); }, [how]);
  if (!useMay()("prints") || !how) return null;
  return (
    <section className="card">
      <h2>Notifications</h2>
      {how === "unable" ? <p>{!isSecureContext ? "These need an https address." : apple() && !installed() ? `Add ${brand.name} to the Home Screen first, then open it from there.` : "This browser can't show them."}</p>
        : how === "blocked" ? <p>{apple() ? `Turned off on this device. Open its Settings, then Notifications, then ${brand.name}.` : "Blocked in this browser. Allow them for this address in its settings."}</p>
        : <>
          <Switch label="When a print ends" help="On this device: when a print finishes, stops early, or has been paused by a problem for two minutes." checked={how === "on"} onChange={(on) => void set.run(on)} />
          <ErrorNote>{set.error ?? test.error}</ErrorNote>
          {how === "on" && <div className="row"><Button busy={test.busy} onClick={() => { setTried(false); void test.run().then(() => setTried(true)); }}>Send a test</Button>
            {tried && !test.busy && !test.error && <span className="health good" role="status"><CheckCircle size={18} weight="fill" aria-hidden />Sent</span>}</div>}
        </>}
    </section>
  );
}

/** Beside a running print, until it is on. */
export function TellMe() {
  const { how, set } = useNotify();
  const may = useMay()("prints");
  const [was, setWas] = useState(false);
  if (!may || (how !== "off" && !was)) return null;
  return <>
    <ErrorNote>{set.error}</ErrorNote>
    <div>{how === "on" ? <span className="health good" role="status"><CheckCircle size={18} weight="fill" aria-hidden />You'll be notified</span>
      : how === "off" && <Button icon={<Bell size={20} />} busy={set.busy} onClick={() => { setWas(true); void set.run(true); }}>Notify me when it ends</Button>}</div>
  </>;
}
