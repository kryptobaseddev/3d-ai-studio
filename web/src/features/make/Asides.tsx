import { useEffect } from "react";
import { api } from "../../lib/api";
import { useAction, useApi } from "../../lib/hooks";
import { ago } from "../../lib/text";
import { Button, ErrorNote } from "../../ui";

interface Open { id: string; chat: string; text: string; cost?: string | null }

/** Questions from agents outside this chat. They wait here because only a person may answer. */
export function Asks({ not }: { not?: string | null }) {
  const { data, reload } = useApi<{ asks: Open[] }>("/api/maker/asks");
  useEffect(() => { const t = setInterval(() => void reload(), 15000); return () => clearInterval(t); }, [reload]);
  return <>{data?.asks.filter((a) => a.chat !== not).map((a) => <One key={a.id} a={a} done={reload} />)}</>;
}

function One({ a, done }: { a: Open; done: () => void }) {
  const say = useAction(async (yes: boolean) => { await api("/api/maker/answer", { ask: a.id, yes }); done(); });
  return (
    <section className="card ask">
      <h2>Another chat or agent asks</h2><p>{a.text}</p>{a.cost && <p className="soft">Cost: {a.cost}</p>}<ErrorNote>{say.error}</ErrorNote>
      <div className="row"><Button kind="main" busy={say.busy} onClick={() => void say.run(true)}>Yes, go ahead</Button><Button disabled={say.busy} onClick={() => void say.run(false)}>No</Button></div>
    </section>
  );
}

interface Past { chat: string; title: string; at: number; preview: string | null }
export function History({ open }: { open: (chat: string) => void }) {
  const { data } = useApi<{ chats: Past[] }>("/api/maker/chats");
  if (!data?.chats.length) return null;
  return (
    <section className="stack history"><h2>Earlier</h2>
      <div className="grid">{data.chats.slice(0, 12).map((c) => (
        <button key={c.chat} type="button" className="tile" onClick={() => open(c.chat)}>
          {c.preview ? <img src={c.preview} alt="" loading="lazy" /> : <div className="blank">No model yet</div>}<b>{c.title}</b><span>{ago(c.at)}</span></button>))}</div>
    </section>
  );
}
