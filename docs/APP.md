# The app

One server gives people the screens and API, and gives agents the MCP tools.

```bash
cd web && npm ci && npm run build && cd ..     # once, and after changing screens
./bin/studio3d app serve                       # this computer only
./bin/studio3d app serve --host 0.0.0.0        # phones on your network too
./bin/studio3d app pair                        # a new sign-in code
```

The displayed name is in `harness/studio3d/app/brand.json` and nowhere else. Don't write it in code, folders or commands.

## Adding an area

**Screen:** `web/src/features/<id>/index.tsx`, default export of the `Feature` type in `web/src/lib/feature.ts`. It is found by
itself. Give it an `order` to put it on the main bar (Make 1, Tools 2, Prints 3, Printers 4, Spools 5; five is the most a phone
fits). Use `also: ["/s"]` for extra addresses. Put its styles in the same folder and import them there. Shared parts are in
`web/src/ui`, colours and spacing are the variables at the top of `web/src/styles.css`.

**API:** `harness/studio3d/app/features/<id>.py` with `FEATURE = Feature("<id>", {"GET /api/<id>": handler})`. A handler takes a
`Request` and returns JSON data or a `Response`. End a route with `/*` to take everything below it, and use `*` as the method to
take every method, so `"* /api/spools/*"` hands a whole area to one function. A ValueError's message is shown to the person.

**MCP tools:** `mcp/server.py`, as before. The same list is served over stdio and at `/mcp`.

**Files:** a browser sends a file to `POST /api/upload` (raw body, `X-File-Name`) and gets `{upload: name}`. Turn that name into a
path with `req.app.upload_path(name)`. Never accept a path from a browser.

**Printing a model you made:** save its STL in `req.app.uploads` and return the file name; the screen then goes to
`/print?upload=<name>`, which handles orientation, fins, settings, slicing and approval for every feature.

**Several features need the slicer or heavy work:** hold `req.app.lock`.

## Who can do what

- A person signs in once per device with a one-time code, then a cookie keeps them in. Every `/api` and `/files` route needs it.
- An agent uses a key made in Settings, which opens `/mcp` only. So anything a person must decide (approve a print, spend
  money, save an access code) belongs in an API route and must never become an MCP tool.
- Changes need the `X-App: 1` header, which another website can't send. `api()` in `web/src/lib/api.ts` adds it.
- Requests must name an IP address, a plain machine name, a `.local` name or one listed in `STUDIO3D_HOSTS`.
