import { useEffect, useRef, useState } from "react";
import { api, brand } from "./lib/api";
import { useAction } from "./lib/hooks";
import { Button, ErrorNote, Field } from "./ui";

const device = () => {
  const ua = navigator.userAgent;
  const what = /iPhone/.test(ua) ? "iPhone" : /iPad/.test(ua) ? "iPad" : /Android/.test(ua) ? "Android" : /Mac/.test(ua) ? "Mac" : /Windows/.test(ua) ? "Windows PC" : "Computer";
  return `${what}, ${/Firefox/.test(ua) ? "Firefox" : /Edg/.test(ua) ? "Edge" : /Chrome|CriOS/.test(ua) ? "Chrome" : "Safari"}`;
};

/** First visit: choose a password. Later visits: type it. A QR code from Settings skips both. */
export function SignIn({ isNew, hasPassword, done }: { isNew: boolean; hasPassword: boolean; done: () => void }) {
  // The QR code's link carries its code after #, which browsers never send to a server.
  const [linked] = useState(() => new URLSearchParams(location.hash.slice(1)).get("code") ?? "");
  const [byCode, setByCode] = useState(!isNew && !hasPassword);
  const [text, setText] = useState("");
  const once = useRef(false);
  const { run, busy, error } = useAction(async (body: Record<string, unknown>) => { await api("/api/session", { ...body, device: device() }); done(); });
  useEffect(() => {
    if (!linked || once.current) return;
    once.current = true;
    history.replaceState(history.state, "", location.pathname + location.search);
    void run({ code: linked });
  });
  const swap = () => { setByCode(!byCode); setText(""); };
  return (
    <main className="alone">
      <img src="/icon.svg" alt="" width={56} height={56} />
      <h1>{isNew ? `Welcome to ${brand.name}` : brand.name}</h1>
      {isNew && <p className="soft">Choose a password to keep your printers private. You will use it once on each phone or computer.</p>}
      <form onSubmit={(e) => { e.preventDefault(); void run(byCode ? { code: text } : { password: text, ...(isNew && { new: true }) }); }}>
        {byCode
          ? <Field key="code" label="One-time code" help={hasPassword ? "From Settings, Add a phone, on a device that is already signed in." : "From Settings, Add a phone, on a device that is already signed in. You can also double-click Open the app on the computer that runs it."}>
            {(id, h) => <input id={id} aria-describedby={h} className="code" value={text} onChange={(e) => setText(e.target.value)} placeholder="ABCD-2345" autoCapitalize="characters" autoCorrect="off" autoComplete="one-time-code" spellCheck={false} required />}</Field>
          : <Field key="word" label={isNew ? "New password" : "Password"} help={isNew ? "At least 8 characters." : undefined}>
            {(id, h) => <input id={id} aria-describedby={h} type="password" value={text} onChange={(e) => setText(e.target.value)} minLength={isNew ? 8 : undefined} autoComplete={isNew ? "new-password" : "current-password"} autoFocus required />}</Field>}
        <ErrorNote>{error}</ErrorNote>
        <Button kind="main" type="submit" busy={busy}>{isNew ? "Start" : "Sign in"}</Button>
        {hasPassword && <Button kind="quiet" onClick={swap}>{byCode ? "Use the password" : "Use a one-time code"}</Button>}
      </form>
    </main>
  );
}
