import { CheckCircle, Copy } from "@phosphor-icons/react";
import { useQueryClient } from "@tanstack/react-query";
import { useRouteContext } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { api } from "../../../lib/api";
import type { AgentRow } from "../../../lib/connected";
import { useAction } from "../../../lib/hooks";
import { Button, ErrorNote, Field, Sheet } from "../../../ui";
import { connectedNow } from ".";
import { APPS, GROUPS, NAME, type AppId } from "./apps";

/** Connect an agent: pick its app, name it, paste what it needs, and wait for its first call. */
export function Add({ agents, onClose, onOpen }: { agents: AgentRow[]; onClose: () => void; onOpen: (id: string) => void }) {
  const { me } = useRouteContext({ from: "/_app" });
  const qc = useQueryClient();
  const [app, setApp] = useState<AppId | null>(null);
  const [name, setName] = useState("");
  const [made, setMade] = useState<{ id: string; key: string }>();
  // one that signs in shows up by itself, so remember who was here
  const [before] = useState(() => new Map(agents.map((a) => [a.id, a.seen])));
  const make = useAction(async () => { setMade(await api<{ id: string; key: string }>("/api/account/agent", { name: name.trim() || APPS[app!].label })); await qc.invalidateQueries(connectedNow); });
  const signsIn = app === "claude";
  const came = made ? agents.find((a) => a.id === made.id && a.seen) : signsIn ? agents.find((a) => a.site && a.seen && a.seen !== before.get(a.id)) : undefined;
  const waiting = (signsIn || !!made) && !came;
  useEffect(() => { if (!waiting) return; const t = setInterval(() => void qc.invalidateQueries(connectedNow), 3000); return () => clearInterval(t); }, [waiting, qc]);
  const url = `${location.origin}/mcp`;

  return (
    <Sheet title={app ? `Connect ${app === "other" ? "an app" : APPS[app].label}` : "Connect an agent"} onClose={onClose}>
      {!app ? GROUPS.map((g) => (
          <section key={g} className="c-apps"><h3>{g}</h3>
            <div>{(Object.keys(APPS) as AppId[]).filter((k) => APPS[k].group === g && (k !== "claude" || me.agentsSignIn)).map((k) => (
              <button key={k} type="button" onClick={() => { setApp(k); setName(APPS[k].label); }}><b>{APPS[k].label}</b><small>{APPS[k].about}</small></button>))}</div>
          </section>))
        : signsIn ? <ol className="c-steps">
          <li>In Claude, open <a href="https://claude.ai/customize/connectors" target="_blank" rel="noreferrer">Customize, Connectors</a> and choose Add custom connector.</li>
          <li>Paste the address. If Claude fills in another name, change it to {NAME}.<Paste label="Address" text={url} /><Paste label="Name" text={NAME} /></li>
          <li>Press Connect, sign in here if it asks, and press Allow.</li>
        </ol>
        : !made ? <form className="stack" onSubmit={(e) => { e.preventDefault(); void make.run(); }}>
          <Field label="Name" help="Add the computer it runs on, such as Claude Code on the Mac mini. Give each computer its own, so you can see and remove them one by one.">{(id, h) => <input id={id} aria-describedby={h} required maxLength={40} value={name} onChange={(e) => setName(e.target.value)} />}</Field>
          <ErrorNote>{make.error}</ErrorNote>
          <div className="row"><Button kind="main" type="submit" busy={make.busy}>Next</Button><Button kind="quiet" onClick={() => setApp(null)}>Back</Button></div>
        </form>
        : <><p>{APPS[app].where} The key in it is shown only now.</p><Paste text={APPS[app].text(url, made.key)} /></>}
      {came ? <div className="row"><span className="health good" role="status"><CheckCircle size={20} weight="fill" aria-hidden />{came.name} is connected</span><Button onClick={() => onOpen(came.id)}>Open</Button></div>
        : waiting && <p className="soft" role="status">{made ? "Waiting for its first call" : "Waiting for Claude"}</p>}
      {signsIn && !came && <div><Button kind="quiet" onClick={() => setApp(null)}>Back</Button></div>}
    </Sheet>
  );
}

function Paste({ label, text }: { label?: string; text: string }) {
  const [copied, setCopied] = useState(false);
  return <div className="c-paste"><pre>{text}</pre><Button icon={<Copy size={20} />} aria-label={label && `Copy the ${label.toLowerCase()}`} onClick={() => void navigator.clipboard?.writeText(text).then(() => setCopied(true))}>{copied ? "Copied" : "Copy"}</Button></div>;
}
