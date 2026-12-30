import { queryOptions } from "@tanstack/react-query";
import type { z } from "zod";

export const brand = __BRAND__;

export class ApiError extends Error {
  constructor(message: string, readonly status: number) { super(message); }
}

type Body = Record<string, unknown> | File | Blob;
interface Opts { method?: string; signal?: AbortSignal; headers?: Record<string, string> }

/** GET when there is no body, POST when there is one. Errors carry a sentence fit to show. */
export async function api<T>(path: string, body?: Body, opts: Opts = {}): Promise<T> {
  const init: RequestInit = { method: opts.method ?? (body ? "POST" : "GET"), signal: opts.signal, headers: { "X-App": "1", ...opts.headers } };
  if (body instanceof Blob) {
    init.body = body;
    if (body instanceof File) (init.headers as Record<string, string>)["X-File-Name"] = encodeURIComponent(body.name);
  } else if (body) init.body = JSON.stringify(body);
  let r: Response;
  try {
    r = await fetch(path, init);
  } catch (e) {
    if (e instanceof DOMException) throw e;
    throw new ApiError("Can't reach the app. Check that it is still running.", 0);
  }
  const d = await r.json().catch(() => ({}));
  opts.signal?.throwIfAborted();            // left halfway: not an empty answer
  if (r.status === 401) dispatchEvent(new Event("signed-out"));
  if (!r.ok) throw new ApiError(d.error || "Something went wrong.", r.status);
  return d as T;
}

/** The same, with the answer checked against a schema, so its type is a fact and not a hope. */
export async function call<S extends z.ZodType>(schema: S, path: string, body?: Body, opts?: Opts): Promise<z.infer<S>> {
  const r = schema.safeParse(await api<unknown>(path, body, opts));
  if (r.success) return r.data;
  console.error(path, r.error);
  throw new ApiError("The app sent something this page doesn't understand. Reload the page; if it stays, the app needs an update.", 0);
}

/** For useQuery and for refreshing: `useQuery(load("/api/jobs", Jobs))`, `invalidateQueries({ queryKey: ["/api/jobs"] })`. */
export const load = <S extends z.ZodType>(path: string, schema: S) =>
  queryOptions({ queryKey: [path.split("?")[0], path.split("?")[1] ?? ""] as const, queryFn: ({ signal }) => call(schema, path, undefined, { signal }) });
