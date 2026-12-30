import { GearSix } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Link, Outlet, useRouterState } from "@tanstack/react-router";
import { useEffect } from "react";
import { z } from "zod";
import { brand, load } from "../lib/api";
import { nav } from "../nav";
import { SignIn } from "../SignIn";
import { ErrorNote } from "../ui";

/** Everything except signing in lives below this route, so nothing loads for a stranger. */
export const Route = createFileRoute("/_app")({ component: Shell });
const session = load("/api/session", z.object({ signed_in: z.boolean(), new: z.boolean(), password: z.boolean() }));

function Shell() {
  const { data, error, refetch } = useQuery({ ...session, staleTime: Infinity });
  const path = useRouterState({ select: (s) => s.location.pathname });
  useEffect(() => {
    const out = () => void refetch();
    addEventListener("signed-out", out);
    return () => removeEventListener("signed-out", out);
  }, [refetch]);
  const on = (t: (typeof nav)[number]) => [t.to!, ...(t.also ?? [])].some((b) => path === b || (b !== "/" && path.startsWith(`${b}/`)));
  const here = nav.find(on);
  useEffect(() => { document.title = here && here.to !== "/" ? `${here.title} - ${brand.name}` : brand.name; }, [here]);

  if (error && !data) return <main className="alone"><ErrorNote>{error.message}</ErrorNote></main>;
  if (!data) return null;
  if (!data.signed_in) return <SignIn isNew={data.new} hasPassword={data.password} done={() => void refetch()} />;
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
        <Link to="/settings" className="gear" aria-current={path === "/settings" ? "page" : undefined}><GearSix size={24} aria-hidden /><span className="sr">Settings</span></Link>
      </header>
      <main id="main" key={here?.to ?? path}><Outlet /></main>
    </>
  );
}
