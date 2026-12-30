interface Install extends Event { prompt(): Promise<void> }
/** Chrome and Edge offer installing once, early, so it is kept until Settings asks for it. */
export let waiting: Install | null = null;
if (typeof window !== "undefined") {
  addEventListener("beforeinstallprompt", (e) => { e.preventDefault(); waiting = e as Install; dispatchEvent(new Event("installable")); });
  addEventListener("appinstalled", () => { waiting = null; dispatchEvent(new Event("installable")); });
}
