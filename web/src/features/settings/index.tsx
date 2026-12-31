import { DeviceMobile, DownloadSimple, ListBullets, Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useRouteContext, useRouter } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { z } from "zod";
import { load } from "../../lib/api";
import { changePassword, endSession, sessions, signOut, startPairing } from "../../lib/auth";
import { useAction, useMay } from "../../lib/hooks";
import { waiting } from "../../lib/install";
import { kept } from "../../lib/kept";
import { turnOff } from "../../lib/notify";
import { installed } from "../../lib/place";
import { Button, ErrorNote, Field, Page, Skeleton } from "../../ui";
import { Connect } from "../chat/Connect";
import { FindSettings } from "../find/Connect";
import { Memory } from "./Memory";
import { Kept } from "./Kept";
import { Agents, Outsider } from "./Agent";
import { Notifications } from "./Notifications";
import { Backups } from "./Backups";
import { People } from "./People";
import { Qr } from "./Qr";
import { Storage } from "./Storage";
import { Temporary } from "./Temporary";
import { TwoStep } from "./TwoStep";
import { Updates } from "./Updates";

const Account = z.object({
  agents: z.array(Outsider), phone_url: z.string().nullable(), container: z.boolean(),
});
type Account = z.infer<typeof Account>;

export function Settings() {
  const { data, error, refetch } = useQuery(load("/api/account", Account));
  const reload = () => void refetch();
  const may = useMay();
  return (
    <Page title="Settings" action={<Link to="/log" className="btn"><ListBullets size={20} aria-hidden /><span>Activity</span></Link>}>
      <ErrorNote>{error?.message}</ErrorNote>
      {!data ? <Skeleton height={160} /> : (
        <div className="split">
          <div className="stack">
            {may("admin") && <Updates />}
            {may("admin") && <People />}
            {may("admin") && <Connect />}
            {may("chat") && <Memory />}
            {may("admin") && <FindSettings />}
            <Agents list={data.agents} reload={reload} />
          </div>
          <div className="stack"><Notifications /><Phone account={data} /><Install /><Kept /><Me /><TwoStep /><Devices />{may("admin") && <Backups />}{may("admin") && <Storage />}<Temporary /></div>
        </div>
      )}
    </Page>
  );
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
        <ErrorNote>{add.error}</ErrorNote>
        <div><Button kind="main" icon={<DeviceMobile size={20} />} busy={add.busy} onClick={() => void add.run()}>Show the code</Button></div>
      </> : <>
        {base ? <><Qr text={`${base}/welcome#code=${code}`} label="QR code that signs a phone in" /><p className="soft">Scan with the phone's camera. Works once, for ten minutes.</p></>
          : <p className="soft">{account.container
            ? "Phones can't use this address. Open this page by the computer's own address, such as http://192.168.1.20:8765, and show the code there."
            : "Phones can't reach the app yet. Start it with --host 0.0.0.0 to open it to your home network."}</p>}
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

function Me() {
  const { me } = useRouteContext({ from: "/_app" });
  const router = useRouter();
  const qc = useQueryClient();
  const [open, setOpen] = useState(false);
  const [v, setV] = useState({ now: "", next: "" });
  const save = useAction(async () => { await changePassword(v.now, v.next); setOpen(false); setV({ now: "", next: "" }); });
  const leave = useAction(async () => { await turnOff().catch(() => {}); await signOut(); await kept.forget(); qc.clear(); await router.invalidate(); });
  const box = (k: keyof typeof v, label: string, help?: string) => <Field label={label} help={help}>{(id, h) =>
    <input id={id} aria-describedby={h} type="password" autoComplete={k === "now" ? "current-password" : "new-password"} required minLength={k === "next" ? 8 : undefined} value={v[k]} onChange={(e) => setV({ ...v, [k]: e.target.value })} />}</Field>;
  return (
    <section className="card">
      <h2>Your account</h2>
      <p>{me.name}<br /><span className="soft">{me.email}</span></p>
      {open && <form className="stack" onSubmit={(e) => { e.preventDefault(); void save.run(); }}>{box("now", "Current password")}{box("next", "New password, 8 characters or more")}
        <ErrorNote>{save.error}</ErrorNote><div className="row"><Button kind="main" type="submit" busy={save.busy}>Save</Button><Button kind="quiet" onClick={() => setOpen(false)}>Not now</Button></div></form>}
      {!open && <div className="row"><Button onClick={() => setOpen(true)}>Change password</Button><Button busy={leave.busy} onClick={() => void leave.run()}>Sign out</Button></div>}
    </section>
  );
}

/** Putting the app on a home screen differs per browser, so say what to press on this one. */
function Install() {
  const [ask, setAsk] = useState(waiting);
  useEffect(() => { const f = () => setAsk(waiting); addEventListener("installable", f); return () => removeEventListener("installable", f); }, []);
  if (installed()) return null;
  const ua = navigator.userAgent;
  const how = /iPhone|iPad/.test(ua) ? "In Safari, tap Share, then Add to Home Screen." : /Android/.test(ua) ? "In Chrome, open the menu, then Add to Home screen." : /Mac/.test(ua) && !/Chrome|Firefox/.test(ua) ? "In Safari, open the File menu, then Add to Dock." : "In Chrome or Edge, use the install button at the end of the address bar.";
  return (
    <section className="card">
      <h2>Install as an app</h2>
      {!ask && <p>{how}</p>}
      {ask ? <div><Button icon={<DownloadSimple size={20} />} onClick={() => void ask.prompt()}>Install</Button></div>
        : !isSecureContext && <p className="soft">Some browsers need an https address for this.</p>}
    </section>
  );
}
