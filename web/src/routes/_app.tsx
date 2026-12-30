import { GearSix } from "@phosphor-icons/react";
import { createFileRoute, Link, Outlet, redirect, useRouter, useRouterState } from "@tanstack/react-router";
import { useEffect } from "react";
import { brand } from "../lib/api";
import { Dock } from "../features/chat/Dock";
import { UpdateDot } from "../features/settings/Updates";
import { LivePill } from "../features/printers/LivePill";
import { nav } from "../nav";
import { moveOn, useNewest } from "../lib/updated";
import { getMe } from "../server/me";

/** Everything except signing in lives below this route. The server checks who is asking before any of it loads. */
export const Route = createFileRoute("/_app")({
  ssr: "data-only",
  beforeLoad: async ({ location }) => {
    const me = await getMe();
    if (moveOn(me.build)) throw redirect({ href: location.href, reloadDocument: true });
    if (!me.user) throw redirect({ to: "/welcome", search: location.href === "/" ? {} : { to: location.href } });
    return { me: { ...me.user, session: me.session, agentsSignIn: me.agentsSignIn } };
  },
  component: Shell,
});

function Shell() {
  const router = useRouter();
  const { me } = Route.useRouteContext();
  const path = useRouterState({ select: (s) => s.location.pathname });
  useEffect(() => {
    const out = () => void router.invalidate();          // asks again who is signed in, and leaves if nobody is
    addEventListener("signed-out", out);
    return () => removeEventListener("signed-out", out);
  }, [router]);
  useNewest(path);
  const on = (t: (typeof nav)[number]) => [t.to!, ...(t.also ?? [])].some((b) => path === b || (b !== "/" && path.startsWith(`${b}/`)));
  const here = nav.find(on);
  useEffect(() => { const t = path === "/printing" ? "Printing" : here && here.to !== "/" ? here.title : ""; document.title = t ? `${t} - ${brand.name}` : brand.name; }, [here, path]);

  return (
    <>
      <a className="skip" href="#main">Skip to content</a>
      <header className="top">
        <Link to="/" className="brand"><img src="/icon.svg" alt="" width={28} height={28} /><span>{brand.name}</span></Link>
        <nav className="nav" aria-label="Main">
          {nav.map((t) => (
            <Link key={t.to} to={t.to} className={t.wide ? "wide-only" : undefined} aria-current={here === t ? "page" : undefined}>
              <t.icon size={24} weight={here === t ? "fill" : "regular"} aria-hidden /><span>{t.title}</span>
            </Link>
          ))}
        </nav>
        <div className="top-end"><LivePill here={path === "/printing"} />
        <Link to="/settings" className="gear" aria-current={path === "/settings" ? "page" : undefined}><GearSix size={24} aria-hidden /><span className="sr">Settings</span><UpdateDot /></Link></div>
      </header>
      <main id="main" key={here?.to ?? path}><Outlet /></main>
      {me.may.includes("chat") && <Dock />}
    </>
  );
}
