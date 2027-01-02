/**
 * What a role can let a person do. An admin may do all of it. The engine's side is rust/app/src/auth.rs.
 * Which roles there are, and who has which, is in roles.server.ts. A new right goes here, there, and in ABOUT in features/settings/People.tsx.
 */
export const RIGHTS = ["prints", "filament", "settings", "share", "agents", "chat", "credits"] as const;
export type Right = (typeof RIGHTS)[number] | "admin";

/** Who is asking, as the rest of the server sees them. */
export interface Person { id: string; name: string; email: string; admin: boolean; home: string; may: Right[] }

const NO: Record<Right, string> = {
  admin: "Only an admin can do that.", prints: "An admin hasn't given you the printers yet.",
  filament: "An admin hasn't let you change filament yet.", settings: "An admin hasn't let you change saved print settings yet.",
  share: "An admin hasn't let you share with others yet.", agents: "An admin hasn't let you connect agents yet.", chat: "An admin hasn't given you the chat yet.", credits: "An admin hasn't let you spend Meshy credits yet.",
};
export const refusal = (r: Right) => Response.json({ error: NO[r] }, { status: 403 });

/**
 * The engine's routes that need more than being signed in. This is the one list. A path ending in * takes everything below it, and the first match counts. tests/people.test.mjs fails when a
 * new changing route is in neither this list nor its own.
 */
const RULES: [method: "GET" | "POST" | "*", path: string, right: Right | null][] = [
  ["POST", "/api/printer/save", "admin"], ["POST", "/api/printer/remove", "admin"], ["POST", "/api/printer/allow", "admin"], ["POST", "/api/printer/discover", "admin"],
  ["POST", "/api/printer/filament", "filament"], ["POST", "/api/printer/*", "prints"], ["GET", "/api/printer/camera.mjpg", "prints"], ["GET", "/api/printer/models", "prints"], ["GET", "/api/printer/files", "prints"], ["GET", "/api/printer/file", "prints"], ["GET", "/api/printer/report", "admin"],
  ["POST", "/api/print/refuse", null], ["POST", "/api/print/*", "prints"],
  ["POST", "/api/spools/list", null], ["POST", "/api/spools/get", null], ["POST", "/api/spools/find", null], ["POST", "/api/spools/address", null], ["POST", "/api/spools*", "filament"],
  ["POST", "/api/print-settings/save", "settings"], ["POST", "/api/print-settings/undo", "settings"], ["POST", "/api/print-settings/delete", "settings"],
  // a run sets what later prints use, for everyone. Printing its tests goes through /api/print, and calibrating through /api/printer
  ["POST", "/api/optimize*", "settings"], ["POST", "/api/problems/tell", null], ["POST", "/api/care/done", "prints"],
  ["POST", "/api/maker/keys", "admin"], ["POST", "/api/maker/test", "admin"], ["POST", "/api/maker/blender", "admin"], ["POST", "/api/maker/engine", "admin"], ["POST", "/api/slicer/*", "admin"],
  ["POST", "/api/find/connect", "admin"],
  ["POST", "/api/account/agent", "agents"],
  // these open a window on the computer running the app
  ["POST", "/api/open", "admin"], ["POST", "/api/open-connect", "admin"],
  ["*", "/api/updates*", "admin"], ["*", "/api/backups*", "admin"], ["*", "/api/storage*", "admin"], ["*", "/api/shelf/folder", "admin"],
];

export function needed(method: string, path: string): Right | null {
  const m = method === "HEAD" ? "GET" : method;
  // the engine reads %2F and friends as what they stand for, so this must as well
  let p: string;
  try { p = decodeURIComponent(path); } catch { return "admin"; }
  return RULES.find(([how, at]) => (how === "*" || how === m || (how === "POST" && m !== "GET")) && (at.endsWith("*") ? p.startsWith(at.slice(0, -1)) : p === at))?.[2] ?? null;
}
