# Chat and photos to a printable model

The conversation runs on TanStack AI in the web server: `web/src/server/ai/`. Its tools run in the engine:
`rust/chat` and `rust/maker`, reached through `rust/app/src/features/maker.rs`. What they are called and take is in `harness/studio3d/maker/chat.json`. Tests: `tests/chat.test.mjs` (the whole
path, with a stand-in for Claude; build the screens first), `tests/paid.test.mjs` and the chat's tapes.

| File in `web/src/server/ai/` | What it does |
|---|---|
| `chat.server.ts` | one message to Claude and back: model, effort, what it used, errors in plain words, stop, picking up an answer again |
| `tools.server.ts` | asks the engine which tools exist and runs them there, passing on progress and questions |
| `store.server.ts` | the conversations, per person, in `chats.db` in the settings folder |

**Finding a chat again:** chats stay until the account is removed; nothing cleans them up. `/chats`, Home and the chat beside a page list them from `GET /api/chats`, under the name
of the chat's newest model, or the first words when there is none. A model made in a chat without words, or whose words are gone, is listed as well. `POST /api/chats` and the tool
`name_model` give another name, which later versions keep (`Work::call_it` in `rust/chat/src/work.rs`). How agents should name models is in `registry/skills/cad-authoring/SKILL.md`,
"Naming a model": the chat gets it with its guide, and other agents read it before their first script.

A person types what they want or adds a photo. Claude writes a small shape script, the app builds it, checks it and shows
Claude four views of the result, and Claude fixes what looks wrong before it answers. Sizes a person might change become
sliders, which rebuild the model without calling Claude.

## What it needs

