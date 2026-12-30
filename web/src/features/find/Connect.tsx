import { ArrowSquareOut } from "@phosphor-icons/react";
import { useState } from "react";
import { api } from "../../lib/api";
import { useAction, useApi } from "../../lib/hooks";
import { Button, ErrorNote, Field } from "../../ui";
import type { Status } from "./types";

/** The three steps to get a Thingiverse token, with the box to paste it in. */
export function TokenForm({ url, done }: { url: string; done: () => void }) {
  const [token, setToken] = useState("");
  const save = useAction(async () => { await api("/api/find/connect", { token }); setToken(""); done(); });
  return (
    <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>
      <ol className="steps">
        <li>Open Thingiverse and sign in. A free account is enough. <a className="btn" href={url} target="_blank" rel="noopener noreferrer"><ArrowSquareOut size={20} aria-hidden /><span>Open Thingiverse</span></a></li>
        <li>Make an app there: choose <b>Web App</b>, type any name and description, and accept their rules.</li>
        <li>Copy the line called <b>App Token</b> and paste it here.</li>
      </ol>
      <Field label="App Token" help="Kept only on the computer that runs this app.">{(id, h) => <input id={id} aria-describedby={h} type="password" autoComplete="off" value={token} onChange={(e) => setToken(e.target.value)} required />}</Field>
      <ErrorNote>{save.error}</ErrorNote>
      <div className="row"><Button kind="main" type="submit" busy={save.busy}>{save.busy ? "Checking" : "Connect Thingiverse"}</Button></div>
    </form>
  );
}

export function FindSettings() {
  const { data, reload } = useApi<Status>("/api/find");
  const [open, setOpen] = useState(false);
  const off = useAction(async () => { await api("/api/find/connect", { token: "" }); await reload(); });
  if (!data) return null;
  const on = data.thingiverse.connected;
  return (
    <section className="card">
      <h2>Finding models</h2>
      <div className="switch"><span><b>Thingiverse</b><small>{on ? "Connected. Its models show up when you search." : "Shows Thingiverse models right in the app. Free."}</small></span>
        {on ? <Button kind="danger" busy={off.busy} onClick={() => void off.run()}>Disconnect</Button> : !open && <Button onClick={() => setOpen(true)}>Connect</Button>}</div>
      {!on && open && <TokenForm url={data.thingiverse.get_a_token} done={() => { setOpen(false); void reload(); }} />}
      <ErrorNote>{off.error}</ErrorNote>
      <p className="soft">MakerWorld, Printables and STLBuddy don't let other apps show their models. For those, the app opens the site and picks up what you download.</p>
    </section>
  );
}
