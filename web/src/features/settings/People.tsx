import { CaretRight, Copy, UserPlus } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { addPerson, changePerson, listPeople, passwordLink, removePerson, setSignups, type Member } from "../../lib/auth";
import { useAction } from "../../lib/hooks";
import { ago } from "../../lib/text";
import { Button, ErrorNote, Field, Sheet, Skeleton, Switch } from "../../ui";

const RIGHTS = [
  { key: "prints", label: "Use the printers", help: "Start, pause and cancel prints, see the camera, and change filament and saved settings. The printers and filament are shared by everyone." },
  { key: "chat", label: "Use Claude", help: "Every message is paid for with the app's Claude key." },
  { key: "credits", label: "Spend Meshy credits", help: "They still have to say yes each time, unless they let one of their agents do it." },
  { key: "admin", label: "Admin", help: "Can do everything here: people, printers, keys and all of the above." },
] as const;
type Rights = Record<(typeof RIGHTS)[number]["key"], boolean>;
const NONE: Rights = { prints: false, chat: false, credits: false, admin: false };
const people = { queryKey: ["people"], queryFn: listPeople };

const about = (p: Member) => p.blocked ? "Blocked" : !p.ready ? "Hasn't chosen a password yet" : p.admin ? "Admin" : RIGHTS.filter((r) => p[r.key]).map((r) => r.label.replace(/^(Use the|Use|Spend) /, "")).map((s) => s[0]!.toUpperCase() + s.slice(1)).join(", ") || "Designs only";

export function People() {
  const qc = useQueryClient();
  const { data, error } = useQuery(people);
  const [open, setOpen] = useState<string>();
  const signups = useAction(async (on: boolean) => { await setSignups(on); await qc.invalidateQueries(people); });
  const who = data?.people.find((p) => p.id === open);
  return (
    <section className="card">
      <h2>People</h2>
      <ErrorNote>{signups.error ?? error?.message}</ErrorNote>
      {!data ? !error && <Skeleton rows={1} /> : <>
        <ul className="plain">{data.people.map((p) => (
          <li key={p.id}><button type="button" className="person" onClick={() => setOpen(p.id)}><span><b>{p.name}</b><small>{about(p)}</small></span><CaretRight size={20} aria-hidden /></button></li>))}</ul>
        <Switch label="Let anyone sign up" help="Anyone who can open this app can then make an account. A new account can only design until you allow more." checked={data.signups} onChange={(on) => void signups.run(on)} />
        <div className="row"><Button icon={<UserPlus size={20} />} onClick={() => setOpen("new")}>Add someone</Button></div>
      </>}
      {open === "new" && <Add onClose={() => setOpen(undefined)} />}
      {who && <Person key={who.id} p={who} onClose={() => setOpen(undefined)} />}
    </section>
  );
}

function Switches({ v, set }: { v: Rights; set: (r: Partial<Rights>) => void }) {
  return <>{RIGHTS.filter((r) => r.key === "admin" || !v.admin).map((r) => <Switch key={r.key} label={r.label} help={r.help} checked={v[r.key]} onChange={(on) => set({ [r.key]: on })} />)}</>;
}

/** There is no email to send it with, so the admin passes it on. */
function Link({ code, name }: { code: string; name: string }) {
  const url = `${location.origin}/welcome#join=${code}`;
  const [copied, setCopied] = useState(false);
  return <>
    <p>Send this link to {name}. It lets them choose a password, once, within a week.</p>
    <pre>{url}</pre>
    <Button kind="main" icon={<Copy size={20} />} onClick={() => void navigator.clipboard?.writeText(url).then(() => setCopied(true))}>{copied ? "Copied" : "Copy the link"}</Button>
  </>;
}

function Add({ onClose }: { onClose: () => void }) {
  const qc = useQueryClient();
  const [v, setV] = useState({ name: "", email: "", ...NONE });
  const [code, setCode] = useState<string>();
  const add = useAction(async () => { setCode((await addPerson(v)).code); await qc.invalidateQueries(people); });
  if (code) return <Sheet title={`${v.name} is added`} onClose={onClose}><Link code={code} name={v.name} /></Sheet>;
  return (
    <Sheet title="Add someone" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void add.run(); }}>
        <Field label="Name">{(id) => <input id={id} type="text" required maxLength={60} autoFocus autoComplete="off" value={v.name} onChange={(e) => setV({ ...v, name: e.target.value })} />}</Field>
        <Field label="Email" help="Only used to sign in. Nothing is sent to it.">{(id, h) => <input id={id} aria-describedby={h} type="email" required maxLength={200} autoComplete="off" value={v.email} onChange={(e) => setV({ ...v, email: e.target.value })} />}</Field>
        <Switches v={v} set={(r) => setV({ ...v, ...r })} />
        <ErrorNote>{add.error}</ErrorNote>
        <Button kind="main" type="submit" busy={add.busy}>Add</Button>
      </form>
    </Sheet>
  );
}

function Person({ p, onClose }: { p: Member; onClose: () => void }) {
  const qc = useQueryClient();
  const again = () => qc.invalidateQueries(people);
  const [name, setName] = useState(p.name), [email, setEmail] = useState(p.email);
  const [code, setCode] = useState<string>();
  const [sure, setSure] = useState(false);
  const change = useAction(async (v: Partial<Member>) => { await changePerson({ id: p.id, ...v }); await again(); });
  const link = useAction(async () => setCode((await passwordLink(p.id)).code));
  const remove = useAction(async () => { await removePerson(p.id); await again(); onClose(); });
  if (code) return <Sheet title="A new password" onClose={onClose}><Link code={code} name={p.name} /></Sheet>;
  if (sure) return (
    <Sheet title={`Remove ${p.name}?`} onClose={onClose}>
      <p>Their account, chats, prints, agents and everything they haven't shared are deleted for good. What they shared stays, under your account. To keep it all, block {p.name} instead.</p>
      <ErrorNote>{remove.error}</ErrorNote>
      <div className="row"><Button kind="danger" busy={remove.busy} onClick={() => void remove.run()}>Remove for good</Button><Button onClick={() => setSure(false)}>Keep</Button></div>
    </Sheet>
  );
  return (
    <Sheet title={p.name} onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void change.run({ name, email }); }}>
        <Field label="Name">{(id) => <input id={id} type="text" required maxLength={60} autoComplete="off" value={name} onChange={(e) => setName(e.target.value)} />}</Field>
        <Field label="Email">{(id) => <input id={id} type="email" required maxLength={200} autoComplete="off" value={email} onChange={(e) => setEmail(e.target.value)} />}</Field>
        {(name !== p.name || email !== p.email) && <div className="row"><Button kind="main" type="submit" busy={change.busy}>Save</Button></div>}
      </form>
      {!p.first && <Switches v={p} set={(r) => void change.run(r)} />}
      {!p.first && <Switch label="Blocked" help="Signs them out everywhere and stops their agents. Nothing of theirs is deleted." checked={p.blocked} onChange={(blocked) => void change.run({ blocked })} />}
      <ErrorNote>{change.error ?? link.error}</ErrorNote>
      {p.seen && <p className="soft">Last here {ago(new Date(p.seen).getTime() / 1000)}</p>}
      <div className="row"><Button busy={link.busy} onClick={() => void link.run()}>Link to a new password</Button>{!p.first && <Button kind="danger" onClick={() => setSure(true)}>Remove</Button>}</div>
    </Sheet>
  );
}
