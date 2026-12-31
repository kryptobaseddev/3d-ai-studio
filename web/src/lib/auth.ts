import { createAuthClient } from "better-auth/react";
import type { Right } from "../server/rights";

const client = createAuthClient();
type Result<T> = { data: T | null; error: { message?: string; status: number } | null };
/** Better Auth returns errors instead of throwing; the screens expect a sentence. */
async function ask<T>(r: Promise<Result<T>>): Promise<T> {
  const { data, error } = await r;
  if (error) throw new Error(error.status === 429 ? "Too many tries. Wait ten minutes, then try again." : error.message ?? "That didn't work. Try again.");
  return data as T;
}

export const signUp = (v: { name: string; email: string; password: string }) => ask(client.signUp.email(v));
/** True when the password was right and a code from their phone is needed too. */
export const signIn = async (v: { email: string; password: string }) => "twoFactorRedirect" in ((await ask(client.signIn.email({ ...v, rememberMe: true }))) ?? {});
const twoStep = <T,>(what: string, body: object) => ask(client.$fetch<T>(`/two-factor/${what}`, { method: "POST", body }));
/** A code from the authenticator app has 6 digits; anything else is one of the backup codes. */
export const giveCode = (code: string) => { const c = code.replace(/\s/g, ""); return twoStep(/^\d{6}$/.test(c) ? "verify-totp" : "verify-backup-code", { code: c }); };
export const startTwoStep = (password: string) => twoStep<{ totpURI: string; backupCodes: string[] }>("enable", { password });
export const stopTwoStep = (password: string) => twoStep("disable", { password });
export const signOut = () => ask(client.signOut());
export const changePassword = (currentPassword: string, newPassword: string) => ask(client.changePassword({ currentPassword, newPassword, revokeOtherSessions: false }));
/** "admin", the id of a role an admin made, or null for none. `extra` is what they may do on top of it. */
export type Extra = Exclude<Right, "admin">;
export interface Has { role: string | null; extra: Extra[] }
export interface Member extends Has { id: string; name: string; email: string; first: boolean; fixed: boolean; blocked: boolean; ready: boolean; seen: string | null }
export interface Role { id: string; name: string; may: Extra[] }
export interface Everyone { signups: boolean; people: Member[]; roles: Role[]; start: string | null }
export interface Login { id: string; on: string; made: string; seen: string }
const people = <T,>(path: string, body?: object) => ask(client.$fetch<T>(`/people/${path}`, body ? { method: "POST", body } : { method: "GET" }));
export const listPeople = () => people<Everyone>("list");
export const setSignups = (on: boolean) => people("signups", { on });
export const setStart = (role: string | null) => people("start", { role });
export const saveRole = (r: { id?: string; name: string; may: Extra[] }) => people<Role>("role", r);
export const removeRole = (id: string) => people("role-remove", { id });
export const logins = (id: string) => people<Login[]>(`logins?id=${encodeURIComponent(id)}`);
/** One sign-in, or without `login` all of them. */
export const endLogin = (id: string, login?: string) => people("sign-out", { id, login });
export const addPerson = (v: { name: string; email: string } & Has) => people<{ id: string; code: string }>("add", v);
export const changePerson = (v: { id: string; name?: string; email?: string; blocked?: boolean } & Partial<Has>) => people("change", v);
export const passwordLink = (id: string) => people<{ code: string }>("link", { id });
export const removePerson = (id: string) => people("remove", { id });
export const join = (code: string, password: string) => people<{ signIn: boolean; email: string }>("join", { code, password });
export const startPairing = () => ask(client.$fetch<{ code: string }>("/pair/start", { method: "POST", body: {} }));
export const finishPairing = (code: string) => ask(client.$fetch<{ ok: boolean }>("/pair/finish", { method: "POST", body: { code } }));
/** Allow or refuse an agent that asked to connect. Gives the address that takes the person back to it. */
export const answerAgent = async (oauth_query: string, accept: boolean) => (await ask(client.$fetch<{ url: string }>("/oauth2/consent", { method: "POST", body: { accept, oauth_query } }))).url;
