# Finding models

The Find screen (`/find`) searches model sites, takes a pasted link, and picks up downloads. Agents get the same through
`find_models` and `find_import`. Code: `harness/studio3d/find/`, `app/features/find.py`, `web/src/features/find/`.

## What each site allows (checked 2026-12-30)

| Site | In the app | Why |
| --- | --- | --- |
| Thingiverse | Search, pictures, licence, one-tap import | [Official API](https://www.thingiverse.com/developers/getting-started). Needs a free App Token. 300 requests per 5 minutes |
| MakerWorld | Opens the site, then picks up the download | No public API. [Its terms](https://makerworld.com/en/user-agreement) (section 9) forbid robots, scraping and AI services reading the site |
| Printables | Opens the site, then picks up the download | No public API. The only official door is [Prusa MCP](https://www.prusa3d.com/p/prusa-mcp/), a beta for AI assistants that needs a Prusa account |
| STLBuddy | Opens the site, then picks up the download | No API found. It is a set of generators, not a library, and some downloads are paid |

Rules for this code: never fetch a MakerWorld, Printables or STLBuddy page, never use a site's private endpoints, never reuse
the person's sign-in there. The Thingiverse API terms page could not be read when this was written; read it before publishing the
app to other people (Thingiverse limits an unapproved app to 10 users).

An AI assistant that also has Prusa's connector can search Printables with it: add `https://mcp.prusa3d.com/mcp` to the assistant.

## Connecting Thingiverse

Settings, Finding models, Connect. The person makes a "Web App" at thingiverse.com/apps/create and pastes its App Token. It is
checked, then kept with the other keys, readable only by that user. `THINGIVERSE_TOKEN` also works. Agents can't set or read it.

## Downloads

The app looks in the Downloads folder of the computer it runs on, every 3 seconds while the screen is open. Set
`STUDIO3D_DOWNLOADS` for another folder (Docker needs one mounted). Zips are opened and the person picks a model. From a phone, use
Add a file.

Credit is read, never guessed: title, creator and licence from the 3MF's own notes, which MakerWorld writes; the site and page from
the address the browser stores with a download on a Mac or Linux. An STL often carries neither, and the screen says so. What is known
is kept per model: `GET /api/find/source?upload=<name>`.

Every file and picture request is limited to thingiverse.com, redirects included, and the token goes only to the API.
Results marked adult by Thingiverse are left out.
