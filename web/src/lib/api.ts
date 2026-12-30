export const brand = __BRAND__;

export class ApiError extends Error {
  constructor(message: string, readonly status: number) { super(message); }
}

type Body = Record<string, unknown> | File | Blob;

/** GET when there is no body, POST when there is one. Errors carry a sentence fit to show. */
export async function api<T>(path: string, body?: Body, opts: { method?: string; signal?: AbortSignal; headers?: Record<string, string> } = {}): Promise<T> {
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
  if (r.status === 401) dispatchEvent(new Event("signed-out"));
  if (!r.ok) throw new ApiError(d.error || "Something went wrong.", r.status);
  return d as T;
}
