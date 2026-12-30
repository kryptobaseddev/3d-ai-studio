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
export const signIn = (v: { email: string; password: string }) => ask(client.signIn.email({ ...v, rememberMe: true }));
export const signOut = () => ask(client.signOut());
export const changePassword = (currentPassword: string, newPassword: string) => ask(client.changePassword({ currentPassword, newPassword, revokeOtherSessions: false }));
export const sessions = () => ask(client.listSessions());
export const endSession = (token: string) => ask(client.revokeSession({ token }));
export const startPairing = () => ask(client.$fetch<{ code: string }>("/pair/start", { method: "POST", body: {} }));
export const finishPairing = (code: string) => ask(client.$fetch<{ ok: boolean }>("/pair/finish", { method: "POST", body: { code } }));
