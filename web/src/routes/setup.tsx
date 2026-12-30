import { ArrowRight } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { createFileRoute, redirect, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { z } from "zod";
import { Service, status } from "../features/chat/Connect";
import { Code, Nearby } from "../features/printers/Connect";
import { printers, type Found } from "../lib/schemas";
import { getMe } from "../server/me";
import { Button } from "../ui";

/** Straight after making an account: your printers, then your design helpers. Each step can wait. */
export const Route = createFileRoute("/setup")({
  ssr: "data-only",
  validateSearch: z.object({ step: z.literal("helpers").optional() }),
  beforeLoad: async () => { const me = await getMe(); if (!me.user) throw redirect({ to: "/welcome" }); },
  component: Setup,
});

function Setup() {
  const { step } = Route.useSearch();
  return <main className="alone setup"><p className="soft">Step {step ? 2 : 1} of 2</p>{step ? <Helpers /> : <Printers />}</main>;
}

function Printers() {
  const navigate = useNavigate();
  const { data } = useQuery(printers);
  const [p, setP] = useState<Found>();
  const some = !!data?.printers.length;
  if (p) return <><h1>Connect {p.name}</h1><Code p={p} done={() => setP(undefined)} back={() => setP(undefined)} /></>;
  return <>
    <h1>{some ? "Any more printers?" : "Connect your printers"}</h1>
    <p className="soft">Then you can see what they are doing and what filament is loaded, and print from here.</p>
    <Nearby pick={setP} />
    <Button kind={some ? "main" : "quiet"} onClick={() => void navigate({ to: "/setup", search: { step: "helpers" } })}>{some ? "Next" : "I will do this later"}</Button>
  </>;
}

function Helpers() {
  const navigate = useNavigate();
  const { data } = useQuery(status);
  const ready = data?.claude.connected;
  return <>
    <h1>Design by asking</h1>
    <p className="soft">Say what you need, or show a photo, and Claude makes a model you can print. Paste your keys once; they stay on this machine.</p>
    {data && <section className="card"><Service s="claude" /><hr /><Service s="meshy" /></section>}
    <Button kind={ready ? "main" : "quiet"} onClick={() => void navigate({ to: "/", replace: true })}>{ready ? <>Start making things <ArrowRight size={18} aria-hidden /></> : "Skip for now"}</Button>
  </>;
}
