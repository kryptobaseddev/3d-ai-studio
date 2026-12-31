import { Key, Prohibit, SignOut, Trash, UserCircle } from "@phosphor-icons/react";
import { useForm } from "@tanstack/react-form";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useRouteContext } from "@tanstack/react-router";
import { useState } from "react";
import { endLogin, passwordLink, removePerson, type Everyone, type Member } from "../../lib/auth";
import { useAction } from "../../lib/hooks";
import { ago } from "../../lib/text";
import { Button, Empty, ErrorNote, Field, Sheet, Skeleton } from "../../ui";
import { Pane } from "./Frame";
import { Access, JoinLink, state } from "./People";
import { loginsOf, people, useChange } from "./access";

/** One person: who they are, what they may do, where they are signed in. */
export function Person({ id }: { id: string }) {
  const { data, error } = useQuery(people);
  const p = data?.people.find((x) => x.id === id);
  if (!data) return <Pane title="People" up="people">{error ? <ErrorNote>{error.message}</ErrorNote> : <Skeleton rows={2} height={160} />}</Pane>;
  if (!p) return <Pane title="People" up="people"><Empty icon={<UserCircle aria-hidden />} title="That person is gone" /></Pane>;
  return <Pane title={p.name} up="people"><p className="soft">{state(p)}</p><Who p={p} /><May d={data} p={p} /><Logins p={p} /><End p={p} /></Pane>;
}

function Who({ p }: { p: Member }) {
  const change = useChange(p.id);
  const form = useForm({ defaultValues: { name: p.name, email: p.email }, onSubmit: ({ value }) => change.mutateAsync({ name: value.name.trim(), email: value.email.trim() }).then(() => form.reset(value), () => {}) });
  return (
    <form className="card" onSubmit={(e) => { e.preventDefault(); void form.handleSubmit(); }}>
      <form.Field name="name">{(f) => <Field label="Name">{(id) => <input id={id} type="text" required maxLength={60} autoComplete="off" value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
      <form.Field name="email">{(f) => <Field label="Email">{(id) => <input id={id} type="email" required maxLength={200} autoComplete="off" value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
      <ErrorNote>{change.error?.message}</ErrorNote>
      <form.Subscribe selector={(s) => !s.isDefaultValue}>{(other) => other && <div className="row"><Button kind="main" type="submit" busy={change.isPending}>Save</Button><Button kind="quiet" onClick={() => form.reset()}>Undo</Button></div>}</form.Subscribe>
    </form>
  );
}

function May({ d, p }: { d: Everyone; p: Member }) {
  const { me } = useRouteContext({ from: "/_app" });
  const change = useChange(p.id);
  // the same for everyone who opens this page: nobody can take the first account's role, or their own
  if (p.fixed || p.id === me.id) return <section className="card"><h2>Role</h2><p>Admin{p.fixed ? ". This account always stays one." : ". Another admin can change that."}</p></section>;
  return <section className="card"><Access d={d} v={p} set={(h) => change.mutate(h)} /><ErrorNote>{change.error?.message}</ErrorNote></section>;
}

function Logins({ p }: { p: Member }) {
  const { me } = useRouteContext({ from: "/_app" });
  const { data, error, refetch } = useQuery(loginsOf(p.id));
  const end = useAction(async (login?: string) => { await endLogin(p.id, login); await refetch(); });
  const can = !p.fixed || p.id === me.id;
  const others = data?.filter((l) => l.id !== me.session) ?? [];
  return (
    <section className="card">
      <h2>Signed in on</h2>
      <ErrorNote>{end.error ?? error?.message}</ErrorNote>
      {!data ? !error && <Skeleton rows={1} /> : !data.length ? <p className="soft">Nowhere right now.</p> : <ul className="plain">{data.map((l) => (
        <li key={l.id}><span><b>{l.on}</b><small>{l.id === me.session ? "This one" : `Used ${ago(new Date(l.seen).getTime() / 1000)}`}</small></span>
          {can && l.id !== me.session && <Button kind="quiet" icon={<SignOut size={20} aria-label={`Sign out ${l.on}`} />} disabled={end.busy} onClick={() => void end.run(l.id)} />}</li>))}</ul>}
      {can && p.id !== me.id && others.length > 1 && <div className="row"><Button busy={end.busy} onClick={() => void end.run()}>Sign out everywhere</Button></div>}
    </section>
  );
}

function End({ p }: { p: Member }) {
  const { me } = useRouteContext({ from: "/_app" });
  const qc = useQueryClient(), navigate = useNavigate();
  const change = useChange(p.id);
  const [code, setCode] = useState<string>(), [sure, setSure] = useState(false);
  const link = useAction(async () => setCode((await passwordLink(p.id)).code));
  const remove = useAction(async () => { await removePerson(p.id); await navigate({ to: "/settings/people", replace: true }); await qc.invalidateQueries(people); });
  const mine = p.id === me.id;
  if (p.fixed && !mine) return null;
  return (
    <section className="card">
      <h2>Account</h2>
      <ErrorNote>{link.error ?? change.error?.message}</ErrorNote>
      <div className="row">
        <Button icon={<Key size={20} />} busy={link.busy} onClick={() => void link.run()}>{p.ready ? "New password link" : "Link to choose a password"}</Button>
        {!mine && !p.fixed && <Button icon={<Prohibit size={20} />} busy={change.isPending} aria-pressed={p.blocked} onClick={() => change.mutate({ blocked: !p.blocked })}>{p.blocked ? "Unblock" : "Block"}</Button>}
        {!mine && !p.fixed && <Button kind="danger" icon={<Trash size={20} />} onClick={() => setSure(true)}>Remove</Button>}
      </div>
      {code && <Sheet title="A new password" onClose={() => setCode(undefined)}><JoinLink code={code} name={p.name} /></Sheet>}
      {sure && <Sheet title={`Remove ${p.name}?`} onClose={() => setSure(false)}>
        <p>Their account, chats, prints, agents and everything they haven't shared are deleted for good. What they shared stays, under your account. To keep it all, block {p.name} instead: that signs them out and stops their agents.</p>
        <ErrorNote>{remove.error}</ErrorNote>
        <div className="row"><Button kind="danger" busy={remove.busy} onClick={() => void remove.run()}>Remove for good</Button><Button onClick={() => setSure(false)}>Keep</Button></div>
      </Sheet>}
    </section>
  );
}
