import { z } from "zod";
import { load } from "../../lib/api";

export const Version = z.object({ revision: z.string(), at: z.string().nullish(), version: z.string().nullish() });
export const Kind = z.enum(["new", "better", "fixed"]);
export type Kind = z.infer<typeof Kind>;
const Release = z.object({ at: z.string(), out: z.string(), version: z.string().nullable(), title: z.string(), items: z.array(z.object({ kind: Kind, name: z.string().nullable(), text: z.string() })) });
export type Release = z.infer<typeof Release>;
export const changes = load("/api/updates/changes", z.object({
  here: Version.nullable(), new: Version.nullable(), update: z.enum(["read", "unread"]).nullable(), coming: z.array(Release), releases: z.array(Release),
}));

export const when = (at: string) => new Date(at).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
/** What to call a version: its number, or the start of its commit when it was built without one. */
export const called = (v: z.infer<typeof Version>) => v.version ?? v.revision.slice(0, 7);
