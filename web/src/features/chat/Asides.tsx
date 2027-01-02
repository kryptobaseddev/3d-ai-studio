import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import { api, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { useSeen } from "../../lib/notify";
import { Button, ErrorNote } from "../../ui";

const Open = z.object({ id: z.string(), chat: z.string().nullish(), text: z.string(), cost: z.string().nullish() });
const asks = load("/api/maker/asks", z.object({ asks: z.array(Open) }));

/** Questions from agents outside this chat. They wait here because only a person may answer. */
export function Asks({ not }: { not?: string | null }) {
  const { data, refetch } = useQuery({ ...asks, refetchInterval: 15_000 });
  return <>{data?.asks.filter((a) => a.chat !== not).map((a) => <One key={a.id} a={a} done={() => void refetch()} />)}</>;
}

function One({ a, done }: { a: z.infer<typeof Open>; done: () => void }) {
  const say = useAction(async (yes: boolean) => { await api("/api/maker/answer", { ask: a.id, yes }); done(); });
  useSeen(`ask:${a.id}`);
  return (
    <section className="card ask">
      <h2>Another chat or agent asks</h2><p>{a.text}</p>{a.cost && <p className="soft">Cost: {a.cost}</p>}<ErrorNote>{say.error}</ErrorNote>
      <div className="row"><Button kind="main" busy={say.busy} onClick={() => void say.run(true)}>Yes, go ahead</Button><Button disabled={say.busy} onClick={() => void say.run(false)}>No</Button></div>
    </section>
  );
}
