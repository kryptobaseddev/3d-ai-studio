import { randomBytes } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

/** Set by `studio3d app serve`, which starts this server and the Python engine together. */
export const engineUrl = () => process.env.ENGINE_URL ?? "http://127.0.0.1:8766";
export const engineSecret = () => process.env.ENGINE_SECRET ?? "";
export const configDir = () => { const d = process.env.APP_CONFIG ?? join(homedir(), ".config", "studio3d"); mkdirSync(d, { recursive: true }); return d; };
const local = () => ["", "127.0.0.1", "localhost", "::1"].includes(process.env.APP_HOST ?? "");
/** Cookies only for https. An app that answers this computer alone may have an https address in front of it (Tailscale), and is
 * still opened as http://localhost here, where Safari drops such cookies. Nothing else can reach it unencrypted, so plain ones are safe. */
export const secure = () => !!process.env.APP_TLS_CERT || (!!process.env.STUDIO3D_URL?.startsWith("https:") && !local());

/** The app's own address: the one set, or this computer's. */
export const origin = () => {
  try { return new URL(process.env.STUDIO3D_URL ?? "").origin; } catch { return `${process.env.APP_TLS_CERT ? "https" : "http"}://localhost:${process.env.APP_PORT ?? "8765"}`; }
};

/** Signs the login cookies. Made once and kept beside the accounts. */
export function authSecret() {
  const path = join(configDir(), "auth-secret");
  try { return readFileSync(path, "utf8"); } catch { /* first start */ }
  const s = randomBytes(48).toString("base64url");
  writeFileSync(path, s, { mode: 0o600, flag: "wx" });
  return s;
}

const v4 = /^\d{1,3}(\.\d{1,3}){3}$/;
/** Stop a public web name that has been pointed at this machine (DNS rebinding). */
export function hostOk(header: string | null) {
  const h = (header ?? "").toLowerCase().replace(/:\d+$/, "");
  if (!h) return false;
  if (h.startsWith("[") || v4.test(h) || !h.includes(".") || h.endsWith(".local")) return true;
  const own = (process.env.STUDIO3D_HOSTS ?? "").split(",").map((x) => x.trim().toLowerCase());
  try { own.push(new URL(process.env.STUDIO3D_URL ?? "").hostname); } catch { /* not set */ }
  return own.includes(h);
}
