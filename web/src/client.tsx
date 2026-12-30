import "./lib/install";
import { work } from "./lib/work";
import { installed } from "./lib/place";
import { StartClient } from "@tanstack/react-start/client";
import { StrictMode, startTransition } from "react";
import { hydrateRoot } from "react-dom/client";

work.tidy();
startTransition(() => { hydrateRoot(document, <StrictMode><StartClient /></StrictMode>); });

// Asks the browser not to clear what is kept here when the device runs low on space. An installed app usually gets that without a question.
if (installed()) void navigator.storage?.persist?.().catch(() => {});

// Lets the app be installed and open at once. Browsers allow it only on this computer or over HTTPS.
if (import.meta.env.PROD && "serviceWorker" in navigator) void navigator.serviceWorker.register("/sw.js").catch(() => {});
