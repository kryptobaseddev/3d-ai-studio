# Chat and photos to a printable model

Code: `harness/studio3d/maker/`. Web routes: `harness/studio3d/app/features/maker.py`. Tests: `tests/test_maker.py`.

A person types what they want or adds a photo. Claude writes a small shape script, the app builds it, checks it and shows
Claude four views of the result, and Claude fixes what looks wrong before it answers. Sizes a person might change become
sliders, which rebuild the model without calling Claude.

## What it needs

| | Needed? | What to set up | Cost (checked 2026-12-30) |
|---|---|---|---|
| Claude | yes, for the chat | a Claude API key, pasted in Settings | Opus 5.6: $4 in / $20 out per million tokens. Each reply reports its own cost |
| Meshy | no | a Meshy API key, pasted in Settings. Needs their Pro plan, $20 a month | 20 credits a shape, asked every time |
| Blender | no | Blender 3.0+ with the MCP for Blender add-on running, `uv` on the computer, then turn it on in Settings | free |

A Claude app subscription can't power the in-app chat: Anthropic doesn't allow other apps to use claude.ai sign-ins. It does
work the other way round. Connect Claude to this app's MCP server and use `maker_tools`, `maker_attach` and `maker_use`.

**Claude's 3D Builds** only runs inside the Claude apps and has no API. Export STL or 3MF there and attach the file here.

**Which Meshy connection:** photos and words go straight to Meshy's v2 API (v1 stops on 2027-03-15). Meshy's other tools come
from its hosted MCP server, `https://mcp.meshy.ai/mcp`; its npm server stops on the same date.

**Blender in Docker:** set `BLENDER_HOST=host.docker.internal`, and set `STUDIO3D_BLENDER_SHARED` to the path, on the computer
running Blender, of the folder that holds the chats (`<output>/_maker`).

## Rules

- Paid steps wait for a yes from the person. A yes covers one attempt at exactly what was shown and lasts 30 minutes. No MCP
  tool can answer.
- Meshy tools that aren't in the price list in `extras.py` are refused, so a new paid tool can't slip through.
- Blender runs in the add-on's safe mode with usage reporting off. Its paid cloud tools are hidden.
- A model must pass the print check before it goes to slicing. If it fails, only the person can choose to carry on.
- Photos are shrunk and lose their location data before they go anywhere.
- Keys are stored in `maker.json` in the settings folder, readable only by the owner, and are never sent back to the page.
- Chat history is only ever added to. Claude rejects its own earlier thinking if anything before it was edited.
