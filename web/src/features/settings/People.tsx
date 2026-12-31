import { CaretRight, Copy, MagnifyingGlass, Plus, UserPlus, UsersThree } from "@phosphor-icons/react";
import { useForm } from "@tanstack/react-form";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { addPerson, removeRole, saveRole, setSignups, setStart, type Everyone, type Extra, type Has, type Member, type Role } from "../../lib/auth";
import { useAction } from "../../lib/hooks";
import { ago } from "../../lib/text";
import { RIGHTS } from "../../server/rights";
import { Button, Empty, ErrorNote, Field, Options, Sheet, Skeleton, Switch } from "../../ui";
import { Pane } from "./Frame";
import { ABOUT, may, people, roleName, said } from "./access";
import "./people.css";

export const PeopleSearch = z.object({ q: z.string().optional(), role: z.string().optional() }).catch({});
type Search = z.infer<typeof PeopleSearch>;
/** From this many people on, finding one needs help. */
const MANY = 4;

export const state = (p: Member) => p.blocked ? "Blocked" : !p.ready ? "Hasn't chosen a password yet" : p.seen ? `Here ${ago(new Date(p.seen).getTime() / 1000)}` : "Signed out";

export function People({ search }: { search: Search }) {
  const { data, error } = useQuery(people);
  return <Pane title="People"><ErrorNote>{error?.message}</ErrorNote>{data ? <><Everybody d={data} search={search} /><Roles d={data} /><Newcomers d={data} /></> : !error && <Skeleton rows={2} height={160} />}</Pane>;
}

function Everybody({ d, search: { q = "", role = "" } }: { d: Everyone; search: Search }) {
  const navigate = useNavigate();
  const show = (s: Search) => void navigate({ to: "/settings/people", search: { q: q || undefined, role: role || undefined, ...s }, replace: true, resetScroll: false });
  const [adding, setAdding] = useState(false);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const list = d.people.filter((p) => words.every((w) => `${p.name} ${p.email}`.toLowerCase().includes(w))
    && (!role || (role === "blocked" ? p.blocked : role === "waiting" ? !p.ready : role === "none" ? !p.role : p.role === role)));
  return (
    <section className="card" aria-label="People">
      {(d.people.length >= MANY || q || role) && <div className="people-pick">
        <div className="people-find"><MagnifyingGlass size={20} aria-hidden /><input type="search" aria-label="Search people" placeholder="Search" value={q} onChange={(e) => show({ q: e.target.value || undefined })} /></div>
        <select aria-label="Show" value={role} onChange={(e) => show({ role: e.target.value || undefined })}>
          <option value="">Everyone</option><option value="admin">Admins</option>{d.roles.map((r) => <option key={r.id} value={r.id}>{r.name}</option>)}
          <option value="none">No role</option><option value="waiting">No password yet</option><option value="blocked">Blocked</option></select>
      </div>}
      {list.length > 0 ? <ul className="people-list">{list.map((p) => (
        <li key={p.id}><Link to="/settings/people/$id" params={{ id: p.id }}>
          <span><b>{p.name}</b><small>{state(p)}</small></span>
          <span className="people-role">{roleName(d, p.role) ?? (p.extra.length ? "Own choice" : "No role")}{p.role && p.extra.length > 0 && ` +${p.extra.length}`}</span><CaretRight size={18} aria-hidden /></Link></li>))}</ul>
        : <Empty icon={<UsersThree aria-hidden />} title="Nobody like that" action={<Button onClick={() => show({ q: undefined, role: undefined })}>Show everyone</Button>} />}
      <div className="row"><Button icon={<UserPlus size={20} />} onClick={() => setAdding(true)}>Add someone</Button></div>
      {adding && <Add d={d} onClose={() => setAdding(false)} />}
    </section>
  );
}

/** A role, and what they may do on top of it. */
export function Access({ d, v, set }: { d: Everyone; v: Has; set: (h: Has) => void }) {
  const role = d.roles.find((r) => r.id === v.role), left = RIGHTS.filter((r) => !role?.may.includes(r));
  return <>
    <Options label="Role" tight value={v.role ?? "none"} onChange={(id) => set({ role: id === "none" ? null : id, extra: v.extra })}
      options={[{ value: "admin", label: "Admin", about: "Everything here: people, printers, keys, updates and all of the rest." }, ...d.roles.map((r) => ({ value: r.id, label: r.name, about: `${said(r.may)}.` })), { value: "none", label: "No role", about: "Only what you switch on for them." }]} />
    {v.role !== "admin" && left.length > 0 && <fieldset className="people-may"><legend>{role ? "Also allowed" : "Allowed"}</legend>
      {left.map((r) => <Right key={r} r={r} on={v.extra.includes(r)} set={(on) => set({ role: v.role, extra: on ? [...v.extra, r] : v.extra.filter((x) => x !== r) })} />)}</fieldset>}
  </>;
}
const Right = ({ r, on, set }: { r: Extra; on: boolean; set: (on: boolean) => void }) => <Switch label={ABOUT[r].label} help={ABOUT[r].help} checked={on} onChange={set} />;

