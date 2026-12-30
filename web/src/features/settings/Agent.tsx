import { Copy, Robot, Trash } from "@phosphor-icons/react";
import { useEffect, useState } from "react";
import { useRouteContext } from "@tanstack/react-router";
import { z } from "zod";
import { api, brand } from "../../lib/api";
import { useAction, useMay } from "../../lib/hooks";
import { Button, Choices, ErrorNote, Switch } from "../../ui";

export const Outsider = z.object({
  id: z.string(), name: z.string(), seen: z.number().nullable(), app: z.string().nullable(),
  site: z.string().nullable(), did: z.object({ what: z.string(), at: z.number() }).nullable(), prints: z.boolean(), credits: z.boolean(),
});
type Outsider = z.infer<typeof Outsider>;

const id = brand.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
const json = (o: unknown) => JSON.stringify(o, null, 2);
/** What each app wants: where it goes, and the text itself. */
const APPS = {
  // signs in by itself, so there is no key to copy
  claude: { label: "Claude", where: "In Claude, open Customize, Connectors, Add custom connector, and paste this address. Then sign in here and press Allow.", text: (url: string, _key: string) => url },
  code: { label: "Claude Code", where: "Run this in a terminal.", text: (url: string, key: string) => `claude mcp add --transport http ${id} ${url} --header "Authorization: Bearer ${key}"` },
  desktop: { label: "Claude Desktop", where: "Settings, Developer, Edit Config. Needs Node.js.", text: (url: string, key: string) => json({ mcpServers: { [id]: {
    command: "npx", args: ["-y", "mcp-remote", url, ...(url.startsWith("http:") ? ["--allow-http"] : []), "--header", "Authorization:${AUTH}"], env: { AUTH: `Bearer ${key}` } } } }) },
  cursor: { label: "Cursor", where: "Put this in ~/.cursor/mcp.json.", text: (url: string, key: string) => json({ mcpServers: { [id]: { url, headers: { Authorization: `Bearer ${key}` } } } }) },
  other: { label: "Other", where: "Any app that speaks MCP over HTTP.", text: (url: string, key: string) => `Address: ${url}\nHeader: Authorization: Bearer ${key}` },
};
type App = keyof typeof APPS;

const ago = (at: number) => { const m = Math.round((Date.now() / 1000 - at) / 60); return m < 2 ? "just now" : m < 60 ? `${m} minutes ago` : new Date(at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }); };

export function Agents({ list, reload }: { list: Outsider[]; reload: () => void }) {
  const may = useMay();
  const [made, setMade] = useState<{ id: string; key: string } | null>(null);
  const { me } = useRouteContext({ from: "/_app" });
  const [app, setApp] = useState<App>("code");
  const signsIn = app === "claude";
  const [copied, setCopied] = useState(false);
  const add = useAction(async () => { setMade(await api<{ id: string; key: string }>("/api/account/agent", { name: APPS[app].label })); setCopied(false); reload(); });
  const change = useAction(async (path: "allow" | "remove", body: { id: string; what?: string; on?: boolean }) => { await api(`/api/account/agent/${path}`, body); reload(); });
  // while the key is on screen, watch for the agent's first hello
  const hello = made && list.find((a) => a.id === made.id)?.seen;
  const watch = !!made && !hello;
  useEffect(() => { if (!watch) return; const t = setInterval(reload, 3000); return () => clearInterval(t); }, [watch, reload]);
  const text = signsIn ? APPS.claude.text(`${location.origin}/mcp`, "") : made && APPS[app].text(`${location.origin}/mcp`, made.key);
  return (
    <section className="card">
      <h2>Agents (MCP)</h2>
      <ErrorNote>{change.error ?? add.error}</ErrorNote>
      {list.map((a) => (
        <div key={a.id} className="agent">
          <div className="between"><span><b>{a.name}</b><small className="soft">{a.site && `${a.site}, `}{a.seen ? `${a.app && a.app !== a.name ? `${a.app}, ` : ""}${ago(a.seen)}` : "Not used yet"}</small></span>
            <Button kind="quiet" icon={<Trash size={20} aria-label={`Remove ${a.name}`} />} disabled={change.busy} onClick={() => { if (made?.id === a.id) setMade(null); void change.run("remove", { id: a.id }); }} /></div>
          {a.did && <small className="soft">{a.did.what}, {ago(a.did.at)}</small>}
          {may("prints") && <Switch label="Start prints without asking me" help="Prints also need Developer Mode on the printer and the switch on its page. Nobody may be watching when one starts." checked={a.prints} onChange={(on) => void change.run("allow", { id: a.id, what: "prints", on })} />}
          {may("credits") && <Switch label="Spend Meshy credits without asking me" checked={a.credits} onChange={(on) => void change.run("allow", { id: a.id, what: "credits", on })} />}
        </div>
      ))}
      <Choices label="Connect" value={app} options={(Object.keys(APPS) as App[]).filter((k) => k !== "claude" || me.agentsSignIn).map((k) => ({ value: k, label: APPS[k].label }))} onChange={(v) => { setApp(v); setCopied(false); }} />
      {text && <>
        <p>{APPS[app].where}{!signsIn && " The key is shown only once."}</p>
        <pre>{text}</pre>
        {!signsIn && <p className="soft" role="status">{hello ? "Connected" : "Waiting for your agent"}</p>}
      </>}
      <div className="row">
        {text && <Button kind="main" icon={<Copy size={20} />} onClick={() => void navigator.clipboard?.writeText(text).then(() => setCopied(true))}>{copied ? "Copied" : "Copy"}</Button>}
        {!signsIn && (!made || hello) && <Button kind={made ? "plain" : "main"} icon={<Robot size={20} />} busy={add.busy} onClick={() => void add.run()}>{made ? "Connect another" : `Connect ${APPS[app].label === "Other" ? "an app" : APPS[app].label}`}</Button>}
      </div>
    </section>
  );
}
