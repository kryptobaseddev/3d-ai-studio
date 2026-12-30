import { createAuthClient } from "better-auth/react";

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
export const sessions = () => ask(client.listSessions());
export const endSession = (token: string) => ask(client.revokeSession({ token }));
type Rights = { admin: boolean; prints: boolean; chat: boolean; credits: boolean };
export interface Member extends Rights { id: string; name: string; email: string; first: boolean; blocked: boolean; ready: boolean; seen: string | null }
const people = <T,>(path: string, body?: object) => ask(client.$fetch<T>(`/people/${path}`, body ? { method: "POST", body } : { method: "GET" }));
export const listPeople = () => people<{ signups: boolean; people: Member[] }>("list");
export const setSignups = (on: boolean) => people("signups", { on });
export const addPerson = (v: { name: string; email: string } & Rights) => people<{ id: string; code: string }>("add", v);
export const changePerson = (v: { id: string; name?: string; email?: string; blocked?: boolean } & Partial<Rights>) => people("change", v);
export const passwordLink = (id: string) => people<{ code: string }>("link", { id });
export const removePerson = (id: string) => people("remove", { id });
export const join = (code: string, password: string) => people<{ signIn: boolean; email: string }>("join", { code, password });
export const startPairing = () => ask(client.$fetch<{ code: string }>("/pair/start", { method: "POST", body: {} }));
export const finishPairing = (code: string) => ask(client.$fetch<{ ok: boolean }>("/pair/finish", { method: "POST", body: { code } }));
/** Allow or refuse an agent that asked to connect. Gives the address that takes the person back to it. */
export const answerAgent = async (oauth_query: string, accept: boolean) => (await ask(client.$fetch<{ url: string }>("/oauth2/consent", { method: "POST", body: { accept, oauth_query } }))).url;
