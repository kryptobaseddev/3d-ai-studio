import { GearSix } from "@phosphor-icons/react";
import { createFileRoute, Link, Outlet, redirect, useRouter, useRouterState } from "@tanstack/react-router";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";
import { brand } from "../lib/api";
import { Dock } from "../features/chat/Dock";
import { useDock } from "../features/chat/dockState";
import { UpdateDot } from "../features/settings/Updates";
import { LivePill } from "../features/printers/LivePill";
import { nav } from "../nav";
import { Away } from "../lib/Away";
import { draftsOf, whenSomeoneElse } from "../lib/draft";
import { kept } from "../lib/kept";
import { stillOn } from "../lib/notify";
import { usePlace } from "../lib/place";
import { look, openedAway, reach, useReach, useWatch } from "../lib/reach";
import { moveOn, useNewest } from "../lib/updated";
import { getMe } from "../server/me";

type Me = Awaited<ReturnType<typeof getMe>>;
type Known = NonNullable<Me["user"]> & { session: Me["session"]; agentsSignIn: Me["agentsSignIn"] };
let known: Known | null = null;

/** Who this device knows, for when the server is away. The server still decides everything once it is back. */
async function without(qc: QueryClient): Promise<Known | null> {
  if (known) return known;
  known = await kept.who<Known>();
  if (known) openedAway(await kept.open(qc));
  return known;
}

/** Everything except signing in lives below this route. The server checks who is asking before any of it loads. */
export const Route = createFileRoute("/_app")({
  ssr: "data-only",
  beforeLoad: async ({ location, context }) => {
    if (reach().away) { const was = await without(context.queryClient); if (was) return { me: was }; }
    let me: Me;
    try { me = await getMe(); } catch (e) {
      const was = typeof window !== "undefined" && !(await look(true)) && await without(context.queryClient);
      if (was) return { me: was };
      throw e;
    }
    if (moveOn(me.build)) throw redirect({ href: location.href, reloadDocument: true });
    // the lists of the one before must be gone before the next page shows or keeps any
    if (typeof window !== "undefined" && kept.other(me.user?.id)) { context.queryClient.clear(); kept.drop(); }
    if (!me.user && typeof window !== "undefined") { known = null; context.queryClient.clear(); void kept.forget(); }
    if (!me.user) throw redirect({ to: "/welcome", search: location.href === "/" ? {} : { to: location.href } });
    const it = { ...me.user, session: me.session, agentsSignIn: me.agentsSignIn };
    if (typeof window !== "undefined") known = it;
    return { me: it };
  },
  component: Shell,
});

function Shell() {
  const router = useRouter();
  const { me } = Route.useRouteContext();
  useMemo(() => draftsOf(me.id), [me.id]);               // before the page below reads any
  useEffect(() => whenSomeoneElse(() => void router.invalidate()), [router]);
  const path = useRouterState({ select: (s) => s.location.pathname });
  useEffect(() => {
    const out = () => void router.invalidate();          // asks again who is signed in, and leaves if nobody is
    addEventListener("signed-out", out);
    return () => removeEventListener("signed-out", out);
  }, [router]);
  usePlace(me.id, useRouterState({ select: (s) => s.location.pathname + s.location.searchStr }), useDock().open);
  useWatch(useQueryClient());
  useEffect(() => { void stillOn(me.id); }, [me.id, me.session]);
  useEffect(() => {              // a notification was tapped while the app was open
    const go = (e: MessageEvent<{ go?: string }>) => { const u = e.data?.go && new URL(e.data.go); if (u && u.origin === location.origin) router.history.push(u.pathname + u.search); };
    navigator.serviceWorker?.addEventListener("message", go);
    return () => navigator.serviceWorker?.removeEventListener("message", go);
  }, [router]);
  useNewest(path);
  const { away } = useReach();
  useEffect(() => { known = me; void kept.me(me); }, [me]);
  useEffect(() => { const back = () => void router.invalidate(); addEventListener("server-back", back); return () => removeEventListener("server-back", back); }, [router]);
  useEffect(() => { document.documentElement.toggleAttribute("data-away", !!away); }, [away]);
  const on = (t: (typeof nav)[number]) => [t.to!, ...(t.also ?? [])].some((b) => path === b || (b !== "/" && path.startsWith(`${b}/`)));
  const here = nav.find(on), settings = path.startsWith("/settings");
  useEffect(() => { const t = path === "/printing" ? "Printing" : settings ? "Settings" : here && here.to !== "/" ? here.title : ""; document.title = t ? `${t} - ${brand.name}` : brand.name; }, [here, path, settings]);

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
        <Link to="/settings" className="gear" aria-current={settings ? "page" : undefined}><GearSix size={24} aria-hidden /><span className="sr">Settings</span><UpdateDot /></Link></div>
      </header>
      <Away />
      <main id="main" key={`${me.id} ${here?.to ?? (settings ? "/settings" : path)}`}><Outlet /></main>
      {me.may.includes("chat") && <Dock key={me.id} />}
    </>
  );
}
