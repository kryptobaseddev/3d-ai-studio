import { z } from "zod";

/** What /api/connected says. Times are in seconds. */
export const AgentRow = z.object({
  id: z.string(), name: z.string(), site: z.string().nullable(), client: z.string().nullable(), app: z.string().nullable(), version: z.string().nullable(),
  made: z.number().nullable(), seen: z.number().nullable(), used: z.number().nullable(), last: z.object({ tool: z.string(), ok: z.boolean() }).nullable(),
  did: z.object({ what: z.string(), at: z.number() }).nullable(), today: z.number(), month: z.number(), prints: z.boolean(), credits: z.boolean(), reports: z.boolean(), until: z.number().nullable(),
});
export type AgentRow = z.infer<typeof AgentRow>;
export const DeviceRow = z.object({ id: z.string(), name: z.string(), what: z.string(), made: z.number(), seen: z.number(), until: z.number(), ip: z.string().nullable(), here: z.boolean(), told: z.boolean() });
export type DeviceRow = z.infer<typeof DeviceRow>;
export const Connected = z.object({ agents: z.array(AgentRow), devices: z.array(DeviceRow) });
export type Connected = z.infer<typeof Connected>;
export const CheckLine = z.object({ is: z.enum(["good", "bad", "unsure"]), says: z.string() });
export type CheckLine = z.infer<typeof CheckLine>;
