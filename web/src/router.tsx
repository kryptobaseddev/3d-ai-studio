import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRouter } from "@tanstack/react-router";
import { ApiError } from "./lib/api";
import { forgetPlace } from "./lib/place";
import { routeTree } from "./routeTree.gen";
import { Broken } from "./ui/Broken";
import { Page } from "./ui";

export function getRouter() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { staleTime: 5_000, retry: (n, e) => n < 2 && !(e instanceof ApiError && e.status >= 400 && e.status < 500) } },
  });
  return createRouter({
    routeTree, context: { queryClient }, scrollRestoration: true, defaultPreload: "intent", defaultPreloadStaleTime: 0,
    Wrap: ({ children }) => <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>,
    defaultErrorComponent: Broken,
    defaultNotFoundComponent: () => <Page title="Nothing here"><p>That page doesn't exist. <a href="/" onClick={forgetPlace}>Go to the start</a></p></Page>,
  });
}

declare module "@tanstack/react-router" {
  interface Register { router: ReturnType<typeof getRouter> }
}
