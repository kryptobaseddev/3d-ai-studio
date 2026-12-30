import { useForm } from "@tanstack/react-form";
import { createFileRoute, redirect, useRouter } from "@tanstack/react-router";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { z } from "zod";
import { brand } from "../lib/api";
import { finishPairing, giveCode, join, signIn, signUp } from "../lib/auth";
import { useAction } from "../lib/hooks";
import { getMe } from "../server/me";
import { Button, ErrorNote, Field } from "../ui";

const inside = (to: string | undefined) => (to?.startsWith("/") && !/^\/[/\\]/.test(to) ? to : "/");

/** The front door. The first visitor makes the first account; after that it signs people in, and takes new ones if an admin allows it. */
export const Route = createFileRoute("/welcome")({
  validateSearch: z.object({ to: z.string().optional() }),
  loaderDeps: ({ search }) => search,
  loader: async ({ deps }) => { const me = await getMe(); if (me.user) throw redirect({ href: inside(deps.to) }); return { owned: me.owned, signups: me.signups }; },
  component: Welcome,
});

/** The frame of every sign-in page: name on top, and a picture beside it where there is room. */
const Front = ({ title, children }: { title: string; children?: ReactNode }) => (
  <main className="welcome"><div className="alone">
    <div className="brand"><img src="/icon.svg" alt="" width={36} height={36} />{brand.name}</div>
    <h1>{title}</h1>
    {children}
  </div></main>
);

function Welcome() {
  const { owned, signups } = Route.useLoaderData();
  const [fresh, setFresh] = useState(!owned);           // making an account, not signing in
  const [link, setLink] = useState<string>();             // from an admin: this person chooses a password
  const { to } = Route.useSearch();
  const router = useRouter();
  const enter = async () => { await router.invalidate(); await router.navigate({ href: inside(to), replace: true }); };
  const go = useAction(async (v: { name: string; email: string; password: string }) => {
    if (!fresh) return (await signIn(v)) ? setSecond(true) : enter();
    await signUp(v);
    if (owned) return enter();
    await router.navigate({ to: "/setup", replace: true });
  });
  const choose = useAction(async (password: string) => {
    const r = await join(link!, password);
    if (!r.signIn) return enter();
    form.setFieldValue("email", r.email); form.setFieldValue("password", ""); setLink(undefined);
  });
  const [second, setSecond] = useState(false);
  const [code, setCode] = useState("");
  const check = useAction(async () => { await giveCode(code); await enter(); });
  const pair = useAction(async (code: string) => { await finishPairing(code); await enter(); });
  // the QR code in Settings carries its code after #, which browsers never send to a server
  const once = useRef(false);
  const [joining, setJoining] = useState(false);
  useEffect(() => {
    const given = new URLSearchParams(location.hash.slice(1)), code = given.get("code"), invited = given.get("join");
    if (invited) { setLink(invited); history.replaceState(history.state, "", location.pathname + location.search); return; }
    if (!code || once.current) return;
    once.current = true; setJoining(true);
    history.replaceState(history.state, "", location.pathname + location.search);
    void pair.run(code).finally(() => setJoining(false));
  });
  const form = useForm({ defaultValues: { name: "", email: "", password: "" }, onSubmit: ({ value }) => go.run({ ...value, name: value.name.trim() || "Me", email: value.email.trim() }) });
  if (joining) return <Front title="Signing you in" />;
  if (link) return (
    <Front title="Choose a password">
      <form method="post" onSubmit={(e) => { e.preventDefault(); void choose.run(form.state.values.password); }}>
        <form.Field name="password">{(f) => <Field label="Password, 8 characters or more">{(id) => <input id={id} name="password" type="password" minLength={8} autoComplete="new-password" required value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <ErrorNote>{choose.error}</ErrorNote>
        <Button kind="main" type="submit" busy={choose.busy}>Save and sign in</Button>
      </form>
    </Front>
  );
  if (second) return (
    <Front title="Enter your code">
      <form method="post" onSubmit={(e) => { e.preventDefault(); void check.run(); }}>
        <Field label="Code from your authenticator app" help="Lost your phone? Type one of your backup codes instead.">{(id, h) =>
          <input id={id} aria-describedby={h} autoFocus autoComplete="one-time-code" autoCapitalize="off" spellCheck={false} required value={code} onChange={(e) => setCode(e.target.value)} />}</Field>
        <ErrorNote>{check.error}</ErrorNote>
        <Button kind="main" type="submit" busy={check.busy}>Sign in</Button>
        <Button kind="quiet" onClick={() => { setSecond(false); setCode(""); }}>Back</Button>
      </form>
    </Front>
  );
  return (
    <Front title={fresh ? `Welcome to ${brand.name}` : "Welcome back"}>
      <form method="post" onSubmit={(e) => { e.preventDefault(); void form.handleSubmit(); }}>
        {fresh && <form.Field name="name">{(f) => <Field label="Your name">{(id) => <input id={id} name="name" autoComplete="name" required value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>}
        <form.Field name="email">{(f) => <Field label="Email">{(id, h) => <input id={id} aria-describedby={h} name="email" type="email" autoComplete="username" required value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <form.Field name="password">{(f) => <Field label={!fresh ? "Password" : "Password, 8 characters or more"}>{(id, h) => <input id={id} aria-describedby={h} name="password" type="password" minLength={fresh ? 8 : undefined} autoComplete={!fresh ? "current-password" : "new-password"} required value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <ErrorNote>{go.error ?? pair.error}</ErrorNote>
        <Button kind="main" type="submit" busy={go.busy}>{fresh ? "Create my account" : "Sign in"}</Button>
        {owned && signups && <Button kind="quiet" onClick={() => setFresh(!fresh)}>{fresh ? "I have an account" : "Create an account"}</Button>}
      </form>
    </Front>
  );
}
