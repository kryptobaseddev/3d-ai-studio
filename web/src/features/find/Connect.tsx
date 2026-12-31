import { ArrowSquareOut } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field } from "../../ui";
import { status } from "./types";

/** After connecting or disconnecting, ask everything under /api/find again. */
function useRefresh() {
  const qc = useQueryClient();
  return () => qc.invalidateQueries({ predicate: (q) => String(q.queryKey[0]).startsWith("/api/find") });
}

/** The three steps to get a Thingiverse token, with the box to paste it in. */
export function TokenForm({ url, done }: { url: string; done?: () => void }) {
  const refresh = useRefresh();
  const [token, setToken] = useState("");
  const save = useAction(async () => { await api("/api/find/connect", { token }); setToken(""); done?.(); await refresh(); });
  return (
    <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
      <ol className="steps">
        <li>Open Thingiverse and sign in. A free account is enough. <a className="btn" href={url} target="_blank" rel="noopener noreferrer"><ArrowSquareOut size={20} aria-hidden /><span>Open Thingiverse</span></a></li>
        <li>Make an app there: choose <b>Web App</b>, type any name and description, and accept their rules.</li>
        <li>Copy the line called <b>App Token</b> and paste it here.</li>
      </ol>
      <Field label="App Token" help="Kept only on the machine that runs this app. It is never shown again.">{(id, h) => <input id={id} aria-describedby={h} type="password" autoComplete="off" value={token} onChange={(e) => setToken(e.target.value)} required />}</Field>
      <ErrorNote>{save.error}</ErrorNote>
      <div className="row"><Button kind="main" type="submit" busy={save.busy}>{save.busy ? "Checking" : "Connect Thingiverse"}</Button></div>
    </form>
  );
}

export function FindSettings() {
  const { data } = useQuery(status);
  const card = useRef<HTMLElement>(null), there = !!data;
  // the cards above it are still arriving when someone is sent here
  useEffect(() => { if (!there || location.hash !== "#finding") return; const t = setTimeout(() => card.current?.scrollIntoView({ block: "center" }), 400); return () => clearTimeout(t); }, [there]);
  const refresh = useRefresh();
  const [open, setOpen] = useState(false);
  const off = useAction(async () => { await api("/api/find/connect", { token: "" }); await refresh(); });
  if (!data) return null;
  const on = data.thingiverse.connected;
  return (
    <section className="card" id="finding" ref={card}>
      <h2>Finding models</h2>
      <div className="switch"><span><b>Thingiverse</b><small>{on ? "Connected" : "Not connected"}</small></span>
        {on ? <Button kind="danger" busy={off.busy} onClick={() => void off.run()}>Disconnect</Button> : !open && <Button onClick={() => setOpen(true)}>Connect</Button>}</div>
      {!on && open && <TokenForm url={data.thingiverse.get_a_token} done={() => setOpen(false)} />}
      <ErrorNote>{off.error}</ErrorNote>
    </section>
  );
}
