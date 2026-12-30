import { Copy, Robot } from "@phosphor-icons/react";
import { useEffect, useState } from "react";
import { z } from "zod";
import { api, brand } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Button, Choices, ErrorNote } from "../../ui";

export const Seen = z.object({ at: z.number().nullable(), name: z.string().nullable() });

const id = brand.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
const json = (o: unknown) => JSON.stringify(o, null, 2);
/** What each app wants: where it goes, and the text itself. */
const APPS = {
  code: { label: "Claude Code", where: "Run this in a terminal.", text: (url: string, key: string) => `claude mcp add --transport http ${id} ${url} --header "Authorization: Bearer ${key}"` },
  desktop: { label: "Claude Desktop", where: "Settings, Developer, Edit Config. Needs Node.js.", text: (url: string, key: string) => json({ mcpServers: { [id]: {
    command: "npx", args: ["-y", "mcp-remote", url, ...(url.startsWith("http:") ? ["--allow-http"] : []), "--header", "Authorization:${AUTH}"], env: { AUTH: `Bearer ${key}` } } } }) },
  cursor: { label: "Cursor", where: "Put this in ~/.cursor/mcp.json.", text: (url: string, key: string) => json({ mcpServers: { [id]: { url, headers: { Authorization: `Bearer ${key}` } } } }) },
  other: { label: "Other", where: "Any app that speaks MCP over HTTP.", text: (url: string, key: string) => `Address: ${url}\nHeader: Authorization: Bearer ${key}` },
};
type App = keyof typeof APPS;

const ago = (at: number) => { const m = Math.round((Date.now() / 1000 - at) / 60); return m < 2 ? "just now" : m < 60 ? `${m} minutes ago` : new Date(at * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }); };

export function Agent({ on, seen, reload }: { on: boolean; seen: z.infer<typeof Seen>; reload: () => void }) {
  const [key, setKey] = useState<string | null>(null);
  const [app, setApp] = useState<App>("code");
  const [copied, setCopied] = useState(false);
  const turn = useAction(async (v: boolean) => { setKey((await api<{ key: string | null }>("/api/account/agent", { on: v })).key); setCopied(false); reload(); });
  // while the key is on screen, watch for the agent's first hello
  const watch = !!key && !seen.at;
  useEffect(() => { if (!watch) return; const t = setInterval(reload, 3000); return () => clearInterval(t); }, [watch, reload]);
  const text = key && APPS[app].text(`${location.origin}/mcp`, key);
  return (
    <section className="card">
      <h2>Connect an agent</h2>
      <p className="soft" role="status">{seen.at ? `${seen.name ?? "An agent"} connected, ${ago(seen.at)}` : key ? "Waiting for your agent" : on ? "Key made, not used yet" : "Let Claude or another app design and prepare prints here"}</p>
      {text && <>
        <Choices label="Where is your agent?" value={app} options={(Object.keys(APPS) as App[]).map((k) => ({ value: k, label: APPS[k].label }))} onChange={(v) => { setApp(v); setCopied(false); }} />
        <p>{APPS[app].where} The key is shown only once.</p>
        <pre>{text}</pre>
        <div><Button icon={<Copy size={20} />} onClick={() => void navigator.clipboard?.writeText(text).then(() => setCopied(true))}>{copied ? "Copied" : "Copy"}</Button></div>
      </>}
      <ErrorNote>{turn.error}</ErrorNote>
      <div className="row">
        <Button kind={on ? "plain" : "main"} icon={<Robot size={20} />} busy={turn.busy} onClick={() => void turn.run(true)}>{on ? "Make a new key" : "Connect"}</Button>
        {on && <Button kind="danger" onClick={() => void turn.run(false)}>Turn off</Button>}
      </div>
    </section>
  );
}
