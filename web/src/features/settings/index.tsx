import { Copy, DeviceMobile, DownloadSimple, Robot, Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouteContext, useRouter } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { encode } from "uqr";
import { z } from "zod";
import { api, brand, load } from "../../lib/api";
import { changePassword, endSession, sessions, signOut, startPairing } from "../../lib/auth";
import { useAction } from "../../lib/hooks";
import { waiting } from "../../lib/install";
import { Button, ErrorNote, Field, Page, Skeleton } from "../../ui";
import { Connect } from "../chat/Connect";
import { FindSettings } from "../find/Connect";

const Account = z.object({
  agent: z.boolean(), phone_url: z.string().nullable(), container: z.boolean(),
});
type Account = z.infer<typeof Account>;

export function Settings() {
  const { data, error, refetch } = useQuery(load("/api/account", Account));
  const reload = () => void refetch();
  return (
    <Page title="Settings">
      <ErrorNote>{error?.message}</ErrorNote>
      {!data ? <Skeleton height={160} /> : (
        <div className="split">
          <div className="stack">
            <Connect />
            <FindSettings />
            <Agent on={data.agent} reload={reload} />
          </div>
          <div className="stack"><Phone account={data} /><Install /><Me /><Devices /></div>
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
  const add = useAction(async () => setCode((await startPairing()).code));
  const local = ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);
  const base = account.phone_url ?? (local ? null : location.origin);
  return (
    <section className="card">
      <h2>Add a phone</h2>
      {!code ? <>
        <p className="soft">Scan a code with the phone's camera and it is signed in. No typing.</p>
        <ErrorNote>{add.error}</ErrorNote>
        <div><Button kind="main" icon={<DeviceMobile size={20} />} busy={add.busy} onClick={() => void add.run()}>Show the code</Button></div>
      </> : <>
        {base ? <><Qr text={`${base}/welcome#code=${code}`} /><p className="soft">Point the phone's camera here. The phone must be on the same network as this app.</p></>
          : <p className="soft">{account.container
            ? "Phones can't reach the app yet. Set APP_BIND=0.0.0.0 and STUDIO3D_URL to this computer's address in the .env file, then restart it."
            : "Phones can't reach the app yet. Start it with --host 0.0.0.0 to open it to your home network."}</p>}
        <p className="soft">The code works once, for ten minutes.</p>
      </>}
    </section>
  );
}

const browser = (ua: string | null | undefined) => {
  const a = ua ?? "";
  const what = /iPhone/.test(a) ? "iPhone" : /iPad/.test(a) ? "iPad" : /Android/.test(a) ? "Android" : /Mac/.test(a) ? "Mac" : /Windows/.test(a) ? "Windows PC" : "Computer";
  return `${what}, ${/Firefox/.test(a) ? "Firefox" : /Edg/.test(a) ? "Edge" : /Chrome|CriOS/.test(a) ? "Chrome" : "Safari"}`;
};

function Devices() {
  const { me } = useRouteContext({ from: "/_app" });
  const { data, error, refetch } = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const drop = useAction(async (token: string) => { await endSession(token); await refetch(); });
  return (
    <section className="card">
      <h2>Where you are signed in</h2>
      <ErrorNote>{drop.error ?? error?.message}</ErrorNote>
      <ul className="plain">{data?.map((d) => (
        <li key={d.id}><span><b>{browser(d.userAgent)}</b><small>{d.id === me.session ? "This one" : `Since ${new Date(d.createdAt).toLocaleDateString()}`}</small></span>
          {d.id !== me.session && <Button kind="quiet" icon={<Trash size={20} aria-label={`Sign out ${browser(d.userAgent)}`} />} disabled={drop.busy} onClick={() => void drop.run(d.token)} />}</li>))}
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

function Me() {
  const { me } = useRouteContext({ from: "/_app" });
  const router = useRouter();
  const qc = useQueryClient();
  const [open, setOpen] = useState(false);
  const [v, setV] = useState({ now: "", next: "" });
  const save = useAction(async () => { await changePassword(v.now, v.next); setOpen(false); setV({ now: "", next: "" }); });
  const leave = useAction(async () => { await signOut(); qc.clear(); await router.invalidate(); });
  const box = (k: keyof typeof v, label: string, help?: string) => <Field label={label} help={help}>{(id, h) =>
    <input id={id} aria-describedby={h} type="password" autoComplete={k === "now" ? "current-password" : "new-password"} required minLength={k === "next" ? 8 : undefined} value={v[k]} onChange={(e) => setV({ ...v, [k]: e.target.value })} />}</Field>;
  return (
    <section className="card">
      <h2>Your account</h2>
      <p>{me.name}<br /><span className="soft">{me.email}</span></p>
      {open && <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>{box("now", "Current password")}{box("next", "New password", "At least 8 characters.")}
        <ErrorNote>{save.error}</ErrorNote><div className="row"><Button kind="main" type="submit" busy={save.busy}>Save</Button><Button kind="quiet" onClick={() => setOpen(false)}>Not now</Button></div></form>}
      {!open && <div className="row"><Button onClick={() => setOpen(true)}>Change password</Button><Button busy={leave.busy} onClick={() => void leave.run()}>Sign out</Button></div>}
    </section>
  );
}

/** Putting the app on a home screen differs per browser, so say what to press on this one. */
function Install() {
  const [ask, setAsk] = useState(waiting);
  useEffect(() => { const f = () => setAsk(waiting); addEventListener("installable", f); return () => removeEventListener("installable", f); }, []);
  if (matchMedia("(display-mode: standalone)").matches) return null;
  const ua = navigator.userAgent;
  const how = /iPhone|iPad/.test(ua) ? "In Safari, tap Share, then Add to Home Screen." : /Android/.test(ua) ? "In Chrome, open the menu, then Add to Home screen." : /Mac/.test(ua) && !/Chrome|Firefox/.test(ua) ? "In Safari, open the File menu, then Add to Dock." : "In Chrome or Edge, use the install button at the end of the address bar.";
  return (
    <section className="card">
      <h2>Keep it as an app</h2>
      <p className="soft">It gets its own icon and opens without the browser around it.{!ask && ` ${how}`}</p>
      {ask ? <div><Button icon={<DownloadSimple size={20} />} onClick={() => void ask.prompt()}>Install</Button></div>
        : !isSecureContext && <p className="soft">On this address some browsers only make a shortcut. The full app needs a secure (https) address.</p>}
    </section>
  );
}
