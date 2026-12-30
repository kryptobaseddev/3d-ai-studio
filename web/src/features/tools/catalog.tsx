import { Calculator, Shapes } from "@phosphor-icons/react";
import { queryOptions, useQueryClient } from "@tanstack/react-query";
import { api } from "../../lib/api";
import { useAction } from "../../lib/hooks";

export interface Param {
  name: string; label: string; type: "number" | "integer" | "text" | "bool" | "choice" | "color" | "image" | "model" | "svg" | "logo" | "audio" | "list" | "items"; moves?: [string, "x" | "y"];
  default?: unknown; min?: number | null; max?: number | null; step?: number | null; unit?: string | null; choices?: { value: string; label: string }[] | null;
  accept?: string | null; help?: string | null; example?: string; advanced?: boolean; required?: boolean; show_if?: Record<string, unknown[]>;
}
export interface Tool {
  id: string; name: string; group: string; blurb: string; makes: "model" | "answer"; keywords?: string[]; picture?: boolean; params: Param[];
  adjustable?: boolean; mine?: boolean; star?: boolean; hide?: boolean; seen?: number; from?: "app" | "mine" | "shared"; shared?: boolean; creator?: string; collection?: string;
}
export interface Catalog { groups: { id: string; name: string }[]; tools: Tool[] }

export const catalogQuery = queryOptions({ queryKey: ["/api/tools"], queryFn: () => api<Catalog>("/api/tools"), staleTime: 30_000 });

/** Star or hide a template. The screen changes at once; the answer follows. */
export function useMark() {
  const client = useQueryClient();
  return useAction(async (id: string, want: { star?: boolean; hide?: boolean }) => {
    client.setQueryData(catalogQuery.queryKey, (c) => c && { ...c, tools: c.tools.map((t) => t.id === id ? { ...t, ...want } : t) });
    try {
      await api("/api/templates/mark", { id, ...want });
    } catch (e) {
      await client.invalidateQueries({ queryKey: catalogQuery.queryKey });
      throw e;
    }
  });
}

export function Picture({ tool }: { tool: Tool }) {
  if (tool.picture) return <img src={`/api/tools/picture?id=${tool.id}&v=${tool.seen ?? 0}`} alt="" loading="lazy" draggable={false} width={96} height={72} />;
  return <i aria-hidden>{tool.makes === "answer" ? <Calculator size={28} /> : <Shapes size={28} />}</i>;
}
