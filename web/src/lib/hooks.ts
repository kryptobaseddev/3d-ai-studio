import { useMutation } from "@tanstack/react-query";

/** One button's work, over TanStack's useMutation: { run, busy, error }. `run` never throws; show `error`. */
export function useAction<A extends unknown[]>(fn: (...a: A) => Promise<unknown>) {
  const m = useMutation({ mutationFn: (a: A) => fn(...a) });
  return { run: (...a: A): Promise<void> => (m.isPending ? Promise.resolve() : m.mutateAsync(a).then(() => {}, () => {})), busy: m.isPending, error: m.error?.message ?? null };
}
