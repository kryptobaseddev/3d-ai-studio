import { GearSix } from "@phosphor-icons/react";
import { useEffect, useState } from "react";
import { api, brand } from "./lib/api";
import { featureFor, mainNav } from "./lib/feature";
import { useRoute } from "./lib/hooks";
import { SignIn } from "./SignIn";
import { A, ErrorNote } from "./ui";

export default function App() {
  const { path } = useRoute();
  const [signedIn, setSignedIn] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api<{ signed_in: boolean }>("/api/session").then((s) => setSignedIn(s.signed_in), (e) => setError(e.message));
    const out = () => setSignedIn(false);
    addEventListener("signed-out", out);
    return () => removeEventListener("signed-out", out);
  }, []);
  const here = featureFor(path);
  useEffect(() => { document.title = here ? `${here.title} - ${brand.name}` : brand.name; }, [here]);

  if (error) return <main className="alone"><ErrorNote>{error}</ErrorNote></main>;
  if (signedIn === null) return null;
  if (!signedIn) return <SignIn done={() => setSignedIn(true)} />;
  const Screen = here?.Screen;
  return (
    <>
      <a className="skip" href="#main">Skip to content</a>
      <header className="top">
        <A to="/" className="brand"><img src="/icon.svg" alt="" width={28} height={28} /><span>{brand.name}</span></A>
        <nav className="nav" aria-label="Main">
          {mainNav.map((f) => (
            <A key={f.id} to={f.path} aria-current={here === f ? "page" : undefined}>
              <f.icon size={24} weight={here === f ? "fill" : "regular"} aria-hidden /><span>{f.title}</span>
            </A>
          ))}
        </nav>
        <A to="/settings" className="gear" aria-current={here?.id === "settings" ? "page" : undefined}><GearSix size={24} aria-hidden /><span className="sr">Settings</span></A>
      </header>
      <main id="main" key={here?.id} data-screen={here?.id}>
        {Screen ? <Screen /> : <div className="page"><h1>Nothing here</h1><p>That page doesn't exist. <A to="/">Go to the start</A></p></div>}
      </main>
    </>
  );
}
