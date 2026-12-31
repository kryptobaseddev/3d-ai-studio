import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { z } from "zod";
import { api, load } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { useSeen } from "../../lib/notify";
import { ago } from "../../lib/text";
import { Button, ErrorNote } from "../../ui";

const Open = z.object({ id: z.string(), chat: z.string().nullish(), text: z.string(), cost: z.string().nullish() });
const asks = load("/api/maker/asks", z.object({ asks: z.array(Open) }));
const chats = load("/api/chats", z.object({ chats: z.array(z.object({ chat: z.string(), title: z.string(), at: z.number(), preview: z.string().nullable() })) }));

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

export function Recent() {
  const { data } = useQuery(chats);
  if (!data?.chats.length) return null;
  return (
    <section className="stack"><h2>Carry on with a design</h2>
      <div className="grid">{data.chats.slice(0, 8).map((c) => (
        <Link key={c.chat} to="/chat/$chatId" params={{ chatId: c.chat }} className="tile">
          {c.preview ? <img src={c.preview} alt="" loading="lazy" /> : <div className="blank">No model yet</div>}<b>{c.title}</b><span>{ago(c.at)}</span></Link>))}</div>
    </section>
  );
}
