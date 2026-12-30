import { useForm } from "@tanstack/react-form";
import { createFileRoute, redirect, useRouter } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { z } from "zod";
import { brand } from "../lib/api";
import { finishPairing, signIn, signUp } from "../lib/auth";
import { useAction } from "../lib/hooks";
import { getMe } from "../server/me";
import { Button, ErrorNote, Field } from "../ui";

const inside = (to: string | undefined) => (to?.startsWith("/") && !/^\/[/\\]/.test(to) ? to : "/");

/** The front door. The first visitor makes the owner's account; after that it only signs people in. */
export const Route = createFileRoute("/welcome")({
  validateSearch: z.object({ to: z.string().optional() }),
  loaderDeps: ({ search }) => search,
  loader: async ({ deps }) => { const me = await getMe(); if (me.user) throw redirect({ href: inside(deps.to) }); return { owned: me.owned }; },
  component: Welcome,
});

function Welcome() {
  const { owned } = Route.useLoaderData();
  const { to } = Route.useSearch();
  const router = useRouter();
  const enter = async () => { await router.invalidate(); await router.navigate({ href: inside(to), replace: true }); };
  const go = useAction(async (v: { name: string; email: string; password: string }) => { if (owned) { await signIn(v); return enter(); } await signUp(v); await router.navigate({ to: "/setup", replace: true }); });
  const pair = useAction(async (code: string) => { await finishPairing(code); await enter(); });
  // the QR code in Settings carries its code after #, which browsers never send to a server
  const once = useRef(false);
  const [joining, setJoining] = useState(false);
  useEffect(() => {
    const code = new URLSearchParams(location.hash.slice(1)).get("code");
    if (!code || once.current) return;
    once.current = true; setJoining(true);
    history.replaceState(history.state, "", location.pathname + location.search);
    void pair.run(code).finally(() => setJoining(false));
  });
  const form = useForm({ defaultValues: { name: "", email: "", password: "" }, onSubmit: ({ value }) => go.run({ ...value, name: value.name.trim() || "Me", email: value.email.trim() }) });
  if (joining) return <main className="alone"><img src="/icon.svg" alt="" width={56} height={56} /><h1>Signing you in</h1></main>;
  return (
    <main className="alone">
      <img src="/icon.svg" alt="" width={56} height={56} />
      <h1>{owned ? "Welcome back" : `Welcome to ${brand.name}`}</h1>
      <p className="soft">{owned ? "Sign in to your printers and prints." : "Make your account. It lives on your own machine, and only you can get in."}</p>
      <form method="post" onSubmit={(e) => { e.preventDefault(); void form.handleSubmit(); }}>
        {!owned && <form.Field name="name">{(f) => <Field label="Your name">{(id) => <input id={id} name="name" autoComplete="name" required value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>}
        <form.Field name="email">{(f) => <Field label="Email" help={owned ? undefined : "Only used to sign in. Nothing is sent to it."}>{(id, h) => <input id={id} aria-describedby={h} name="email" type="email" autoComplete="username" required value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <form.Field name="password">{(f) => <Field label="Password" help={owned ? undefined : "At least 8 characters."}>{(id, h) => <input id={id} aria-describedby={h} name="password" type="password" minLength={owned ? undefined : 8} autoComplete={owned ? "current-password" : "new-password"} required value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <ErrorNote>{go.error ?? pair.error}</ErrorNote>
        <Button kind="main" type="submit" busy={go.busy}>{owned ? "Sign in" : "Create my account"}</Button>
      </form>
    </main>
  );
}
