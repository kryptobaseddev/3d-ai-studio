import { CaretRight, CheckCircle, MagnifyingGlass, Printer } from "@phosphor-icons/react";
import { useForm } from "@tanstack/react-form";
import { queryOptions, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { api, call } from "../../lib/api";
import { useAction } from "../../lib/hooks";
import { Found, printers } from "../../lib/schemas";
import { Button, Choices, ErrorNote, Field, Sheet, Skeleton } from "../../ui";

/** One look at the network, shared by the home and printer screens. */
export const nearby = queryOptions({ queryKey: ["nearby"], queryFn: async () => (await call(Found, "/api/printer/discover", {})).printers, staleTime: 5 * 60_000, retry: false, refetchOnWindowFocus: false });
const open = () => location.protocol === "http:" && !["localhost", "127.0.0.1"].includes(location.hostname);
export const describe = (x: Found) => (x.saved ? "Connected" : `${x.model ? `Bambu Lab ${x.model.toUpperCase()}` : "Bambu Lab printer"} at ${x.host}`);

/** Finds printers by itself. The access code is the only thing a person has to type. */
export function ConnectPrinter({ start, onClose }: { start?: Found; onClose: () => void }) {
  const [p, setP] = useState(start);
  return (
    <Sheet title={p ? `Connect ${p.name}` : "Connect a printer"} onClose={onClose}>
      {p ? <Code p={p} done={onClose} back={() => setP(undefined)} /> : <Nearby pick={setP} />}
    </Sheet>
  );
}

/** Every printer on the network, and a box for one the search missed. */
export function Nearby({ pick }: { pick: (p: Found) => void }) {
  const { data: found, isFetching, error, refetch } = useQuery(nearby);
  const [ip, setIp] = useState("");
  const byIp = useAction(async () => {
    const [x] = (await call(Found, "/api/printer/discover", { host: ip.trim() })).printers;
    if (x.saved) throw new Error("That printer is already connected.");
    pick(x);
  });
  if (isFetching) return <div className="stack"><p className="soft" role="status">Looking for printers on your network. This takes about ten seconds.</p><Skeleton rows={2} height={68} /></div>;
  return <>
    <ErrorNote>{error?.message}</ErrorNote>
    {!!found?.length && <div className="stack">{found.map((x) => <FoundRow key={x.serial} x={x} pick={pick} />)}</div>}
    {found?.length === 0 && <p>No printer answered. Check that it is switched on and on the same network as this app.</p>}
    <div><Button icon={<MagnifyingGlass size={20} />} onClick={() => void refetch()}>Look again</Button></div>
    <form className="stack" onSubmit={(e) => { e.preventDefault(); void byIp.run(); }}>
      <Field label="Not listed? Type its IP address" help="It is on the printer's screen, under Settings, then WLAN. The app works out the rest.">
        {(id, h) => <input id={id} aria-describedby={h} required inputMode="decimal" placeholder="192.168.1.50" value={ip} onChange={(e) => setIp(e.target.value)} />}</Field>
      <ErrorNote>{byIp.error}</ErrorNote>
      <div><Button type="submit" busy={byIp.busy}>Find this printer</Button></div>
    </form></>;
}

export function FoundRow({ x, pick }: { x: Found; pick: (p: Found) => void }) {
  return (
    <button type="button" className="found" disabled={x.saved} onClick={() => pick(x)}>
      <Printer size={28} aria-hidden /><span><b>{x.name}</b><small>{describe(x)}</small></span>{x.saved ? <CheckCircle className="tick" size={24} weight="fill" aria-hidden /> : <CaretRight className="tick" size={20} aria-hidden />}</button>
  );
}

export function Code({ p, done, back }: { p: Found; done: () => void; back: () => void }) {
  const qc = useQueryClient();
  const save = useAction(async (v: { code: string; name: string; model: string }) => {
    await api("/api/printer/save", { name: v.name.trim(), model: v.model, host: p.host, serial: p.serial, access_code: v.code.trim() });
    qc.setQueryData(nearby.queryKey, (o) => o?.map((x) => (x.serial === p.serial ? { ...x, saved: true } : x)));
    await Promise.all([qc.invalidateQueries({ queryKey: printers.queryKey }), qc.invalidateQueries({ queryKey: ["/api/home"] })]);
    done();
  });
  const form = useForm({ defaultValues: { code: "", name: p.name, model: p.model ?? "" }, onSubmit: ({ value }) => save.run(value) });
  return (
      <form className="stack" onSubmit={(e) => { e.preventDefault(); void form.handleSubmit(); }}>
        {!p.model && <form.Field name="model" validators={{ onSubmit: ({ value }) => (value ? undefined : "Choose which printer this is.") }}>{(f) => <>
          <Choices label="Which printer is it?" value={f.state.value} onChange={f.handleChange} options={[{ value: "h3c", label: "H3C" }, { value: "a1", label: "A1" }]} />
          <ErrorNote>{f.state.meta.errors[0]}</ErrorNote></>}</form.Field>}
        <form.Field name="code">{(f) => <Field label="Access code" help="The printer's own password. On its screen, open Settings, then WLAN. You type it here once.">
          {(id, h) => <input id={id} aria-describedby={h} required autoFocus value={f.state.value} autoComplete="off" autoCapitalize="off" spellCheck={false} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        <form.Field name="name">{(f) => <Field label="What should it be called here?">{(id) => <input id={id} required value={f.state.value} onChange={(e) => f.handleChange(e.target.value)} />}</Field>}</form.Field>
        {open() && <p className="error"><span>This page is not encrypted. Do this step on the computer running the app, so the code doesn't cross your network.</span></p>}
        <ErrorNote>{save.error}</ErrorNote>
        <Button kind="main" type="submit" busy={save.busy}>{save.busy ? "Checking the code" : "Connect"}</Button>
        <Button kind="quiet" onClick={back}>Choose a different printer</Button>
      </form>
  );
}
