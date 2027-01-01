# MCP: agents using the app

Settings, Connections, Connect an agent: pick the app it runs in, name it, and paste what it shows. Each agent gets its own
key, so one can be removed without touching the others. Give each computer its own. The app must be reachable from where the agent runs: `localhost` on the same
computer, the app's network address otherwise. claude.ai reaches it only
at a public https address.

**The name.** The server calls itself "Bambuly MCP" (`me()` in `app/agents.py`, and `resource_name` in the sign-in's description). Claude fills in a
name of its own when a connector is added, seen to come from the web address before the server has said anything: `run.example.com` gives "Example MCP". Change it in that
form, or later under Customize, Connectors.

**Claude without a key.** When `STUDIO3D_URL` is an https address the internet can reach, Settings also offers the Claude app: add the app's `/mcp`
address in Claude under Customize, Connectors, sign in here, press Allow. This covers claude.ai, Claude Desktop and the phone apps. The agent then
shows in Settings like any other, switches off, and removing it there ends it at once. Claude Code can sign in this way too, also at
`http://localhost:8765/mcp` on the app's own computer when `STUDIO3D_URL` is empty.

A key belongs to the person who made it. The agent sees their things only, and can do what an admin lets that person do.

Agents get everything a person can do in the app: printers, print jobs, all print and filament settings, spools, files, finding
models, the design tools, and building models from scripts. Ask one for `overview` to see it work.

**The list is short on purpose.** An agent reads the whole list before it does anything, and some apps stop at 40 tools. `tools/list` gives the 33
in `DAILY` (`app/agents.py`); `find_tools` finds the rest and `use_tool` runs them. Add `?tools=all` to the address, or `--all-tools` to
`studio3d mcp`, for an app that loads tools as needed.

What needs the person:

| | |
|---|---|
| Starting a print | A yes on the job's page, unless "Start prints without asking me" is on for that agent. It must also say the build plate is on and empty. The printer needs Developer Mode and its own "Start prints from this app" switch |
| Spending Meshy credits | A yes in the app, unless "Spend Meshy credits without asking me" is on for that agent |
| A problem report or an idea | `report_prepare` only leaves it for the person, and only when "Prepare reports for me" is on for that agent. They read it, change it and open it on GitHub themselves. No tool can send one |
| Working in an open Blender file, or setting Blender up the first time | A yes in the app |
| Setting up OrcaSlicer, the second slicer | An admin presses Set up in Settings, AI and tools |
| Heating, fans, moving, homing, loading, unloading and calibrating | Only in the app for now: tried only on a simulated printer |
| Adding or removing printers, access codes, API keys, these switches | Only in the app. There is no tool for them |

## Connections

`/settings/connections` lists what can use the app as this person: their agents (`app/auth.py`) and the browsers and phones they are signed in on
(Better Auth's sessions, with a name and last use in `logins`). `web/src/server/connected.server.ts` puts the two together at `/api/connected`; the
screens are in `web/src/features/settings/connected/`.

- **Used** means it ran a tool. Agents' apps also call just to see what there is; that only moves "last contact". Calls are counted per day for 30 days,
  kept in memory and written once a minute at most, so a crash can lose a minute of counting.
- **The check** can't call an agent, because agents only call us. It tries the public address without a key, looks at the key or sign-in, asks for the tool list
  the way the agent would, and then waits for the agent's next call.
- Steps for another app are one entry in `apps.ts`. Take them from that app's own documentation.

## Adding a tool

In the feature's own file:

```python
from ..agents import Call, picture
from ..web import Feature, Tool, text

def _t_get(call: Call, thing: str) -> dict:
    return {"file": thing, "link": call.link(path)}

FEATURE = Feature("things", {…}, tools=[
    Tool("thing_get", "What it does, when to use it, what to do with the answer.", _t_get, {"thing": text()}, ("thing",), "read"),
])
```

- `call.app` is what a route has as `req.app`. `call.file(name)` turns a file the agent names into a path; never accept a path
  yourself. `call.link(path)` gives an address (or, over stdio, the path) to fetch a file from. `call.page("/prints")` is a screen to send the person to.
- Return JSON data, or a list of content blocks to include `picture(path)`.
- The last argument is `"read"`, `"change"` or `"careful"` (can't be undone). Agents' apps use it to decide what to confirm.
- Add `needs="prints"` for a tool that touches printers or filament, and `needs="admin"` for one that changes the app itself.
- Before starting a print check `call.may("prints")`, and before spending check `call.may("credits")`; otherwise leave a question for the person. `call.may("reports")` has no such question: the tool refuses.
  Say what was done with `call.did("…")`, which shows beside the agent in Settings.
- Raise `ValueError` with a sentence that tells the agent what to do instead.
- Work over 45 seconds is handed over by itself: the agent gets `working` and calls `work_wait`.
- The modeling tools in `maker/tools.py` appear here too, with a `project` added. Don't list them twice.

## Signing in

`web/src/server/connect.server.ts` sets up Better Auth's MCP plugin (OAuth). An agent names itself with a web address that describes it (CIMD); it
can't register itself here, so agents that need that (dynamic registration) use a key. The Allow page (`/connect`) shows every time. A token is
good for an hour and renews itself for 30 days; each call also checks that the agent is still in Settings and its person may still use the
app. Only the four `/oauth2` addresses this needs answer, all others of the plugin are shut. Tests: `tests/test_connect.py`.

## Protocol

`app/agents.py` speaks the 2026-07-28 protocol and the handshake ones back to 2024-11-05. It is stateless and answers each POST with one JSON
message. `studio3d mcp` is the same list over stdio, for an agent on the app's computer; it holds no key, so it always has to ask.
Files travel at `/mcp/files/<ticket>`: hard to guess, for one file, gone within the hour.

Tests: `tests/test_mcp.py`, with the official Python client; the Connections page's are in `tests/test_connect.py`.