/** There is no email to send it with, so the admin passes it on. */
export function JoinLink({ code, name }: { code: string; name: string }) {
  const url = `${location.origin}/welcome#join=${code}`;
  const [copied, setCopied] = useState(false);
  return <>
    <p>Send this link to {name}. It lets them choose a password, once, within a week.</p>
    <pre>{url}</pre>
    <Button kind="main" icon={<Copy size={20} />} onClick={() => void navigator.clipboard?.writeText(url).then(() => setCopied(true))}>{copied ? "Copied" : "Copy the link"}</Button>
  </>;
}

function Add({ d, onClose }: { d: Everyone; onClose: () => void }) {
  const qc = useQueryClient();
  const [made, setMade] = useState<{ code: string; name: string }>();
  const add = useAction(async (v: { name: string; email: string; has: Has }) => { setMade({ code: (await addPerson({ name: v.name, email: v.email, ...v.has })).code, name: v.name }); await qc.invalidateQueries(people); });
  const form = useForm({ defaultValues: { name: "", email: "", has: { role: d.start, extra: [] } as Has }, onSubmit: ({ value }) => add.run(value) });
  if (made) return <Sheet title={`${made.name} is added`} onClose={onClose}><JoinLink {...made} /></Sheet>;
  return (
    <Sheet title="Add someone" onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void form.handleSubmit(); }}>
        <form.Field name="name">{(f) => <Field label="Name">{(id) => <input id={id} type="text" required maxLength={60} autoFocus autoComplete="off" value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <form.Field name="email">{(f) => <Field label="Email" help="Only used to sign in. Nothing is sent to it.">{(id, h) => <input id={id} aria-describedby={h} type="email" required maxLength={200} autoComplete="off" value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <form.Field name="has">{(f) => <Access d={d} v={f.state.value} set={f.handleChange} />}</form.Field>
        <ErrorNote>{add.error}</ErrorNote>
        <Button kind="main" type="submit" busy={add.busy}>Add</Button>
      </form>
    </Sheet>
  );
}

function Roles({ d }: { d: Everyone }) {
  const [open, setOpen] = useState<Role | "new">();
  const count = (id: string) => { const n = d.people.filter((p) => p.role === id).length; return n === 1 ? "1 person" : `${n} people`; };
  return (
    <section className="card">
      <h2>Roles</h2>
      <ul className="people-list">
        {d.roles.map((r) => <li key={r.id}><button type="button" onClick={() => setOpen(r)}><span><b>{r.name}</b><small>{said(r.may)}</small></span><span className="people-role">{count(r.id)}</span><CaretRight size={18} aria-hidden /></button></li>)}
      </ul>
      <div className="row"><Button icon={<Plus size={20} />} onClick={() => setOpen("new")}>New role</Button></div>
      {open && <OneRole r={open === "new" ? undefined : open} count={open === "new" ? 0 : d.people.filter((p) => p.role === open.id).length} onClose={() => setOpen(undefined)} />}
    </section>
  );
}

function OneRole({ r, count, onClose }: { r?: Role; count: number; onClose: () => void }) {
  const qc = useQueryClient();
  const done = async () => { await qc.invalidateQueries(people); onClose(); };
  const save = useAction(async (v: { name: string; may: Extra[] }) => { await saveRole({ id: r?.id, ...v }); await done(); });
  const drop = useAction(async () => { await removeRole(r!.id); await done(); });
  const form = useForm({ defaultValues: { name: r?.name ?? "", may: r?.may ?? [] }, onSubmit: ({ value }) => save.run(value) });
  return (
    <Sheet title={r ? r.name : "New role"} onClose={onClose}>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void form.handleSubmit(); }}>
        <form.Field name="name">{(f) => <Field label="Name">{(id) => <input id={id} type="text" required maxLength={30} autoFocus={!r} autoComplete="off" value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <form.Field name="may">{(f) => <fieldset className="people-may"><legend>Allowed</legend>
          {RIGHTS.map((x) => <Right key={x} r={x} on={f.state.value.includes(x)} set={(on) => f.handleChange(on ? [...f.state.value, x] : f.state.value.filter((y) => y !== x))} />)}</fieldset>}</form.Field>
        {count > 0 && <p className="soft">{count === 1 ? "One person has" : `${count} people have`} this role. Saving changes what they can do at once.</p>}
        <ErrorNote>{save.error ?? drop.error}</ErrorNote>
        <div className="row"><Button kind="main" type="submit" busy={save.busy}>Save</Button>{r && <Button kind="danger" busy={drop.busy} onClick={() => void drop.run()}>Delete</Button>}</div>
      </form>
    </Sheet>
  );
}

function Newcomers({ d }: { d: Everyone }) {
  const qc = useQueryClient();
  const signups = useAction(async (on: boolean) => { await setSignups(on); await qc.invalidateQueries(people); });
  const start = useAction(async (id: string) => { await setStart(id || null); await qc.invalidateQueries(people); });
  return (
    <section className="card">
      <h2>New people</h2>
      <Switch label="Let anyone sign up" help="Anyone who can open this app can then make an account. They start with the role below." checked={d.signups} onChange={(on) => void signups.run(on)} />
      <Field label="They start as">{(id) => <select id={id} value={d.start ?? ""} disabled={start.busy} onChange={(e) => void start.run(e.target.value)}>{d.roles.map((r) => <option key={r.id} value={r.id}>{r.name}</option>)}<option value="">No role</option></select>}</Field>
      <ErrorNote>{signups.error ?? start.error}</ErrorNote>
    </section>
  );
}
