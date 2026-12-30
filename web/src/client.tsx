import "./lib/install";
import { StartClient } from "@tanstack/react-start/client";
import { StrictMode, startTransition } from "react";
import { hydrateRoot } from "react-dom/client";

startTransition(() => { hydrateRoot(document, <StrictMode><StartClient /></StrictMode>); });

// Lets the app be installed and open at once. Browsers allow it only on this computer or over HTTPS.
if (import.meta.env.PROD && "serviceWorker" in navigator) void navigator.serviceWorker.register("/sw.js").catch(() => {});
