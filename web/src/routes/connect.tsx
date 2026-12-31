import { createFileRoute, redirect } from "@tanstack/react-router";
import { z } from "zod";
import { brand } from "../lib/api";
import { answerAgent } from "../lib/auth";
import { useAction } from "../lib/hooks";
import { getAsking, getMe } from "../server/me";
import { Button, ErrorNote } from "../ui";

/** An agent such as claude.ai wants to use the app as this person. */
export const Route = createFileRoute("/connect")({
  validateSearch: z.object({ q: z.string().max(8000).optional().catch(undefined) }),
  loaderDeps: ({ search }) => search,
  loader: async ({ deps, location }) => {
    const me = await getMe();
    if (!me.user) throw redirect({ to: "/welcome", search: { to: location.href } });
    return { me: me.user, asking: deps.q ? await getAsking({ data: deps.q }) : null };
  },
  component: Connect,
});

function Connect() {
  const { me, asking } = Route.useLoaderData();
  const answer = useAction(async (yes: boolean) => { location.href = await answerAgent(asking!.query, yes); });
  if (!asking) return <main className="alone"><img src="/icon.svg" alt="" width={56} height={56} /><h1>Start again</h1><p>Go back to your agent and connect once more.</p></main>;
  if (!me.may.includes("agents")) return <main className="alone"><img src="/icon.svg" alt="" width={56} height={56} /><h1>Ask an admin first</h1><p>You can't connect agents yet. An admin can let you in Settings, People.</p></main>;
  return (
    <main className="alone">
      <img src="/icon.svg" alt="" width={56} height={56} />
      <h1>Let {asking.site} use {brand.name}?</h1>
      <p>It calls itself {asking.name || "nothing"} and can see and change your designs, prints{me.may.includes("prints") ? ", printers" : ""} and settings as {me.name}. It asks before it prints or spends credits, unless you turn that off in Settings.</p>
      <p>{asking.local ? "It runs on this computer. Only allow it if you just started this yourself." : `You go back to ${asking.back}.`}</p>
      <ErrorNote>{answer.error}</ErrorNote>
      <Button kind="main" busy={answer.busy} onClick={() => void answer.run(true)}>Allow</Button>
      <Button kind="quiet" disabled={answer.busy} onClick={() => void answer.run(false)}>Don't allow</Button>
    </main>
  );
}
