// A phone's side of Web Push, written from RFC 8291 and 8292 apart from the app: reads one JSON line {p256dh, private, auth, body, authorization} per message
// and prints what it says and who sent it. Fails when the lock or the signature is wrong.
import { createDecipheriv, createECDH, createPublicKey, hkdfSync, verify } from "node:crypto";
import { readFileSync } from "node:fs";

const b = (s) => Buffer.from(s, "base64url"), hk = (k, salt, info, n) => Buffer.from(hkdfSync("sha256", k, salt, info, n));
for (const line of readFileSync(0, "utf8").split("\n").filter(Boolean)) {
  const m = JSON.parse(line), body = b(m.body), salt = body.subarray(0, 16), n = body[20], theirs = body.subarray(21, 21 + n), rest = body.subarray(21 + n);
  const e = createECDH("prime256v1");
  e.setPrivateKey(b(m.private));
  const ikm = hk(e.computeSecret(theirs), b(m.auth), Buffer.concat([Buffer.from("WebPush: info\0"), e.getPublicKey(), theirs]), 32);
  const d = createDecipheriv("aes-128-gcm", hk(ikm, salt, "Content-Encoding: aes128gcm\0", 16), hk(ikm, salt, "Content-Encoding: nonce\0", 12));
  d.setAuthTag(rest.subarray(-16));
  const text = Buffer.concat([d.update(rest.subarray(0, -16)), d.final()]).toString().replace(/\x02\0*$/, "");
  let said = null;
  if (m.authorization) {
    const [, token, k] = m.authorization.match(/^vapid t=([^,]+), k=(.+)$/), [h, p, s] = token.split("."), key = b(k);
    const pub = createPublicKey({ format: "jwk", key: { kty: "EC", crv: "P-256", x: key.subarray(1, 33).toString("base64url"), y: key.subarray(33).toString("base64url") } });
    if (!verify("sha256", Buffer.from(`${h}.${p}`), { key: pub, dsaEncoding: "ieee-p1363" }, b(s))) throw new Error("bad signature");
    said = { ...JSON.parse(b(p)), k };
  }
  console.log(JSON.stringify({ text, said }));
}
