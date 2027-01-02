import { Coins, GearSix, SignOut } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouteContext, useRouter } from "@tanstack/react-router";
import { useState } from "react";
import { signOut } from "../../lib/auth";
import { useAction } from "../../lib/hooks";
import { kept } from "../../lib/kept";
import { turnOff } from "../../lib/notify";
import { Menu } from "../../ui/Menu";
import { both, month, summary } from "../costs/data";
import { UpdateDot } from "./Updates";

/** Signs this browser out, and leaves nothing of the person in it. */
export function useLeave() {
  const router = useRouter(), qc = useQueryClient();
  return useAction(async () => { await turnOff().catch(() => {}); await signOut(); await kept.forget(); qc.clear(); await router.invalidate(); });
}

const initials = (name: string) => { const w = name.trim().split(/\s+/); return [w[0], w.length > 1 ? w.at(-1) : ""].map((x) => [...(x ?? "")][0] ?? "").join("").toUpperCase() || "?"; };

/** The person's own corner, at the top right of every page. */
export function AccountMenu({ here }: { here: boolean }) {
  const { me } = useRouteContext({ from: "/_app" });
  const [seen, setSeen] = useState(false);
  const { from, to } = month();
  const { data } = useQuery({ ...summary({ from, to }), enabled: seen });
  const leave = useLeave();
  return <Menu label="Your account" look={`me ${here ? "here" : ""}`} onOpen={() => setSeen(true)}
    button={<><span className="face" aria-hidden>{initials(me.name)}</span><span className="sr">Your account</span><UpdateDot /></>}
    head={<p className="menu-head"><b>{me.name}</b><small className="soft">{me.email}</small></p>}
    items={[
      { label: "Costs", icon: <Coins size={22} aria-hidden />, to: "/costs", fact: data && `${both(data.total)} this month` },
      { label: "Settings", icon: <GearSix size={22} aria-hidden />, to: "/settings", fact: <UpdateDot /> },
      { label: leave.error ?? "Sign out", icon: <SignOut size={22} aria-hidden />, run: () => void leave.run() },
    ]} />;
}
