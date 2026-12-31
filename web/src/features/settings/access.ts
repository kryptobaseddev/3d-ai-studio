import { queryOptions, useMutation, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { redirect } from "@tanstack/react-router";
import { changePerson, listPeople, logins, type Everyone, type Extra, type Has, type Member } from "../../lib/auth";
import { RIGHTS, type Right } from "../../server/rights";

export const people = queryOptions({ queryKey: ["people"], queryFn: listPeople });
export const loginsOf = (id: string) => queryOptions({ queryKey: ["people", "logins", id], queryFn: () => logins(id) });

/** Only for admins, and asked for as soon as a finger is near the link. */
export function ready({ context }: { context: { queryClient: QueryClient; me: { may: Right[] } } }) {
  if (!context.me.may.includes("admin")) throw redirect({ to: "/settings", replace: true });
  if (typeof window !== "undefined") void context.queryClient.prefetchQuery(people);
}

/** What each right means, in the order the switches stand. */
export const ABOUT: Record<Extra, { label: string; short: string; help: string }> = {
  prints: { label: "Use the printers", short: "Printers", help: "Start, pause and cancel prints, use the controls and see the camera." },
  filament: { label: "Change filament", short: "Filament", help: "Add, change and move spools, and say what is in a slot. Everyone can look at them." },
  settings: { label: "Save print settings", short: "Print settings", help: "Save, change and delete named print settings. Everyone here can use those." },
  share: { label: "Share with everyone", short: "Sharing", help: "Show their models and templates to everyone here. What they shared before stays shared." },
  agents: { label: "Connect agents", short: "Agents", help: "Let an app outside Bambuly, such as Claude Code, work as them. It can never do more than they can. Off also stops the ones they have." },
  chat: { label: "Use Claude", short: "Claude", help: "Every message is paid for with the app's Claude key." },
  credits: { label: "Spend Meshy credits", short: "Meshy credits", help: "They still say yes each time, unless they let one of their agents do it." },
};

export const roleName = (d: Everyone, id: string | null) => (id === "admin" ? "Admin" : d.roles.find((r) => r.id === id)?.name ?? null);
export const may = (d: Everyone, h: Has): readonly Extra[] => { if (h.role === "admin") return RIGHTS; const has = d.roles.find((r) => r.id === h.role)?.may ?? []; return RIGHTS.filter((r) => has.includes(r) || h.extra.includes(r)); };
export const said = (m: readonly Extra[]) => m.length === RIGHTS.length ? "Everything but admin" : m.map((r) => ABOUT[r].short).join(", ") || "Only their own designs";

/** A change to someone shows at once, and is taken back when the server says no. */
export function useChange(id: string) {
  const qc = useQueryClient();
  return useMutation({
    networkMode: "always",
    // one after the other, so the last one pressed is the one that counts
    scope: { id: `person-${id}` },
    mutationFn: (v: Partial<Pick<Member, "name" | "email" | "blocked"> & Has>) => changePerson({ id, ...v }),
    onMutate: async (v) => {
      await qc.cancelQueries(people);
      const was = qc.getQueryData(people.queryKey);
      if (was) qc.setQueryData(people.queryKey, { ...was, people: was.people.map((p) => (p.id === id ? { ...p, ...v } : p)) });
      return was;
    },
    onError: (_, __, was) => was && qc.setQueryData(people.queryKey, was),
    onSettled: () => qc.invalidateQueries({ queryKey: people.queryKey }),
  });
}
