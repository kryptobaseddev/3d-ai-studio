import { Copy, DeviceMobile, GearSix, Robot, Trash } from "@phosphor-icons/react";
import { useState } from "react";
import { encode } from "uqr";
import { api, brand } from "../../lib/api";
import { features, type Feature } from "../../lib/feature";
import { useAction, useApi } from "../../lib/hooks";
import { Button, ErrorNote, Page, Skeleton } from "../../ui";

interface Account { devices: { id: string; name: string; made: number }[]; agent: boolean; phone_url: string | null; open_to_network: boolean; container: boolean; https: boolean }

function Settings() {
  const { data, error, reload } = useApi<Account>("/api/account");
  return (
    <Page title="Settings">
      <ErrorNote>{error?.message}</ErrorNote>
      {!data ? <Skeleton height={160} /> : (
        <div className="split">
          <div className="stack">
            {features.map((f) => f.Settings && <f.Settings key={f.id} />)}
            <Agent on={data.agent} reload={reload} />
          </div>
          <div className="stack"><Phone account={data} /><Devices account={data} reload={reload} /></div>
        </div>
      )}
    </Page>
  );
}

function Qr({ text }: { text: string }) {
  const { data, size } = encode(text, { border: 2 });
  const d = data.flatMap((row, y) => row.map((on, x) => (on ? `M${x} ${y}h1v1h-1z` : ""))).join("");
  return <svg className="qr" viewBox={`0 0 ${size} ${size}`} role="img" aria-label="QR code that signs a phone in" shapeRendering="crispEdges"><rect width={size} height={size} fill="#fff" /><path d={d} fill="#121417" /></svg>;
}

function Phone({ account }: { account: Account }) {
  const [code, setCode] = useState<string | null>(null);
  const add = useAction(async () => setCode((await api<{ code: string }>("/api/account/code", {})).code));
  const local = ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);
  const base = account.phone_url ?? (local ? null : location.origin);
  return (
    <section className="card">
      <h2>Add a phone</h2>
      {!code ? <>
        <p className="soft">Scan a code once and the phone stays signed in.</p>
        <ErrorNote>{add.error}</ErrorNote>
        <div><Button kind="main" icon={<DeviceMobile size={20} />} busy={add.busy} onClick={() => void add.run()}>Show the code</Button></div>
      </> : <>
        {base ? <><Qr text={`${base}/#code=${code}`} /><p className="soft">Point the phone's camera here. The phone must be on the same network as this app.</p></>
          : <p className="soft">{account.container
            ? "Phones can't reach the app yet. Set APP_BIND=0.0.0.0 and STUDIO3D_URL to this computer's address in the .env file, then restart it."
            : "Phones can't reach the app yet. Start it with --host 0.0.0.0 to open it to your home network."}</p>}
        <p>Or type this code on the phone: <b className="code-text">{code}</b></p>
        <p className="soft">It works once, for ten minutes.</p>
      </>}
    </section>
  );
}

function Devices({ account, reload }: { account: Account; reload: () => void }) {
  const drop = useAction(async (id: string) => { await api("/api/account/remove", { id }); reload(); });
  return (
    <section className="card">
      <h2>Signed in</h2>
      <ErrorNote>{drop.error}</ErrorNote>
      <ul className="plain">{account.devices.map((d) => (
        <li key={d.id}><span><b>{d.name}</b><small>since {new Date(d.made * 1000).toLocaleDateString()}</small></span>
          <Button kind="quiet" icon={<Trash size={20} aria-label={`Sign out ${d.name}`} />} disabled={drop.busy} onClick={() => void drop.run(d.id)} /></li>))}
      </ul>
    </section>
  );
}

function Agent({ on, reload }: { on: boolean; reload: () => void }) {
  const [key, setKey] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const turn = useAction(async (v: boolean) => { setKey((await api<{ key: string | null }>("/api/account/agent", { on: v })).key); reload(); });
  const cmd = `claude mcp add --transport http printing ${location.origin}/mcp --header "Authorization: Bearer ${key}"`;
  return (
    <section className="card">
      <h2>Connect an agent</h2>
      <p className="soft">Lets Claude or another agent use {brand.name}'s tools over MCP. It can design, prepare and watch prints. It can't approve one: that is always your tap.</p>
      {key && <>
        <p>Run this where your agent lives. The key is shown only now.</p>
        <pre>{cmd}</pre>
        <div><Button icon={<Copy size={20} />} onClick={() => void navigator.clipboard?.writeText(cmd).then(() => setCopied(true))}>{copied ? "Copied" : "Copy"}</Button></div>
      </>}
      <ErrorNote>{turn.error}</ErrorNote>
      <div className="row">
        <Button kind={on ? "plain" : "main"} icon={<Robot size={20} />} busy={turn.busy} onClick={() => void turn.run(true)}>{on ? "Make a new key" : "Make a key"}</Button>
        {on && <Button kind="danger" onClick={() => void turn.run(false)}>Turn off</Button>}
      </div>
    </section>
  );
}

export default { id: "settings", title: "Settings", path: "/settings", icon: GearSix, Screen: Settings } satisfies Feature;
