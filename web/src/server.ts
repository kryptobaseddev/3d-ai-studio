import { createServerEntry } from "@tanstack/react-start/server-entry";
import { createStartHandler, defaultStreamHandler } from "@tanstack/react-start/server";

const answer = createStartHandler(defaultStreamHandler);

/** What answers every request. A phone that leaves in the middle of one is no error, so it isn't written down as one. */
export default createServerEntry({
  async fetch(request, ...more) {
    try { return await answer(request, ...more); }
    catch (e) {
      if (request.signal.aborted) return new Response(null, { status: 499 });
      throw e;
    }
  },
});
