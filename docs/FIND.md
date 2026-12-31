# Finding models

The Find screen (`/find`) searches model sites, takes a pasted link to a model's page or to a file, and picks up downloads. Agents get
the same through `find_models` and `find_import`, and the chat's Claude also has `search_model_sites`. Code: `rust/find`, with its Python twin in
`harness/studio3d/find/` (change both, see docs/APP.md), `app/features/find.py`, `web/src/features/find/`.

## What each site allows (checked 2026-12-30)

| Site | In the app | Why |
| --- | --- | --- |
| Thingiverse | Search, pictures, license, one-tap import | [Official API](https://www.thingiverse.com/developers/getting-started). Needs a free App Token. 300 requests per 5 minutes |
| MakerWorld | Lists models, opens the page, takes the file the person downloaded | No public API. [Its terms](https://makerworld.com/en/user-agreement) (section 9) forbid robots, scraping and AI services reading the site |
| Printables | The same | No public API. The only official door is [Prusa MCP](https://www.prusa3d.com/p/prusa-mcp/), a beta for AI assistants that needs a Prusa account |
| Cults | The same | Its [API](https://cults3d.com/en/pages/graphql) gives titles and pictures, never the 3D files |
| MyMiniFactory | The same | [Official API](https://github.com/MyMiniFactory/api-documentation). Downloads need each person to sign in there through an app registered with them. Not built |
| STLBuddy | Opens the site, takes the file | No API found. It is a set of generators, not a library, and some downloads are paid |

Rules for this code: never fetch a page or file from MakerWorld, Printables, Cults, MyMiniFactory or STLBuddy (`link.py` refuses their file servers too), never use a site's private endpoints, never reuse
the person's sign-in there. The Thingiverse API terms page could not be read when this was written (it sits
behind a robot check); read it before publishing the
app to other people (Thingiverse limits an unapproved app to 10 users).

An AI assistant that also has Prusa's connector can search Printables with it: add `https://mcp.prusa3d.com/mcp` to the assistant.

## Results from sites without a search for apps

`web/src/server/find.server.ts` asks Claude's web search for model pages on those sites and shows the titles and links. It is a search
engine's index: neither the app nor Claude opens the pages. It uses the Claude key from Settings and the newest Opus, needs the
chat right, and costs $0.01 a search plus the tokens Claude reads. The same words within a day are not paid for again. Without a Claude key
the screen shows only the buttons that open each site. Outside agents use their own web search.

Opening a result gives two steps: open the page and download, then choose the file. The page is kept as the model's credit.

## A file's own address

`link.py` (Rust: `rust/find/src/link.rs`, tested by `cargo test -p studio3d-find`) fetches an STL, 3MF, OBJ, PLY, GLB or zip from any https address, up to 200 MB; GitHub's file pages work. The app
sits in a home network, so names that lead to a private address are refused and each redirect is checked again. It connects
directly, so a server that reaches the internet only through a proxy can't use it.

## Unused files

`tidy.py`. Zips and files that came in but were never picked are deleted after `STUDIO3D_KEEP_DAYS` days (`KEEP_DAYS` in Docker, 30, 0 for
never). Models that were picked stay until a person presses Clear under Settings, System, Unused files, or an agent calls `find_clear`;
that deletes only what no print, plate, design or chat note names, and nothing from the last day. The Library keeps its own copies.

## Connecting Thingiverse

On 2026-12-30 api.thingiverse.com answered a request from a cloud server, sent without a token, with a robot check. Home connections
and requests with a token are untested. If it happens, Find says so and offers the site's own search; the check is never worked around.

Settings, AI and tools, Finding models, Connect. The person makes a "Web App" at thingiverse.com/apps/create and pastes its App Token. It is
checked, then kept with the other keys, readable only by that user. `THINGIVERSE_TOKEN` also works. Agents can't set or read it.

## Downloads

The app looks in the Downloads folder of the computer it runs on, every 3 seconds while the screen is open. Set
`STUDIO3D_DOWNLOADS` for another folder (Docker needs one mounted). Zips are opened and the person picks a model. From a phone, use
Add a file or drop one on the page. If the app runs on a server or NAS, that is the usual way.

Credit is read, never guessed: title, creator and license from the 3MF's own notes, which MakerWorld writes; the site and page from
the address the browser stores with a download on a Mac or Linux. An STL often carries neither, and the screen says so. What is known
is kept per model: `GET /api/find/source?upload=<name>`.

Every file and picture request is limited to thingiverse.com, redirects included, and the token goes only to the API.
Results marked adult by Thingiverse are left out.
