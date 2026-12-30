import { useRouteContext, useRouter } from "@tanstack/react-router";
import { useState } from "react";
import { giveCode, startTwoStep, stopTwoStep } from "../../lib/auth";
import { useAction } from "../../lib/hooks";
import { Button, ErrorNote, Field } from "../../ui";
import { Qr } from "./Qr";

/** Signing in with a password and a code from the person's phone. */
export function TwoStep() {
  const { me } = useRouteContext({ from: "/_app" });
  const router = useRouter();
  const [open, setOpen] = useState(false);
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [setup, setSetup] = useState<{ totpURI: string; backupCodes: string[] }>();
  const close = () => { setOpen(false); setPassword(""); setCode(""); setSetup(undefined); };
  const next = useAction(async () => {
    if (setup) await giveCode(code);
    else if (me.twoStep) await stopTwoStep(password);
    else { setSetup(await startTwoStep(password)); setPassword(""); return; }
    close(); await router.invalidate();
  });
  return (
    <section className="card">
      <h2>Two-step sign-in</h2>
      {!open ? <><p>{me.twoStep ? "On. Signing in needs your password and a code from your phone." : "Off"}</p><div><Button onClick={() => setOpen(true)}>{me.twoStep ? "Turn off" : "Turn on"}</Button></div></> : (
        <form className="stack" onSubmit={(e) => { e.preventDefault(); void next.run(); }}>
          {!setup ? <Field label="Your password">{(id, h) => <input id={id} aria-describedby={h} type="password" autoComplete="current-password" required value={password} onChange={(e) => setPassword(e.target.value)} />}</Field> : <>
            <Qr text={setup.totpURI} label="QR code for an authenticator app" />
            <p>Scan this with your authenticator app or your phone's camera. <a href={setup.totpURI}>On this phone? Open it here.</a></p>
            <div><b>Backup codes</b><p className="soft">Keep these somewhere safe. Each works once if you lose your phone.</p><p className="backup">{setup.backupCodes.map((c) => <code key={c}>{c}</code>)}</p></div>
            <Field label="The 6-digit code it shows">{(id, h) => <input id={id} aria-describedby={h} inputMode="numeric" autoComplete="one-time-code" pattern="[0-9 ]{6,7}" required value={code} onChange={(e) => setCode(e.target.value)} />}</Field></>}
          <ErrorNote>{next.error}</ErrorNote>
          <div className="row"><Button kind="main" type="submit" busy={next.busy}>{setup ? "Turn on" : me.twoStep ? "Turn off" : "Next"}</Button><Button kind="quiet" onClick={close}>Not now</Button></div>
        </form>)}
    </section>
  );
}
