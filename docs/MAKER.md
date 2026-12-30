# Chat and photos to a printable model

The conversation runs on TanStack AI in the web server: `web/src/server/ai/`. Its tools run in the Python engine:
`harness/studio3d/maker/`, reached through `harness/studio3d/app/features/maker.py`. Tests: `tests/test_chat.py` (the whole
path, with a stand-in for Claude; build the screens first) and `tests/test_maker.py` (the tools).

| File in `web/src/server/ai/` | What it does |
|---|---|
| `chat.server.ts` | one message to Claude and back: model, effort, cost, errors in plain words, stop, picking up an answer again |
| `tools.server.ts` | asks the engine which tools exist and runs them there, passing on progress and questions |
| `store.server.ts` | the conversations, per person, in `chats.db` in the settings folder |

A person types what they want or adds a photo. Claude writes a small shape script, the app builds it, checks it and shows
Claude four views of the result, and Claude fixes what looks wrong before it answers. Sizes a person might change become
sliders, which rebuild the model without calling Claude.

## What it needs

| | Needed? | What to set up | Cost (checked 2026-12-30) |
|---|---|---|---|
| Claude | yes, for the chat | a Claude API key, pasted in Settings | Opus 5.6: $4 in / $20 out per million tokens |
| Meshy | no | a Meshy API key, pasted in Settings. Needs their Pro plan, $20 a month | 20 credits a shape, 4 a picture, asked every time |
| Blender | no | Blender 3.0+ with the MCP for Blender add-on running, `uv` on the computer, then turn it on in Settings | free |

A Claude app subscription can't power the in-app chat: Anthropic doesn't allow other apps to use claude.ai sign-ins. It does
work the other way round. Connect Claude to this app's MCP server and use `build_model` and the tools around it, see [MCP.md](MCP.md).

**Claude's 3D Builds** only runs inside the Claude apps and has no API. Export STL or 3MF there and attach the file here.

**Which Meshy connection:** photos and words go straight to Meshy's v2 API (v1 stops on 2027-03-15). Meshy's other tools come
from its hosted MCP server, `https://mcp.meshy.ai/mcp`; its npm server stops on the same date.

**Blender in Docker:** set `BLENDER_HOST=host.docker.internal`, and set `STUDIO3D_BLENDER_SHARED` to the path, on the computer
running Blender, of the folder that holds the chats (`<output>/_maker`).

**Which Claude:** always the newest Opus. The engine reads Claude's model list once an hour (`keys.model`) and picks the
newest active model in the Opus line. If the list can't be read, or a new model refuses the request, Opus 5.6 answers. The
chat and Settings show which one is in use. Costs are only added up for models whose price is in `chat.server.ts`.

**"Connected"** is only said after asking the service (`POST /api/maker/test`), which is free: Claude's model list, Meshy's
credit balance, and the Blender add-on's status. A key the service refuses is not saved.

**Meshy and Blender together:** don't put the Meshy key in the Blender add-on, because agents could then spend credits there
without a yes. The app makes the Meshy shape and hands Blender the file, `current-model.stl` in the chat's exchange folder.

## What it can do

Besides making and changing models, the chat can see the printers and filament, set what is loaded, pause, resume and cancel,
start from one of the ready-made designs, get a model ready to print, and find, explain, change, save and undo
any print or filament setting (`easy/options.py` keeps each one in a safe range; it needs Bambu Studio on the machine). It can ask to print, but the print starts only when the person presses the
button. Those tools are in `maker/shop.py` and are not offered to outside agents.

**From any page:** `web/src/features/chat/Dock.tsx` is the button and side panel on every page except Home and a chat's own page.
`dock.ts` turns the page's address into a short reference such as `print:JOB`, which goes along with each message; `maker/screen.py`
looks it up and tells Claude in a line. A new kind of page needs a line in both. To open the panel from a page, call
`openDock("first words")`. `change_print` renames a print, or remakes it in place with other settings or the chat's model, and the page follows.

**Pictures:** Claude can't draw. `make_picture` uses Meshy's text to image (or image to image, to change one) after a yes. `sculpt`
then shows that picture beside its own question, so nothing becomes 3D without the person approving the picture.

**Opening what is already there.** `open_model` takes `print:JOB`, `design:NAME`, `template:ID`, `file:UPLOAD` or `version:N` and makes it the
chat's current model; pages do the same with `POST /api/maker/open`. How a model was made is kept beside every file the app makes
(`harness/studio3d/origin.py`: a `.origin` file by an upload, `origin.json` in a print's folder), so a print opens with its settings or script. A plain
STL has none, and the app says so. `measure_model` reads faces, holes and posts off it and `compare_model` gives the overlap in percent, so Claude
can build an adjustable copy and say how close it is.

**Settings** on a script can be numbers, words, choices, switches or colours. Moving one rebuilds the model at once; in-between versions are thrown away.
`save_template` keeps a script model as a template on this computer only: template files that hold a script are refused.

Adding other MCP servers in Settings is not built.

## Rules

- A tool that needs a yes waits inside the engine until a signed-in person answers. Nothing Claude or the web server sends
  can answer it.

- Paid steps wait for a yes from the person. A yes covers one attempt at exactly what was shown and lasts 30 minutes. No tool
  can answer. An outside agent skips the question only if the person switched that on for it in Settings.
- Meshy tools that aren't in the price list in `extras.py` are refused, so a new paid tool can't slip through.
- Blender runs in the add-on's safe mode with usage reporting off. Its paid cloud tools are hidden.
- A model must pass the print check before it goes to slicing. If it fails, only the person can choose to carry on.
- Photos are shrunk and lose their location data before they go anywhere.
- Keys are stored in `maker.json` in the settings folder, readable only by the owner, and are never sent back to the page.
- Chat history is only ever added to. Claude rejects its own earlier thinking if anything before it was edited.
