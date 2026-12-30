import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { call } from "../../lib/api";
import { Live } from "../../lib/schemas";

const q = encodeURIComponent;
interface State { live?: Live; error?: string }
const open = new Map<string, { users: number; stop: () => void }>();

/** The server sends the status each time it changes. Every screen shares one connection per printer. */
function connect(name: string, qc: QueryClient) {
  const set = (s: State) => qc.setQueryData<State>(["live", name], (o) => ({ ...o, error: undefined, ...s }));
  let es: EventSource, timer = 0, gone = false;
  const start = () => {
    es = new EventSource(`/api/printer/live?name=${q(name)}`);
    es.onmessage = (e) => { const r = Live.safeParse(JSON.parse(e.data)); if (r.success) set({ live: r.data }); else console.error(r.error); };
    es.onerror = async () => {
      es.close();
      // a stream can't say why it failed, so ask once in the ordinary way
      try { const live = await call(Live, "/api/printer/read", { name, what: "status" }); if (!gone) { set({ live }); timer = window.setTimeout(start, 2000); } }
      catch (e) { if (!gone) { set({ error: (e as Error).message }); timer = window.setTimeout(start, 15000); } }
    };
  };
  start();
  return () => { gone = true; es.close(); clearTimeout(timer); };
}

export function useLive(name: string | undefined): State {
  const qc = useQueryClient();
  const { data } = useQuery<State>({ queryKey: ["live", name], queryFn: () => ({}), enabled: false, initialData: {} });
  useEffect(() => {
    if (!name) return;
    const c = open.get(name) ?? { users: 0, stop: connect(name, qc) };
    c.users++; open.set(name, c);
    return () => { if (!--c.users) setTimeout(() => { if (!c.users && open.get(name) === c) { c.stop(); open.delete(name); } }, 1000); };
  }, [name, qc]);
  return data;
}
