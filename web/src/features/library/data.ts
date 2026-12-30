import { useQueryClient } from "@tanstack/react-query";
import { z } from "zod";
import { api, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { catalogQuery } from "../tools/catalog";

const Licence = z.object({ name: z.string(), plain: z.string(), share: z.boolean().optional() });
export const Item = z.object({
  id: z.string(), kind: z.string(), name: z.string(), note: z.string(), collection: z.string(), mine: z.boolean(), star: z.boolean(), hide: z.boolean(), shared: z.boolean(),
  size: z.number(), made: z.number(), seen: z.number(), creator: z.string(), adjustable: z.boolean(), size_mm: z.array(z.number()).nullish(), notes: z.array(z.string()), type: z.string().nullish(),
  by: z.string().nullish(), page: z.string().nullish(), licence: Licence.nullish(),
});
export type Item = z.infer<typeof Item>;
export const shelf = load("/api/shelf", z.object({ models: z.array(Item), admin: z.boolean() }));

export const Got = z.object({ added: z.array(z.object({ id: z.string(), name: z.string(), had: z.boolean().optional(), kept_private: z.boolean().optional() })), failed: z.array(z.object({ name: z.string(), why: z.string() })) });
export type Got = z.infer<typeof Got>;

/** The library as it is now, models and templates. */
export function useFresh() {
  const qc = useQueryClient();
  return () => Promise.all([shelf.queryKey, catalogQuery.queryKey].map((queryKey) => qc.invalidateQueries({ queryKey })));
}

/** Star or hide models and templates. The screen changes at once; the answer follows. */
export function useShelfMark() {
  const qc = useQueryClient();
  const fresh = useFresh();
  return useAction(async (id: string | string[], want: { star?: boolean; hide?: boolean }) => {
    const ids = [id].flat(), set = <T extends { id: string }>(x: T) => (ids.includes(x.id) ? { ...x, ...want } : x);
    qc.setQueryData(shelf.queryKey, (c) => c && { ...c, models: c.models.map(set) });
    qc.setQueryData(catalogQuery.queryKey, (c) => c && { ...c, tools: c.tools.map(set) });
    try { await api("/api/shelf/mark", { ids, ...want }); } catch (e) { await fresh(); throw e; }
  });
}