| | Needed? | What to set up | Cost (checked 2026-12-30) |
|---|---|---|---|
| Claude | yes, for the chat | a Claude API key, pasted in Settings | Opus 5.6: $4 in / $20 out per million tokens |
| Meshy | no | a Meshy API key, pasted in Settings. Needs their Pro plan, $20 a month | 20 credits a shape, 4 a picture, asked every time |
| Sculta | no | nothing: 3 MB, fetched the first time it is used | free |
| Blender | no | press Set up in Settings, or say yes when Claude asks: the app fetches it. It has no window. About 1 GB | free |
| Your own open Blender | no | the switch in Settings puts the [MCP for Blender](https://github.com/ahujasid/mcp-for-blender) add-on in. Only shown where Blender is installed | free |

A Claude app subscription can't power the in-app chat: Anthropic doesn't allow other apps to use claude.ai sign-ins. It does
work the other way round. Connect Claude to this app's MCP server and use `build_model` and the tools around it, see [MCP.md](MCP.md).

**Claude's 3D Builds** only runs inside the Claude apps and has no API. Export STL or 3MF there and attach the file here.

**Which Meshy connection:** photos and words go straight to Meshy's v2 API (v1 stops on 2027-03-15). Meshy's other tools come
from its hosted MCP server, `https://mcp.meshy.ai/mcp`; its npm server stops on the same date.

**Your open Blender, from Docker:** set `BLENDER_HOST=host.docker.internal`, and set `STUDIO3D_BLENDER_SHARED` to the path, on the computer
running Blender, of the folder that holds the chats (`<output>/_maker`).

**Which Claude:** always the newest Opus. The engine reads Claude's model list once an hour (`rust/maker/src/keys.rs`) and picks the
newest active model in the Opus line. If the list can't be read, or a new model refuses the request, Opus 5.6 answers. The
chat and Settings show which one is in use. Costs are only added up for models whose price is in `chat.server.ts`.

**"Connected"** is only said after asking the service (`POST /api/maker/test`), which is free: Claude's model list, Meshy's
credit balance, and the Blender add-on's status. A key the service refuses is not saved.

## Sculta and Blender without a window

`rust/maker/src/engines.rs` runs both as separate programs, one job at a time: a script and maybe an STL go in, STLs come out. The chat and
outside agents use them through `shape_model`, and read `modelling_guide` first. Settings on such a model work like any other's.

- **Which one:** Sculta (0.6.0, WebAssembly on Node) starts in a tenth of a second and does blends, bends, noise and remeshing. It refuses
  meshes over 200,000 faces and some broken ones. Blender (`bpy` from PyPI) does everything else and takes about a second and 300 MB of memory.
  Straight-sided parts stay with `build_model`: our own kernel is as quick, and its scripts can become templates.
- **Why not MCP for Blender for this:** its add-on refuses to run without a window (`blender -b`). It is only used for the person's open Blender.
- **Setting up:** the app fetches Blender's own package and the Python it runs on into `engines/` in the settings folder, and unpacks them itself. Addresses and
  hashes are pinned in `maker/engines/blender.json`; to update, change `NOW` or `OLD` in `engines.rs` and run `node scripts/blender_files.mjs`.
  Intel Macs and macOS 12 or older get Blender 4.5. There is none for ARM Linux.
- **Safety:** a Blender script is checked before it runs (`refuse` in `engines/allowed.py`, by the same Python that runs it) and watched while it runs (an audit hook in `blender_job.py`): no files,
  programs, network, add-ons or preferences. Sculta scripts have no way to ask for any of that. Keys are never in their environment.
- `tests/models.test.mjs` and the tapes run the real programs when `STUDIO3D_ENGINES` names a folder that has them.

**Meshy and Blender together:** don't put the Meshy key in the Blender add-on, because agents could then spend credits there
without a yes. The app makes the Meshy shape and hands Blender the file, `current-model.stl` in the chat's exchange folder.

## What it can do

Besides making and changing models, the chat can see the printers and filament, set what is loaded, pause, resume and cancel,
start from one of the ready-made designs, get a model ready to print, and find, explain, change, save and undo
any print or filament setting (`rust/settings` keeps each one in a safe range; it needs Bambu Studio on the machine). It can ask to print, but the print starts only when the person presses the
button. Those tools are in `rust/chat/src/shop.rs` and are not offered to outside agents.

**From any page:** `web/src/features/chat/Dock.tsx` is the button and side panel on every page except Home and a chat's own page.
`dock.ts` turns the page's address into a short reference such as `print:JOB`, which goes along with each message; `rust/chat/src/views.rs`
looks it up and tells Claude in a line. A new kind of page needs a line in both. To open the panel from a page, call
`openDock("first words")`. `change_print` renames a print, or remakes it in place with other settings or the chat's model, and the page follows.

**Pictures:** Claude can't draw. `make_picture` uses Meshy's text to image (or image to image, to change one) after a yes. `sculpt`
then shows that picture beside its own question, so nothing becomes 3D without the person approving the picture.

**Opening what is already there.** `open_model` takes `print:JOB`, `design:NAME`, `template:ID`, `file:UPLOAD` or `version:N` and makes it the
chat's current model; pages do the same with `POST /api/maker/open`. How a model was made is kept beside every file the app makes
(`rust/designs/src/origin.rs`: a `.origin` file by an upload, `origin.json` in a print's folder), so a print opens with its settings or script. A plain
STL has none, and the app says so. `measure_model` reads faces, holes and posts off it and `compare_model` gives the overlap in percent, so Claude
can build an adjustable copy and say how close it is.

**Settings** on a script can be numbers, words, choices, switches or colors. Moving one rebuilds the model at once; in-between versions are thrown away.
`save_template` keeps a script model as a template on this computer only: template files that hold a script are refused.

Adding other MCP servers in Settings is not built.

**Who it is:** `system` in `maker/chat.json` says it is the app itself (the name comes from `brand.json`), what it can do here, and never to send people to
another slicer. Keep the "What you can do here" part true when a feature lands. This text is cached, so it must not change from message to message;
what changes goes in `facts` (`rust/chat/src/views.rs`), which travels with the message.

**Controls in an answer:** the `show` tool (`web/src/features/chat/show.ts`, drawn by `ShowCard.tsx`) lets it put together buttons, colors, sizes, facts,
a before-and-after or a live printer. It picks from our parts and never sends code. A press sends its words as the person's next message; `live` fields
change the model directly. `show` ends the turn. It can't start a print or spend credits: those keep their own cards.

**Files people add:** `web/src/lib/files.ts` looks at a picked file's first bytes and gives it the right name. No file button for models may have an
`accept`: iPhones gray out STL and 3MF when it is there. `rust/find/src/attach.rs` keeps a model in `_uploads` with its creator and license, like every other
model, and `_maker/_attached/ID.json` only points to it, so clearing uploads is safe: a chat keeps its own copy of what it opened. A zip with several
models waits until one is chosen. Turning a 3MF into the chat's model drops its colors and separate objects; `use_file` says so and the plate keeps them.

**Finding models:** the chat's `find_models` and `get_model` use `rust/find` and follow its rules, see [FIND.md](FIND.md). Results show as a card
(`FoundCard.tsx`); sites that only let people download open beside the app.

**The plate:** the chat's `plate` and `plate_ready` tools use the same actions as the plate page and the outside agents. "current" is the chat's
own model. The page picks up changes by itself, and the person can undo them. Opening a plate from a chat takes the talk along.

**Memory:** `web/src/server/ai/memory.server.ts` has the tools `remember`, `keep_note`, `keep_setting`, `forget` and `past_chats`. What they keep is in AKB ([KNOW.md](KNOW.md)). It is
told at the start of a chat, and again only after it changes. The person reads, corrects and deletes it in Settings.

**TanStack AI:** used for the agent loop, tools, streaming and reconnecting, and Markdown (`TextPart` from `@tanstack/ai-react/ui`). Not used, checked 2026-12-30:
`@tanstack/ai-memory` (no SQLite, and it edits the system text on every recall, which breaks the cache), `@tanstack/ai-generative-ui` (in the docs, not on npm),
and its approvals (ours are checked in the engine, where a changed browser can't skip them).

## Rules

- A tool that needs a yes waits inside the engine until a signed-in person answers. Nothing Claude or the web server sends
  can answer it.

- Paid steps wait for a yes from the person. A yes covers one attempt at exactly what was shown and lasts 30 minutes. No tool
  can answer. An outside agent skips the question only if the person switched that on for it in Settings.
- Meshy tools that aren't in the price list in `rust/maker/src/extras.rs` are refused, so a new paid tool can't slip through.
- The connections to Meshy's MCP and to an open Blender stay open for five quiet minutes (`rust/maker/src/mcp.rs`). A paid call is never
  sent twice without Meshy's `request_id`.
- The person's open Blender runs in the add-on's safe mode with usage reporting off. Its paid cloud tools are hidden.
- A model must pass the print check before it goes to slicing. If it fails, only the person can choose to carry on.
- Photos are shrunk and lose their location data before they go anywhere.
- Keys are stored in `maker.json` in the settings folder, readable only by the owner, and are never sent back to the page.
- Chat history is only ever added to. Claude rejects its own earlier thinking if anything before it was edited.
