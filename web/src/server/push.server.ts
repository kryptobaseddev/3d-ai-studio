import { createCipheriv, createECDH, createPrivateKey, hkdfSync, randomBytes, sign } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { report } from "./engine.server";
import { configDir } from "./env.server";

/** Web Push, the browsers' own standard: RFC 8291 locks the message so only that device can read it, RFC 8292 says who sends it. */

const b64 = (b: Uint8Array) => Buffer.from(b).toString("base64url");
const bytes = (s: string) => Buffer.from(s, "base64url");
const hkdf = (key: Uint8Array, salt: Uint8Array, info: Uint8Array | string, n: number) => Buffer.from(hkdfSync("sha256", key, salt, info, n));

export interface Device { endpoint: string; p256dh: string; auth: string }

/** Only the browsers' own services. The address comes from a browser, and this server must not be sent to just anywhere with it. */
const SERVICES = /^(fcm\.googleapis\.com|([a-z0-9-]+\.)*push\.apple\.com|([a-z0-9-]+\.)*push\.services\.mozilla\.com|([a-z0-9-]+\.)*notify\.windows\.com)$/;
const service = (d: Device) => { const h = new URL(d.endpoint).hostname; return h.endsWith("apple.com") ? "Apple" : h.endsWith("googleapis.com") ? "Google" : h.endsWith("mozilla.com") ? "Mozilla" : "Microsoft"; };
const fake = () => process.env.STUDIO3D_PUSH_TEST;                 // tests only: where everything goes instead
export function deviceOk(d: Device) {
  try {
    const u = new URL(d.endpoint), key = createECDH("prime256v1");
    key.generateKeys();
    key.computeSecret(bytes(d.p256dh));                              // throws unless it is a point on the curve
    return u.protocol === "https:" && !u.port && !u.username && SERVICES.test(u.hostname) && bytes(d.p256dh).length === 65 && bytes(d.auth).length === 16;
  } catch { return false; }
}

/** The body of a push. */
function seal(text: string, d: Device) {
  const ecdh = createECDH("prime256v1"), salt = randomBytes(16);
  const mine = ecdh.generateKeys(), theirs = bytes(d.p256dh);
  const key = hkdf(ecdh.computeSecret(theirs), bytes(d.auth), Buffer.concat([Buffer.from("WebPush: info\0"), theirs, mine]), 32);
  const c = createCipheriv("aes-128-gcm", hkdf(key, salt, "Content-Encoding: aes128gcm\0", 16), hkdf(key, salt, "Content-Encoding: nonce\0", 12));
  const size = Buffer.alloc(4);
  size.writeUInt32BE(4096);
  return Buffer.concat([salt, size, Buffer.from([mine.length]), mine, c.update(text), c.update(Buffer.from([2])), c.final(), c.getAuthTag()]);
}

interface Keys { public: string; private: string }
let keys: Keys | undefined;
/** This app's own pair, made once. A device takes messages from the pair it signed up with only, so it must stay the same. */
function own(): Keys {
  if (keys) return keys;
  const path = join(configDir(), "push-keys.json");
  const read = () => JSON.parse(readFileSync(path, "utf8")) as Keys;
  try { return (keys = read()); } catch (e) { if ((e as NodeJS.ErrnoException).code !== "ENOENT") throw e; }
  const pair = createECDH("prime256v1");
  pair.generateKeys();
  writeFileSync(path, JSON.stringify({ public: b64(pair.getPublicKey()), private: b64(pair.getPrivateKey()) }), { mode: 0o600, flag: "wx" });
  return (keys = read());
}
export const pushKey = () => own().public;

/** Whom a push service can turn to. Apple refuses messages without a real address, and ours says nothing about who runs this app. */
const CONTACT = "https://github.com/kryptobaseddev/bambuly";
const passes = new Map<string, { until: number; text: string }>();
function pass(to: string) {
  const old = passes.get(to);
  if (old && old.until > Date.now()) return old.text;              // Apple wants the same one used for at least an hour
  const k = own(), pub = bytes(k.public), part = (o: object) => b64(Buffer.from(JSON.stringify(o)));
  const jwk = { kty: "EC", crv: "P-256", x: b64(pub.subarray(1, 33)), y: b64(pub.subarray(33)), d: k.private };
  const said = `${part({ typ: "JWT", alg: "ES256" })}.${part({ aud: to, exp: Math.floor(Date.now() / 1000) + 12 * 3600, sub: CONTACT })}`;
  const text = `vapid t=${said}.${b64(sign("sha256", Buffer.from(said), { key: createPrivateKey({ key: jwk, format: "jwk" }), dsaEncoding: "ieee-p1363" }))}, k=${k.public}`;
  passes.set(to, { until: Date.now() + 6 * 3600_000, text });
  return text;
}

/** "sent", "gone" when the device no longer wants any, "refused" when trying again won't help, "later" when it might. */
export async function push(d: Device, message: object, seconds = 43200): Promise<"sent" | "gone" | "refused" | "later"> {
  try {
    const r = await fetch(fake() ? `${fake()}/${encodeURIComponent(d.endpoint)}` : d.endpoint, {
      method: "POST", redirect: "error", signal: AbortSignal.timeout(15_000), body: seal(JSON.stringify(message), d),
      headers: { authorization: pass(new URL(d.endpoint).origin), "content-encoding": "aes128gcm", "content-type": "application/octet-stream", ttl: String(seconds), urgency: "high" },
    });
    if (r.ok) { await r.body?.cancel(); return "sent"; }
    if (r.status === 404 || r.status === 410) return "gone";
    report("notifications.refused", { service: service(d), status: r.status });
    console.error(`${new URL(d.endpoint).host} refused a notification: ${r.status} ${(await r.text()).slice(0, 200)}`);
    return r.status === 429 || r.status >= 500 ? "later" : "refused";
  } catch (e) {
    report("notifications.unsent", { service: service(d), error: (e as Error).name });
    console.error(`a notification could not be sent: ${(e as Error).message}`);
    return "later";
  }
}
