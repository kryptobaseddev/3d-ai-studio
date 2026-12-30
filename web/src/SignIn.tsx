import { useEffect, useRef, useState } from "react";
import { api, brand } from "./lib/api";
import { useAction } from "./lib/hooks";
import { Button, ErrorNote, Field } from "./ui";

const device = () => {
  const ua = navigator.userAgent;
  const what = /iPhone/.test(ua) ? "iPhone" : /iPad/.test(ua) ? "iPad" : /Android/.test(ua) ? "Android" : /Mac/.test(ua) ? "Mac" : /Windows/.test(ua) ? "Windows PC" : "Computer";
  return `${what}, ${/Firefox/.test(ua) ? "Firefox" : /Edg/.test(ua) ? "Edge" : /Chrome|CriOS/.test(ua) ? "Chrome" : "Safari"}`;
};

export function SignIn({ done }: { done: () => void }) {
  // A link from the QR code carries the code after #, which browsers never send to a server.
  const [linked] = useState(() => new URLSearchParams(location.hash.slice(1)).get("code") ?? "");
  const [code, setCode] = useState(linked);
  const once = useRef(false);
  const { run, busy, error } = useAction(async (c: string) => {
    await api("/api/session", { code: c, device: device() });
    done();
  });
  useEffect(() => {
    if (!linked || once.current) return;
    once.current = true;
    history.replaceState({}, "", location.pathname + location.search);
    void run(linked);
  }, [linked, run]);
  return (
    <main className="alone">
      <img src="/icon.svg" alt="" width={56} height={56} />
      <h1>{brand.name}</h1>
      <form onSubmit={(e) => { e.preventDefault(); void run(code); }}>
        <Field label="Sign-in code" help="It is in the window where you started the app. On a device that is already signed in, open Settings and choose Add a phone.">
          {(id, h) => <input id={id} aria-describedby={h} className="code" value={code} onChange={(e) => setCode(e.target.value)} placeholder="ABCD-2345"
            autoCapitalize="characters" autoCorrect="off" autoComplete="one-time-code" spellCheck={false} required />}
        </Field>
        <ErrorNote>{error}</ErrorNote>
        <Button kind="main" type="submit" busy={busy}>Sign in</Button>
      </form>
    </main>
  );
}
