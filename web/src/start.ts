import { createMiddleware, createStart } from "@tanstack/react-start";
import { gate } from "./server/gate.server";

/** Every request passes here first, pages and data alike. */
const door = createMiddleware().server(({ next, request }) => gate(request, next));
export const startInstance = createStart(() => ({ requestMiddleware: [door] }));
