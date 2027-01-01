# MCP: agents using the app

Settings, Connections, Connect an agent: pick the app it runs in, name it, and paste what it shows. Each agent gets its own
key, so one can be removed without touching the others. Give each computer its own. The app must be reachable from where the agent runs: `localhost` on the same
computer, the app's network address otherwise. claude.ai reaches it only
at a public https address.

**The name.** The server calls itself "Bambuly MCP" (`rust/app/src/agents.rs`, and `resource_name` in the sign-in's description). Claude fills in a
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
under `daily` in `app/tools.json`; `find_tools` finds the rest and `use_tool` runs them. Add `?tools=all` to the address, or `--all-tools` to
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

`/settings/connections` lists what can use the app as this person: their agents (`rust/app/src/auth.rs`) and the browsers and phones they are signed in on
(Better Auth's sessions, with a name and last use in `logins`). `web/src/server/connected.server.ts` puts the two together at `/api/connected`; the
screens are in `web/src/features/settings/connected/`.

- **Used** means it ran a tool. Agents' apps also call just to see what there is; that only moves "last contact". Calls are counted per day for 30 days,
  kept in memory and written once a minute at most, so a crash can lose a minute of counting.
- **The check** can't call an agent, because agents only call us. It tries the public address without a key, looks at the key or sign-in, asks for the tool list
  the way the agent would, and then waits for the agent's next call.
- Steps for another app are one entry in `apps.ts`. Take them from that app's own documentation.

## From the terminal

Every tool is a command too, so an agent on the app's own computer needs no connection, and a script no agent:

```bash
./bin/studio3d use                                   # all of them
./bin/studio3d use --find "filament"                 # those that fit
./bin/studio3d use prints_list --about               # what it does and takes
./bin/studio3d use prints_list --set search=clip     # or --json '{"search": "clip"}'
```

It prints what the tool answers as JSON, with pictures saved as files. When the app runs here, the command asks it (`/terminal`, with a key kept in `this-computer.json` in the settings folder,
readable only by its owner, and only from this computer). Otherwise it does the work itself. Either way it holds no switches: a print or a paid step still waits for a person.

## From a script or home automation

The same tools as plain web calls, with an agent's key:

```bash
curl https://bambuly.example/api/v1/tools -H "Authorization: Bearer KEY"
curl https://bambuly.example/api/v1/tools/printer_status -H "Authorization: Bearer KEY" -d '{}'
```

`GET /api/v1` is the description other programs can read (OpenAPI 3.1). The answer has `result`, and `pictures` where there are some. 202 means still going: send its `working` as `id` to `work_wait`.
400 says in `error` what was wrong, 401 that the key is missing or wrong. Rights and switches are the same as over MCP.

## Adding a tool

What it is called, says and takes goes in `harness/studio3d/app/tools.json`; what it does goes in `tool` in its area's file, `rust/app/src/features/<area>.rs`:

```json
{"name": "thing_get", "description": "What it does, when to use it, what to do with the answer.", "inputs": {"thing": {"type": "string"}}, "required": ["thing"], "kind": "read"}
```

```rust
"thing_get" => list::thing(&c.desk, text(at(a, "thing"))),
```

The list, the terminal and the web API then have it. A tool that is listed but not written makes a test fail.

- `c.desk` is the person's own folder. `c.file(name)` turns a file the agent names into a path; never accept a path
  yourself. `c.link(path, name)` gives an address (or, over stdio, the path) to fetch a file from. `c.page("/prints")` is a screen to send the person to.
- Answer with JSON data (`Out::Data`), or content blocks to include `picture(path)`.
- `kind` is `read`, `change` or `careful` (can't be undone). Agents' apps use it to decide what to confirm.
- Add `"needs": "prints"` for a tool that touches printers or filament, and `"needs": "admin"` for one that changes the app itself.
- Before starting a print check `c.may("prints")`, and before spending check `c.may("credits")`; otherwise leave a question for the person. `c.may("reports")` has no such question: the tool refuses.
  Say what was done with `c.did("…")`, which shows beside the agent in Settings.
- `no("…")` with a sentence that tells the agent what to do instead.
- Work over 45 seconds is handed over by itself: the agent gets `working` and calls `work_wait`.
- The modeling tools in `maker/chat.json` appear here too, with a `project` added. Don't list them twice.

## Signing in

`web/src/server/connect.server.ts` sets up Better Auth's MCP plugin (OAuth). An agent names itself with a web address that describes it (CIMD); it
can't register itself here, so agents that need that (dynamic registration) use a key. The Allow page (`/connect`) shows every time. A token is
good for an hour and renews itself for 30 days; each call also checks that the agent is still in Settings and its person may still use the
app. Only the four `/oauth2` addresses this needs answer, all others of the plugin are shut. Tests: `tests/connect.test.mjs`.

## Protocol

`rust/app/src/agents.rs` speaks the 2026-07-28 protocol and the handshake ones back to 2024-11-05. It is stateless and answers each POST with one JSON
message. `studio3d mcp` is the same list over stdio, for an agent on the app's computer; it holds no key, so it always has to ask.
Files travel at `/mcp/files/<ticket>`: hard to guess, for one file, gone within the hour.

Tests: `tests/agents.test.mjs`; the Connections page's are in `tests/connect.test.mjs`.
