import { CaretRight, DeviceMobile, DownloadSimple, Gift, ListBullets, Trash } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, Navigate, useRouteContext, useRouter } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";
import { z } from "zod";
import { load } from "../../lib/api";
import { changePassword, endSession, sessions, signOut, startPairing } from "../../lib/auth";
import { useAction, useMay } from "../../lib/hooks";
import { waiting } from "../../lib/install";
import { kept } from "../../lib/kept";
import { turnOff } from "../../lib/notify";
import { installed } from "../../lib/place";
import { browser } from "../../lib/text";
import { Button, ErrorNote, Field, Skeleton } from "../../ui";
import { Connect } from "../chat/Connect";
import { FindSettings } from "../find/Connect";
import { Memory } from "./Memory";
import { Kept } from "./Kept";
import { Agents, Outsider } from "./Agent";
import { Pane } from "./Frame";
import { Backups } from "./Backups";
import { People } from "./People";
import { Qr } from "./Qr";
import { Report } from "./Report";
import { Storage } from "./Storage";
import { Temporary } from "./Temporary";
import { TwoStep } from "./TwoStep";
import { Updates } from "./Updates";

const Account = z.object({
  agents: z.array(Outsider), phone_url: z.string().nullable(), container: z.boolean(),
});

const account = load("/api/account", Account);

/** What each section holds. Notifications has a page of its own (Notifications.tsx). */
export function SettingsSection({ section }: { section: string }) {
  const admin = useMay()("admin"), chat = useMay()("chat");
  if (section === "account") return <Pane title="Account"><Me /><TwoStep /></Pane>;
  if (section === "devices") return <Pane title="Devices"><Phone /><Install /><Devices /><Kept /></Pane>;
  if (section === "ai" && (admin || chat)) return <Pane title="AI and tools">{admin && <Connect />}{chat && <Memory />}{admin && <FindSettings />}</Pane>;
  if (section === "connections") return <Pane title="Connections"><MyAgents /></Pane>;
  if (section === "people" && admin) return <Pane title="People"><People /></Pane>;
  if (section === "system") return <Pane title="System">{admin && <><Updates /><Backups /><Storage /></>}<Temporary /></Pane>;
  if (section === "help") return <Pane title="Help"><Help /></Pane>;
  return <Navigate to="/settings" replace />;
}

function Help() {
  return (
    <nav className="card help-links" aria-label="Help">
      <Link to="/settings/activity"><ListBullets size={22} aria-hidden /><b>Activity</b><CaretRight size={18} aria-hidden /></Link>
      <Link to="/settings/whats-new"><Gift size={22} aria-hidden /><b>What's new</b><CaretRight size={18} aria-hidden /></Link>
      <Report />
    </nav>
  );
}

function MyAgents() {
  const { data, error, refetch } = useQuery(account);
  const reload = useCallback(() => void refetch(), [refetch]);
  return data ? <Agents list={data.agents} reload={reload} /> : error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton rows={1} height={160} />;
}

function Phone() {
  const { data } = useQuery(account);
  const [code, setCode] = useState<string | null>(null);
  const add = useAction(async () => setCode((await startPairing()).code));
  const local = ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);
  const base = data?.phone_url ?? (local ? null : location.origin);
  return (
    <section className="card">
      <h2>Add a phone</h2>
      {!code ? <>
        <ErrorNote>{add.error}</ErrorNote>
        <div><Button kind="main" icon={<DeviceMobile size={20} />} busy={add.busy} onClick={() => void add.run()}>Show the code</Button></div>
      </> : <>
        {base ? <><Qr text={`${base}/welcome#code=${code}`} label="QR code that signs a phone in" /><p className="soft">Scan with the phone's camera. Works once, for ten minutes.</p></>
          : <p className="soft">{data?.container
            ? "Phones can't use this address. Open this page by the computer's own address, such as http://192.168.1.20:8765, and show the code there."
            : "Phones can't reach the app yet. Start it with --host 0.0.0.0 to open it to your home network."}</p>}
      </>}
    </section>
  );
}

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
