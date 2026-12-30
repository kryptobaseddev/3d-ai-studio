import { useMutation } from "@tanstack/react-query";
import { useRouteContext } from "@tanstack/react-router";
import type { Right } from "../server/rights";

/** One button's work, over TanStack's useMutation: { run, busy, error }. `run` never throws; show `error`. */
export function useAction<A extends unknown[]>(fn: (...a: A) => Promise<unknown>) {
  const m = useMutation({ networkMode: "always", mutationFn: (a: A) => fn(...a) });
  return { run: (...a: A): Promise<void> => (m.isPending ? Promise.resolve() : m.mutateAsync(a).then(() => {}, () => {})), busy: m.isPending, error: m.error?.message ?? null };
}

/** What the signed-in person may do, to leave out buttons that would only be refused. The server checks for itself. */
export function useMay() {
  const { me } = useRouteContext({ from: "/_app" });
  return (r: Right) => me.may.includes(r);
}
