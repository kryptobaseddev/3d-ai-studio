# The app

Two programs, started together by `studio3d app serve`:

- **The web server** (`web/`, TanStack Start on Node 22.18+) is the only door. It has the screens, sign-in (Better Auth), the
  Claude chat (TanStack AI, see [MAKER.md](MAKER.md)), and passes `/api`, `/files` and `/mcp` on.
- **The engine** (`harness/studio3d/app`, Python) does the work: models, slicing, printers, spools. It listens on this computer
  only, on a random port, and answers only calls that carry a secret made at each start.

```bash
cd web && npm ci && npm run build && cd ..     # once, and after changing screens
./bin/studio3d app serve                       # this computer only
./bin/studio3d app serve --host 0.0.0.0        # phones on your network too
./bin/studio3d app open                        # open it, starting it first if needed
./bin/studio3d app password                    # a link, good for an hour, to choose a new password for the first account
./bin/studio3d app reset                       # forget every account and login; printers and designs stay
```

The displayed name is in `harness/studio3d/app/brand.json` and nowhere else. Don't write it in code, folders or commands.
Running it on a NAS: [NAS.md](NAS.md).

## Adding things

**A screen:** a component in `web/src/features/<area>/` and a file in `web/src/routes/_app/` (everything under `_app` needs a
login). Add it to `web/src/nav.ts` if it belongs on the bar; five is the most a phone fits. Read data with
`useQuery(load("/api/…", zodSchema))`, change things with `useAction(() => call(schema, "/api/…", body))` from `web/src/lib`.
Shared parts are in `web/src/ui`; colors and spacing are the variables at the top of `web/src/styles.css`.

**An API route:** `harness/studio3d/app/features/<id>.py` with `FEATURE = Feature("<id>", {"GET /api/<id>": handler})`. A handler
takes a `Request` and returns JSON data or a `Response`. End a route with `/*` to take everything below it, and use `*` as the
method to take every method. A ValueError's message is shown to the person. No change is needed in `web/`.

**A private route:** `Feature(…, private={…})`, for the web server's own use: the chat's tools, or a saved key. Browsers can't
reach these. Call them with `engine(path, {for: person, body})` from `web/src/server/engine.server.ts`, or
`for: "nobody"` when it touches nobody's things. `{person}` is for a button that person pressed.

**MCP tools:** every feature gives agents what it gives people, in the same file: `Feature(…, tools=[Tool(…)])`, see
[MCP.md](MCP.md). Leave `mcp/server.py` alone; it only starts the stdio version.

**Files:** a browser sends a file to `POST /api/upload` (raw body, `X-File-Name`) and gets `{upload: name}`. Turn that name into a
path with `req.app.upload_path(name)`. Never accept a path from a browser.

**Printing a model you made:** save its STL in `req.app.uploads` and return the file name; the screen then goes to
`/print?upload=<name>`, which handles orientation, fins, settings, slicing and approval for every feature.

**Several features need the slicer or heavy work:** hold `req.app.lock`.

## Who can do what

- The first person to open the app makes the first account, which is an admin and can't be blocked, demoted or removed. After that,
  sign-up is closed until an admin turns it on (Settings, People). An admin can also add people: they get a link to choose a password,
  once, within a week. With `STUDIO3D_ADMIN` set to an email address, only that address can make the first account, it is always an
  admin, and nobody can sign up with it later. A phone can join by scanning a QR code from Settings, Devices, once, within ten minutes.
- A person can always design, and use templates and search. The rest are rights: `prints` (printers, camera), `filament`, `settings` (saved print settings),
  `share` (in the Library), `agents` (connect outside agents), `chat` (Claude, on the app's key) and `credits` (Meshy). An admin gives someone a role, and rights
  on top of it. Roles are made and changed in Settings, People; Maker, Designer and Guest are there to begin with. Admins have every right, and only they can
  change printers, keys, storage and people.
- Roles are Better Auth's (`web/src/server/roles.server.ts`): its access control decides what a role allows, and its `role` field on an account names them,
  such as `admin`, `ROLE_ID` or `ROLE_ID,can:credits`. The roles themselves are in `app_roles`. The columns `prints`, `chat` and `credits` are kept the same for
  an older version of the app, and what an admin changed there holds after the next update. **A new right** goes in `RIGHTS` and `NO` in `rights.ts` and
  `app/people.py`, and in `ABOUT` in `features/settings/access.ts`.
- **Private to each person:** chats, what Bambuly remembers, prints, uploads, designs, plates and their agents, and their models and templates until they share
  them ("The Library"). **Shared:** printers, filament and saved print settings.
- The first account's folder is the app's own `out`. Everyone else has the same layout in `out/_people/<home>`. `req.app` and
  `call.app` are already the right person's: stick to `app.out`, `app.uploads`, `job_dir()` and `upload_path()` and one person can't
  reach another's things. `app.user` is their account id, `app.name` what they are called, and `app.main` the shared workspace.
- Removing a person deletes all of theirs. A feature that keeps something elsewhere clears it in `_gone` in `features/account.py`.
- **A new route that changes something** goes in `RULES` in `web/src/server/rights.ts` when it needs a right, or in `OPEN` in
  `tests/test_people.py` when anyone signed in may use it. That list is in the web server because parts of the engine are Rust. Give the
  same feature's tools `needs="prints"` or another right, and the chat's tools an entry in `NEEDS` in `maker/shop.py`.
- A route in `routes` needs a signed-in person. The web server tells the engine who with `X-User`, `X-Name`, `X-Home` and `X-May`, and
  the engine refuses a call without a home. The same headers sent by a browser are thrown away.
- Whatever a model steers uses private routes only. So anything a person must decide (approve a print, spend money, save an
  access code or a key) belongs in `routes`, and must never become a private route.
- An agent outside the app uses its own key, made in Settings, or signs in and is allowed by the person (docs/MCP.md). Either opens `/mcp` only, as the person who made it: it can never do
  more than they can, and stops when they are blocked or removed. Three switches on each key, off at first,
  let that agent start prints or spend Meshy credits without asking, or prepare reports. Only a signed-in person can flip them.
- Changes need the `X-App: 1` header, which another website can't send. `web/src/lib/api.ts` adds it.
- Requests must name an IP address, a plain machine name, a `.local` name, the one in `STUDIO3D_URL` or one in `STUDIO3D_HOSTS`.
- Accounts are in `accounts.db`, chats in `chats.db`, keys in `maker.json`, all in the config folder and readable only by its owner.

### Whose rows

SQLite has no row level security. The same protection is built on each connection (`web/src/server/rows.server.ts` for `chats.db` and the notifications in
`accounts.db`, `_db(who)` in `shelf/store.py` for `library.db`), so a query that forgets to ask whose rows it reads still can't show or change someone else's:

- A temporary view with the table's own name stands in front of it and holds only that person's rows. In the Library it also holds what others share.
- Triggers on the table stop a change to someone else's row, or one that would give a row away. The whole statement fails.
- Read with `mine(db, person, () => ...)` from `chats`; change with the table's full name, `main.chats`. A query outside `mine` is refused. `everyones` (in Python
  `_db(EVERYONE)`) is for the app's own work, such as sending what is due or an admin's delete, and stands only where the rule is checked beside it.
- **A new table with a `person`, `user` or `owner` column** goes in `guard(...)`; `tests/test_rows.py` fails without it.
- Nothing of it is in the files, so an older version opens them. It guards against mistakes in our code, not against someone who can read the disk.
- Better Auth's own tables (accounts, passwords, sign-ins) are only touched by Better Auth and `people.server.ts`. Filament and saved print settings are shared
  by everyone, so rights guard those. `log.db` has its own rule in `journal.read`.

## The Library

Models and templates, in one page (`web/src/features/library`). Templates are designs with settings (docs/TOOLS.md); everything with a
finished shape is under Models.

| Whose | Where | Who sees it |
|---|---|---|
| Bambuly's | in the code: `templates/shipped`, `tools/` | everyone; nobody can change it, only star, hide or save their own version |
| A person's | `<config>/library/<id>/v<n>/`, listed in `library.db` | its owner, and everyone once the owner shares it |

- `shelf/store.py` is the only module that opens `library.db`, tests included. Its Rust twin `rust/shelf` is what runs: change both (`tests/test_shelf_match.py`). `shelf/__init__.py` checks and draws what comes in,
  `shelf/carry.py` moved the templates from before there was a library, and `app/features/shelf.py` has the routes and tools. Both of these and
  `templates/__init__.py` run in Rust (`rust/designs`): change both (`tests/test_designs_match.py`). Only a template with a chat's script still needs Python:
  Rust says null to it, and the Python function runs after all.
- An id is random and for good. Names may repeat and change, and nothing on disk is named by a person or a file. `owner` may pass to
  someone else, `maker` and the `creator` name never do, and `copy_of` says what a copy came from.
- Someone else's private item answers "not in the library", for an admin too. An admin can stop sharing or delete what is shared.
- Sharing changes one field. It is refused for chat scripts and for licenses that forbid passing the file on. Only a person can share:
  agents and the chat can stop it, never start it.
- A changed template is a new version. The old files stay, and a shared template that is deleted keeps its files unseen, so
  `templates.fitting()` can still open what people made with it.
- When an account is removed, what it shared passes to the admin who removed it, under its maker's name. The rest is deleted.
- Folders of the NAS are only a place to bring things in from (`features/library.py`). An admin only, one file per request, never a path
  outside the folder.

**For a hosted version:** each version is one folder that never changes under a random name, which is what a storage bucket wants;
`visibility` can take more values than `private` and `shared`; every call already names a person. Not built: sharing with chosen people,
a community, sync.

## Print settings

`easy/options.py` knows every print and filament setting Bambu Studio has (`data/bambu_settings.json`, made by
`scripts/bambu_settings.mjs`): its name, usual value, unit and safe range. Settings that run code or describe the machine are left out.
Changes look like `{"process": {"wall_loops": 4}, "filament": {"nozzle_temperature": 225}}`. `POST /api/print-settings` lists
(`every`, `search`, `kind`), `/check` says what a change does, `/saved`, `/save`, `/undo` and `/delete` handle named sets, and
`POST /api/prepare` takes `changes` and `saved`. The chat has the same under `/private/print-settings`, except delete.

## Printing in several colors

`easy/colors.py` reads Bambu Studio's kind of 3MF: a filament number on each part, and paint on single triangles. `pipeline.prepare_plate(file,
filaments)` prints one as it is laid out (`arrange=True` centers it); `prepare` calls it for any 3MF that names two or more colors. The plan has
`colors`, `color_cost` and `tower` (the spot of the slicer's small tower). `printer.match` gives each color a loaded slot of its own, the nearest
color first, and the approval card lets a person change it. Files we write name their colors in `Metadata/bambuly.config`.

## The build plate

`/plate/ID` is the editor: arrange, turn, size, cut and paint before a print. Open a model on it with `/plate?from=print:JOB`, `design:NAME` or
`file:UPLOAD`. A plate is plain JSON in `<out>/_plates/ID` (its shape is at the top of `studio3d/plate/__init__.py`); shapes and paint are separate
files that never change, so every change is one small save and undo is free. `plate.change(out, id, ops)` does every change for the server, the
agents' `plate_change` and the chat; the page does the quick ones itself and saves the result, which `plate.put` checks. `plate.ready(app, id)`
slices it with `prepare_plate`; it needs no page or person, and never prints.

A model on the plate may have `settings` of its own (`options.for_one` refuses the ones that only work for a whole print), and its parts may have
`supports` and `seam` paint (mark 1: here, mark 2: never). They are kept and written the way colors are: `paint_supports`, `paint_seam`, and
metadata on the object in the 3MF. Painted "here" means supports only there.

`layers` on a model (`smooth`, `quick`, `both`) makes its layer heights follow its shape. `rust/ready/src/layers.rs` works them out when the plate is
sliced, and they go into the 3MF as `Metadata/layer_heights_profile.txt`. With several colors every model gets the same heights, because Bambu Studio's
tower needs that.

Snap-off fins on a plate: `rust/job/src/stand.rs` asks the fin engine for each model that hangs over and puts its fins into the 3MF as a part of that
model (`Plate::stand`), in its own filament. A model whose fins hold too little, or stand in something else, gets `enable_support` of its own. Only Rust
does this; the Python version still turns on Bambu's supports.

Several plates for one thing: each is a plate of its own; they share `project` (the id of the first) and have a number in `page`. The changes `plate`,
`send` and `arrange` with `more_plates` work across them (`rust/plate/src/pages.rs`), and all plates they touch are saved or none. Each is sliced and
printed on its own.

Files on the printer: `GET /api/printer/files`, `GET /api/printer/file` and `POST /api/printer/files/delete` (`rust/printers/src/files.rs`), over the same
FTPS door that sends prints. Only files in its print, timelapse and recording folders. Nothing is deleted while it prints. Agents can list them
(`printer_files`); deleting is for a person at the page.

Leaving one model out: when a print starts, its models and their numbers are noted (`models.json` beside it). `GET /api/printer/models` and
`printer_status` show them, and the control `skip` stops them for good. It works with 2 to 64 models on a plate.

Painting, finding places and spotting overlaps are Rust in `harness/plate-core`, built once to `studio3d/plate/core.wasm` by `bin/build-plate` and
used by the browser (as WebAssembly) and by the rest of the plate, which is Rust too (`rust/plate`, `tests/test_plate_match.py`). Its Python twin runs `core.wasm` through Node. After changing it, run that script and commit the new `core.wasm`. The page's security
rule allows `'wasm-unsafe-eval'` for it, which permits WebAssembly but still no `eval`. Paint is written the way Bambu Studio reads it.

## The Rust engine

Python is being replaced by Rust one area at a time. `rust/engine` is a small server that `app/front.py` starts between the web
server and the Python engine. It checks the secret and passes every route that has not moved on to Python, unchanged.

- `bin/build-native` builds it, and the Docker image has it. `studio3d doctor` shows if it is there.
- Without it, or with `STUDIO3D_RUST=0`, the web server talks to Python directly. If it stops, it is started again.
- `tests/test_front.py` asks every route both ways and compares. New routes are picked up by themselves.

Until an area has moved, add to it in Python as described above.

**Moved so far:** filament (`rust/spools`), print settings (`rust/settings`: goals, single settings, saved sets, the files for
the slicer), finding models (`rust/find`) and My Prints (`rust/prints`: the list, files, names and notes, hiding, uploads). The engine answers those screens itself.
The connection to a printer (`rust/printers`) is in Rust too, but still runs inside the Python part; see below. The rest of the app, which is still Python, reaches the same Rust functions
through `harness/native`: `@either` in `rust.py` marks each function that has a Rust twin.

- Change both. `tests/test_spools.py`, `test_settings.py` and `test_find.py` run against each version, and the `_match` tests make the same
  random calls to both and compare every answer and the files they leave. The Python goes once Rust has held up in daily use.
- After changing a table in `easy/settings.py`, `options.py` or `brands.py`, run `scripts/print_tables.py`; Rust reads what it writes.
- Run `bin/build-native` after changing the Rust. The JSON files are read as they are, with nothing to build.
- One program must not open `spools.db` or `library.db` from both Python and Rust: two copies of SQLite can undo each other's locks. Backups copy them with `store.copy` in Rust for the same reason. So don't call
  `store.db()` from outside `spools/`; add an `@either` function instead.
- After adding a built-in design tool, run `scripts/print_tables.py` too: My Prints reads the list to mark a model Fixed or Custom.
- The list goes to Python when a print was made with a template from the library, until the library moves.
- A person's own folder comes from `X-Home`, checked in `moved.rs` as `app/people.py` does. Rights are the web server's job (`rights.ts`).
- Still Python: getting a model ready, deleting (it waits for that), printing, the printer screens' own routes, reading a photo of a barcode, reading the grams out of a sliced file, and a zip an agent sends.
- `STUDIO3D_RUST=0` goes back to Python for all of it. Both use the same files.

**The connection to a printer** (`rust/printers`): finding printers, live reports, commands, sending files and the camera. `connect` in
`bambu/link.py` gives a `RustLink`, or the Python `Link` when Rust is off. Saved printers (`saved.rs`), controls (`controls.rs`) and print
tickets with their approval (`tickets.rs`) are there too; `easy/printer.py` calls them, and is still the only way in for the rest of the app.

- Every connection goes through `Door` in `tls.rs`, which checks the printer's certificate before anything is sent.
- It uses OpenSSL, built in, because that is what was proven on a real H3C and A1. Building it needs Perl and a C compiler.
- A command is sent once. If the printer doesn't answer, the person is told to look; it is never sent again by itself.
- `tests/test_bambu.py` and `test_video.py` run a simulated printer against both versions; `test_printers_match.py` compares how both read
  random reports, and what a simulated printer gets when both are asked for the same random controls and prints (`PRINTER_SEEDS` and
  `DEED_SEEDS` for more).
- "Save a report" on the Printers screen gives a real report with everything personal left out (`report.rs`). Text from a field we don't know
  is left out too, so add a new field's name there only when it can't tell who or where someone is.

**The chat's tools** (`rust/chat`) stand on all the other parts, so this is also where every function is found by its name (`call` in `lib.rs`).

- A tool runs in Rust from start to end. `chat.start` gives its number, `chat.next` what happened next, and with each question Python says what the person may do now, so a
  right that is taken away counts at once. `maker/tools.py` and `room.py` do only that when Rust is on.
- Two turns are shared by both languages, through `rust.Turn`: one for slicing and making designs in the whole app, and one for each chat. Take them only through it.
- `maker/chat.json` holds the tools' names, texts and inputs. `scripts/print_tables.py` writes it from the Python definitions.
- The scripts the chat writes itself look like Python and are run by RustPython (`rust/script`), built without its way to files, programs or the internet. `designs/src/script.rs` starts
  `studio3d script-job FOLDER` for each, so a mistake can't stop the app: 6 GB, its own processor time, and the usual clock. The words a script has are in `words.py`, with the part of
  numpy that scripts use; the geometry behind them is in `shapes.rs`. `tests/test_script_match.py` holds every word against `sandbox.py` and `dsl`. RustPython's number library is LGPL, so
  `numbers/` puts num-bigint (MIT) in its place. Its other parts have to match to the version: after `cargo update`, build it.
- Photos: `attach.rs` opens iPhone photos (HEIC) with `heic-decoder`; the `heic` crate is AGPL, don't use it. Barcodes are read by zxing-cpp, the same library as in Python.
- `tests/test_chat_match.py` takes the same steps in both and compares answers, cards and files.

**Getting a model ready to print** (`rust/ready`) moves over one part at a time. There now: reading, moving and writing a 3MF in several colors
(`plate.rs`, for `easy/colors.py`), colors and the tower's free spot (`colors.rs`), recent downloads (`sources.rs`), the print direction (`strength.rs`, with the
smallest box in `hull.rs` and the tight skin in `wrap.rs`, which is our own because others need memory for the square of a round edge), and running Bambu Studio and reading what it made (`slice.rs`; `program.rs` stops it when the app is gone), and
the model check (`solid.rs`, for `validate.validate`), opening model files (`open.rs`). `colors.Plate` is the Rust one
when it is built. A file is written by changing only the places and paint in its text, so everything else stays as it came.
The direction uses each flat's exact angle, so a long part lies flat on the plate. A round shape has many equal sides, and the two versions may
pick another one of them.
Bambu Studio's own print time differs by a few seconds from one run to the next, so compare settings, places and grams.
The check mends better than Python: it closes a hole with four corners the way that doesn't fold, and one wrong face doesn't turn its whole piece.
`tests/test_ready_match.py` compares both versions on random files (`READY_SEEDS` for more).
The whole of it is `rust/job`, the twin of `prepare` and `prepare_plate` in `easy/pipeline.py`: the folder and its names (`folder.rs`), one color
(`single.rs`), several colors (`colored.rs`) and settings fitted to the part (`tune.rs`). Python hands it what it still looks up itself: what a design asks
for (`wants`), the person's own rules (`own`) and where the fin engine is. When that engine breaks, the Rust version turns on Bambu's own supports;
Python draws its older fins. The way a part lies (`pose`) must come out the same in both, or fins a person placed are dropped. `tests/test_job_match.py` compares whole prints.

**The app's own server** (`rust/app`, started by `studio3d app serve`) is every address under `/api`, `/mcp`, the tools of outside agents, the queue of long work, restarts, updates and
backups: one file per area in `src/features`, with the same names as in `harness/studio3d/app/features`. Change both. `studio3d mcp` serves the same tools over stdio. `STUDIO3D_RUST=0`
goes back to Python. `tests/test_app_match.py` compares every address, right and tool; `TEST_APP=rust` makes the app's own tests use this server (`tests/rust_app.py`). A few of those
change Python from the inside and can't pass that way; they say so by failing on what they changed. New in a feature: nothing may be read or changed without `r.may(…)` for the right it needs.

**The commands** (`rust/cli`, the program `studio3d`): `bin/studio3d` starts it when it is built, and `cli.py` otherwise. It prints one JSON object, with `ok`, as before. A design made with `gen-script` keeps its earlier versions in
`<out>/.earlier/<name>/<n>`, the last 20, for `history`. Slicing uses Bambu Studio with the settings of the printer (`slicers.rs`), or another slicer named
in `STUDIO3D_SLICER`. `tests/test_commands.py` runs the commands; `docker/check.mjs` tries the image.

**The chat's side** (`rust/maker`) has the person's keys, the look at which Claude is newest, and Meshy (`keys.rs`, `meshy.rs`). What counts as paying,
and waiting for a task, is still in `maker/meshy.py`: `start` and `start_picture` may only be called inside `meshy.paying()`. Nothing is sent twice by itself,
and a key never follows a redirect. `tests/test_maker_match.py` compares both versions against a stand-in.

**Shapes** (`rust/shape`) are measured, compared, mended, joined, rebuilt and drawn in Rust: the twin of `maker/measure.py` and of `make_solid`, `one_piece`,
`join`, `rebuild` and `draw` in `maker/shape.py`. Reading and writing model files is still Python. Joining and cutting is done by Manifold, the same library and
version as in Python, through the `manifold3d` crate. It is C++, so building needs cmake and fetches Manifold's source from GitHub (and oneTBB's, to use every core). Only
`kernel.rs` and `rust/tools/src/kit.rs` know it.
`manifold-rust` is a copy in pure Rust and gives the same volumes, but it is of Manifold 3.5: where two shapes share a side it leaves
paper-thin scraps, and its `simplify` changed a volume. Try it again once it has caught up with 4.0. `tests/test_shape_match.py` compares both versions on random shapes (`SHAPE_SEEDS` for more).

### Filament follows itself

`spools/store.py` and its twin `rust/spools/src/store.rs`. A person should only have to say what the printer can't.

- **Coming out and going in:** `sync` compares each report with the last one. A spool that left keeps its grams, its place and the slot it was in (`out_of`), and
  gets `out_at`, so the screen can ask where it went. What went in is worked out by `recognize`: the one that was last in this slot, or the only filament on the list
  with that material and nearly that color, opened ones first. More than one answer: ask. Such a spool is a `guess` until a person says yes. When it was
  another one, `was_wrong` moves what was printed since. After a person takes a spool out by hand, nothing is worked out until the slot has been empty.
- **Prints before a slot had a name:** the grams wait in `owed` and come off once it has one (`settle`), unless the amount left was set after that print. If the
  spool left first, they are `unclaimed`. A spool swapped halfway pays its part (`part`, `prints.charged`).
- **Stock:** spools with the same brand, type, material and color name are one filament (`kin`). `opened` empty means unopened. `overview` gives `stock`.
- An older version can still use the file: new columns only on `spools` and `prints`, which are always written by column name.

## The Rust part

`harness/native` is an optional Rust package for the slow number work. `bin/build-native` builds it for this computer; the Docker
image has it already. `studio3d doctor` says if it is on, and `STUDIO3D_NATIVE=0` turns it off.

Python stays the reference. Each function here calls Rust through `studio3d/native.py`, and runs its Python version when Rust is
missing or fails. `tests/test_native.py` puts the same models through both. If you change one side, change the other.

| Rust | Python version | Used for |
| --- | --- | --- |
| `draw` | `_draw` in tools/export.py, dots in easy/pipeline.py | preview pictures |
| `score_turns` | `_measure` in easy/strength.py | choosing which way up to print |
| `broken_edges` | `_non_manifold_edge_count` in validate.py | mesh check |
| `mesh_xml` | `_mesh_xml` in tools/export.py | color 3MF |
| `lay_on` | `_lay` in tools/onto.py | bending words and pictures onto a model |

Not worth moving: shape building, booleans and ray casting (manifold3d and Embree are compiled already), slicing (Bambu Studio),
and anything that waits for a printer or a web service. To add one: measure first, keep the Python, add both to the test, then
break the Rust on purpose once and check that the test fails.

`brand` in all of these is the filament in words, brand first: `SUNLU PETG`, `ELEGOO PLA PRO`, `Bambu PLA Palette`. `easy/brands.py` turns it
into settings: Bambu's own profile for its filaments, the maker's temperatures (`docs/knowledge/lines.json`) at the speed the print really reaches
for SUNLU and ELEGOO, and what a person typed off the box over both. Each slot in the live report carries it as `filament` when known.
`POST /api/printer/plate` sends one camera picture to Claude, only when a person presses the button; it can warn, never approve.

## Adding text and images to a finished model

The screen is `/add?from=print:JOB`, `design:NAME` or `file:UPLOAD` (`web/src/features/add/`), its API is `app/features/add.py`, and the
shapes are made by `tools/onto.py`. The original is copied once to `<output>/_bases/` and never changed. Everything added is a list of
items kept beside the made file by `origin.py`, so opening the print again brings each one back to move, change or remove. Nothing is
joined until Done, which makes the file again and remakes the print with its own choices.

- An item is words or a picture, a point on the surface with the way it faces, a size, a depth, a turn, and raised, cut in or level.
- `POST /api/add/look` draws one change. While a finger moves it, cut-outs are left for the exact redraw that follows.
- A model with items still counts as Fixed: `origin.base(made)` says so.
- Agents use `model_add`, and the chat uses the `add_to_model` design. All three make the same thing.
- `back=plate:ID:OBJECT` in the address sends Done to `/plate?at=ID:OBJECT&upload=FILE&made=NAME`. `_tools/NAME/model.3mf` holds each part
  apart with its own color, and `design.json` lists them.
- Models over 600,000 triangles are refused, the same limit the other model tools have.

## Restarts, crashes and being away

The app may stop at any moment: an update, a crash, a power cut. The rule: **what can be finished is finished, and what may already have
happened is never done again by itself.** Files are written with `keep.write` / `keep.write_json` (a new file, flushed, then put in place), so
none is ever half written. In Rust that is `studio3d_spools::keep::write`. An update waits for the few things that would be lost (`waiting_for` in `app/features/updates.py`). Tests: `tests/test_restart.py` kills the real app; `tests/test_bambu.py` for printers.

| What was going on | After a restart |
|---|---|
| A print on the printer | Carries on without us. The next reports pick it up, filament counting too |
| A print being sent | Never sent again. Home and Printing say whether it did not start or may have |
| Nozzle or bed left on | Still goes off at its time |
| A model being made ready | Done again, once. The page finds it by the id it made up |
| A chat answer | Written again from the last whole step, twice at most and within an hour. Later, a person presses "Finish it" |
| A chat tool | Never run again by itself. Claude gets its result, or is told that it is unclear and to look first |
| A Meshy job | Picked up by its number, so it is paid once. An update waits until the number is written down (`meshy.paying`) |

**For the printer code, in Python and Rust alike.** Two files in the settings folder, both 0600. Only the running app acts on them, once at its
start (`printer.recover`), never the command line or an agent's own process:

- `cooling.json`: `{printer: {"nozzle" | "bed": unix time}}`. Written when heat is set, removed when it is set to 0 or was turned off. At the
  start each gets its timer back (at least 1 s, at most `HEAT_MINUTES`). When the time comes and the printer is busy, it is left alone. When it is
  out of reach, again every 60 s, 30 times.
- `sending.json`: `{printer: {printer, job, title, at, step}}`. `step` is `file` while the file goes over, then `start` just before the start
  command. Removed however sending ends, so one that is still there was cut off by a restart: `file` means it did not start, `start` means nobody
  knows. It goes away when the printer is seen printing that title, or when a person presses "Got it".
- One approval is one attempt: the ticket loses its yes before the file is sent.
- `track.expect` comes before the start command. When the printer clearly refuses it is taken back (`expect(name, "", [])`); after "did not confirm"
  it stays. An error in it never stops the print.

**Work with an id** (`app/work.py`): the page sends `work` (8 to 40 of a-z, 0-9) with `POST /api/prepare`, and can ask `GET /api/prepare?work=`. The
same id twice is done once.

**Chat.** `chats.db` has the messages up to the last whole step and a `doing` mark while an answer is written. The page asks `POST
/api/chat/continue`. A message sent again with `Last-Event-ID` is a dropped connection, never a new message.

**The server watches itself.** `app serve` starts the web server again when it stops or no longer answers; `studio3d health` (`rust/cli/src/health.rs`) stops an app that has
not answered for three minutes, so that Docker starts it afresh.

**Programs we start** (the slicer, Blender, Sculta, a design's script) go through `helper.run` or `helper.start`, never `subprocess` directly. A small
watcher ends them, and what they started, when the app is gone.

**The page** (`web/src/lib/reach.ts`) asks `/health` every 30 seconds and whenever a request fails. While the server is away a bar says why (this
device is offline, updating, starting, or unknown), what was loaded stays with its time, and nothing that changes something is sent, not even
later. When it is back everything is asked for again, and a newer version is loaded unless the person has begun something. Give `Button` its
`busy`, so it rests while the server is away.

**Opening without the server.** `web/shell.mjs` writes the page and the list of files into `sw.js` at the end of a build. `lib/kept.ts` keeps who is
signed in and the lists named in it, for the browser only, until they sign out. Add a list there when a screen should show without the
server; never anything secret. Unsent text is kept by `lib/draft.ts`. Printers can't be reached from a browser, so controls, slicing and the chat need
the server.

**Coming back to the installed app.** A phone ends an app that has been out of sight for a while, and then always opens it at `/`. `lib/place.ts`
writes down the page, how far it was scrolled and whether the chat was open beside it, on every step and as the app goes out of sight. When the
app is opened by its icon within three days, it goes back there, with Home behind it. A browser tab keeps its own address and is left alone. So:

- What a screen shows belongs in its address (search, filters, an open form such as `/spools?add=true`). An address must not do something when it
  opens; the few that do are in `SKIP`.
- What someone has begun but not finished goes through `lib/work.ts`: `useWork(key, first)` is a `useState` that stays on the device, 30 days unless
  told otherwise. Put in the key what it was made from, so old work never lands on something newer, and `drop` it once it is saved or given up. It
  uses this now: a template's settings, words and pictures on a model, getting a file ready, new spools, placed fins, the plate's tool. The plate
  itself and chats are kept by the server.
- What the server no longer has is not an error: start fresh.
- All of it is a `draft:` in localStorage, and goes when they sign out. The installed app asks the browser to keep its storage. Settings shows how
  much is used, under "On this device".

## Settings

Settings is split into sections, each at `/settings/<id>`. `web/src/features/settings/sections.ts` lists them in order; `index.tsx` says which cards
each one holds; `Frame.tsx` draws the list, the tabs and `Pane`, the frame of one section. A new setting goes into the section it belongs to, as a card
of its own. A page below a section, such as `/settings/activity`, is a route of its own, named in `UNDER` in `sections.ts`. `/notifications`, `/log` and
`/whats-new` lead to where those pages are now, because notifications that were sent earlier still point there.

## Notifications

A device is turned on in Settings, Notifications. What people hear about is chosen there too (`/settings/notifications`). Tests: `tests/test_notices.py`.

| Group | Kinds |
|---|---|
| Prints (right: `prints`) | `finished`, `stopped`, `paused` by a problem for two minutes, `started`, `layer` (the second layer begins), `percent` (25, 50, 75 or 90), `minutes` left (60, 30 or 10) |
| Printer and filament (`prints`) | `lost` (can't be reached during a print), `problem` (fatal or serious, outside a print), `low` filament, `humidity` (40, 50 or 60%), `dried` |
| Your work | `ready` (a chat's answer, or a print that was made ready), `yes` (a print, a paid step or another question waits) |
| Account and app | `signin`, and for admins `backup` failed and `update` ready |

The list is `web/src/lib/kinds.ts`. A new kind needs a line there, its words in `words` (`notify.server.ts`) and in `SAYS` (`Notifications.tsx`), and whoever notices it.

- **Noticing** is in the engine. `rust/follow` has a thread for each saved printer and is what runs; `spools/track.py` is its twin, starts it, and passes its lines on to the activity log. It hands every report to `notices.look`, which tells the end of a print, and `notices.also`, which tells the rest.
  `notices.step` and `notices.more` decide and are pure functions; their cases are in `tests/fakes/notices.json` and `notices-more.json`, for a Rust version too. What is known
  about each printer and what is still to be sent are in `notices.json` in the settings folder. Its list `waiting` has only the first three kinds, because an older
  version refuses a list with one it doesn't know and then sends nothing; the rest is in `waiting_more`. A print someone canceled is no news.
- **A value the printer doesn't give stays silent.** So does one that was already past its limit when the print was first seen: it may be left from the print before.
  No real printer has been seen to report every one of layer, minutes left, humidity and drying time; `prints.report` in the activity log says what yours gives.
- **Once.** `_once` tells when something has been so for a while, and only again after it was over for an hour. Humidity is over 5% below its limit, filament at 20% or 200 g.
  Filament is the printer's own percent for tagged Bambu spools, and our own count for a spool someone placed in that slot. Anything else is never guessed.
  A printer is `lost` after three minutes, counted from the first failure after the app's start. What is over before it was sent (the printer is back, a backup worked) is dropped.
  Switched off and a broken network look the same, and the words say so.
- **People** can hear about their own work (`notices.ready`, `notices.asks`, `answered` in `notices.server.ts`). These wait 25 seconds, and the page takes them back with `useSeen` while it
  shows the chat, the print or the question. A question that was answered meanwhile is dropped. A chat that ends by asking for a yes sends only the question.
- **Choosing.** A person has one list of kinds (`notify_choices` in `accounts.db`), and a device can only leave some of them out (`devices.off`). Also theirs: the limits, printers to
  leave out, and quiet hours in their own time zone. In quiet hours only `paused`, `stopped` and `lost` are sent, if they want. The rest is written down as not sent, and never sent later.
- **Defaults.** Whoever had notifications before there was a choice has `finished`, `stopped` and `paused`, and nothing new. Anyone else starts with those, `lost` and `signin`, admins with `backup` too.
  That is saved when they turn on their first device, so becoming an admin later adds nothing. At every start, whoever has a device but no choices gets the old three: they turned it on
  with an older version.
  A kind added later is off for everyone who has chosen before.
- **Sending** is in the web server (`server/notify.server.ts`), which asks the engine every five seconds. It goes through the browser maker's own
  service (Apple, Google, Mozilla or Microsoft), locked so that only the device can read it (`push.server.ts`). What can't be sent is tried again for 12 hours; how far a print is, for
  half an hour.
- **Who hears it:** what is about a print goes to whoever started it in the app, or else to everyone who may use the printers. Rights are looked at when it is sent. A device belongs
  to a login, so signing out or blocking someone ends it. `lib/notify.ts` tells the server at each start that the device is still the one.
- **What it says** shows on a locked screen: the print's name, the printer's, and Bambu's own words for a problem. Never an address, an error's message, what was said in a chat, or where someone signed in.
- What was sent is on the page for 30 days, 100 at most, for that person only (`notify_sent`). It goes with the account.
- The app's keys for this are in `push-keys.json`. If that file is lost, each device signs up again the next time the app is opened there.
- iPhones only allow it in the installed app, over https. The server needs to reach `*.push.apple.com`.
- There is no tool for agents to change any of it.

## The activity log

`/settings/activity` (from Settings, Help) and the agents' `activity_log` show what went wrong and what happened: errors, alerts and news of the last 30 days, at most about 20 MB
(a little more while it is written, in `log.db-wal`).
It is `log.db` in the settings folder, so the nightly backups have it. `studio3d/journal.py` does all of it. Tests: `tests/test_log.py`.

**No free text, ever.** An entry is a code from the table `CODES`, the time, the version, and only the fields its code lists there. Each field is a number with a limit, yes or no, one of a
few fixed words, a Bambu error code, a version number, or the class name of an exception. Whatever doesn't fit is left out. So keys, names, addresses, serial numbers and an
exception's message have nowhere to land. Don't add a kind of field that would take one. A printer is its model and a number. Which one that is stands in
`log-printers.json`, apart from the log: the screen adds the name, the agents' tool doesn't.

```python
journal.note("slicing.failed", seconds=12, error=e)        # pass the exception itself; only its class is kept
```

- **To add something:** a line in `CODES`, then `journal.note(...)` beside the message for stderr. Never change what a code means, and never use an old one for something else.
  The web server uses `report(code, fields)` in `engine.server.ts`, which goes through the same table.
- **From Rust:** `studio3d_spools::journal::note(code, printer, &error)`. It only keeps the line; `rust.either` writes it here right after the
  call, so one program alone opens `log.db`. Only the kind of error is handed over, never its words.
- **It never gets in the way.** `note` checks, puts the entry in a queue and returns. It never raises, waits or touches the disk. One thread writes, about once a second. When
  the queue is full or the disk can't be written, entries are counted and `log.skipped` says how many. A damaged file becomes `log.broken`, for 30 days, and a new one begins.
  Only the running app writes (`journal.begin`), not the command line or an agent's own process.
- The same thing again within a day is one entry with a count and its first and last time, unless its code says `each`.
- **Who sees what** is decided in `journal.read` alone. `whose="person"`: whoever it was for. `"printer"`: everyone with the `prints` right. `"app"`: admins.
  An admin also sees the errors and alerts of other people, never their news, with `"whose": "someone else"` and nothing about who. The same thing at several people is one entry
  with one count, as if it were one person, so nobody can be told apart. Ids are random, so nobody can tell how much there is that they don't see.
- When an account is removed its entries go too, as soon as the file can be written, and `log.broken` with them.
- How the app ended the last time is in the table `mark`, not worked out from times, because a clock can be wrong. A backup's copy says there that it is one.
- What each printer said last is in `log-seen.json`, so a restart neither repeats a pause or a problem nor misses that one is over.
- `prints.report` says at the start and the end of each print which facts the printer has given: layer, time left, humidity, drying.

## Reports and ideas

`/report` (from Settings, Help, from Activity and from the page for an unexpected error) helps someone report a problem or share an idea on GitHub. The app sends nothing: the button opens
GitHub's own form, in the person's account, with the boxes filled in. Screen: `web/src/features/report`. Server: `app/features/report.py`. Tests: `tests/test_report.py`.

- **The boxes** are those of `.github/ISSUE_TEMPLATE/{problem,idea}.yml`, named by their ids in `link.ts`. Change them together. No labels in the address: the forms set them.
  The repository's address is `repo` in `brand.json`.
- **Details come from an allow-list**, never from raw text with things cut out. `details()` gives the version, Docker or not and the kind of processor, each printer's model
  and state (and firmware, when its own reports name it), and the 20 newest errors and alerts of the activity log as code, count, time in UTC and typed fields. The browser adds itself in fixed words. Never add a name, number,
  address, file name or message. Nothing is asked of a printer for a report.
- **Who gets what:** printers need the `prints` right, and `journal.read` decides about the log. Everyone else gets the version, where the app runs, and their own errors.
- **Everything is shown first.** Each box can be changed, and the details can be removed. The page, the last look, the address, the copy and the file all come from
  `boxes()` in `link.ts`, which leaves the details empty when they are off. So what isn't shown can't be sent. Nothing goes to GitHub before the button.
- **A last look:** `look()` answers which box seems to hold an address, a key, a serial number, an access code or a printer's name, and never repeats, logs or keeps it. The person
  may go on anyway. Only an admin's text is compared with the saved printers, or anyone could find out a name, an address or a code by asking. A text with more than 10 numbers that could be a
  code always gets a warning, and each person can ask 30 times a minute. Anyone signed in may send text here, so every pattern is bounded; a new one goes in `LOOKS`
  with a line in `test_no_text_takes_long`. A false alarm teaches people to press on, so add those to `MISSES`.
- **The address** stays under 3,000 characters, because GitHub's sign-in loses longer ones. Short facts come first. What doesn't fit is copied, or saved as a text file where copying
  isn't possible, to be pasted in the last box.
- What is typed stays on the device (`lib/draft.ts`) until GitHub was opened. All drafts belong to who wrote them: when someone else signs in, `draftsOf` removes them before a page can read them.
  The lists in `lib/kept.ts` go in the same moment (`_app.tsx`). Anything else a page keeps on the device for a person belongs in `forgetDrafts`.

**An agent prepares, a person sends.** With "Prepare reports for me" on for that agent, `report_prepare` leaves a report on its person's `/report`. Without it the tool
refuses and says who can allow it, because a report is a step towards something public. Whoever has the right `agents` may turn it on (`OF` in `people.py`); without that right the agent
itself gets no answer any more, and nobody can turn it on. What waits already stays the person's. Server: `app/prepared.py`. Tests: `tests/test_prepared.py`.

- There is no tool to list, change, delete or send one, and never a GitHub token. `/report?prepared=ID` opens the same page with the same preview, last look and button.
  It has a draft of its own, so it can't touch what the person was writing.
- **The text is untrusted.** `begin()` in `link.ts` takes only the form's own boxes from it, never an address, a label or a detail. `clean()` in `prepared.py` takes out characters nobody can see and those that turn text
  around, and puts a space into what GitHub would hide, load, link under other words, or tell someone about (`_MARKUP`): tags, comments, character codes, links and pictures, footnotes, `@names`, `#12`,
  addresses of issues, formulas. Code blocks lose their fence and tables their head line, as both can hide words. Three or more lines without a letter or number become one empty line.
  A plain web address stays, and GitHub links it as it stands. What the person types is never changed.
- **Everything public is in sight.** On the last page of every report, and on both pages of a prepared one, each box is as high as its text (`.tall`), so nothing waits further down inside one.
  A prepared text of over 1,500 characters or 40 lines says so above the button.
- The page says which agent prepared it. The public text says only "An agent helped to write this.", which the person may take out.
- The app's details are loaded when the person goes on, with the person's rights. The agent only says whether they are wanted.
- The agent hears which box looks private, but not from a comparison with the saved printers, also when its person is an admin: it could find out a code by asking.
- Five wait for each person at most, and an agent can prepare ten in 24 hours. The same text twice is one. They are in `_reports.json` in the person's own folder, so they go with the account.
  A damaged file becomes `_reports.broken.json` for 30 days and a new one begins.
  One leaves when it is opened on GitHub or deleted. After 30 days it is no longer shown, and is taken out of the file the next time that is read.

## Tests

`python -m pytest tests`. `tests/test_app.py` and `tests/test_chat.py` run the real built server, so build `web/` first.

## The two slicers

`rust/ready/src/slice.rs` runs Bambu Studio and OrcaSlicer, each as a separate, unchanged program (both AGPL-3.0). Bambu Studio is the usual one and
comes with the image. OrcaSlicer is chosen per print (`slicer` in `prepare` and `prepare_plate`, kept in the plan's `asked`, so a print made again keeps it).

- **One version, and only tried printers.** `data/slicers.json` names the version, its download with size and SHA-256, and the printers it is for.
  2.5.5 refuses the H3C's start code, so only the A1 is in the list. To take a newer version or add a printer: slice real jobs with it (one color, two
  colors, a big one), compare grams and time with Bambu Studio, then change that file.
- **Settings** start from Bambu Studio's profiles for both. `rust/settings/src/orca.rs` gives OrcaSlicer its own names and values from `names`, `values` and
  `usual`. `without` lists what it doesn't have: a changed setting in that list gives a note. `usual` matters: OrcaSlicer flushes 0.3 times as much between
  colors unless it is told 1.
- **Set-up** (`rust/maker/src/orca.rs`): only a person with admin rights starts it (`POST /api/slicer/orcaslicer`, or `studio3d slicer install --yes`). It goes into `engines/`
  in the settings folder, about 650 MB, and counts only after a test block was sliced. Linux on Intel or AMD only; on a Mac the installed app is used. `GET /api/slicer` is the state.
  `STUDIO3D_ORCA` names another copy, for development.
- **A failed slice** is explained by `why_not` from the slicer's `result.json` and exit number, which both share. Macs write no `result.json`.
- **Where the time goes** (`time_parts`) comes from Bambu Studio's `result.json`. OrcaSlicer 2.5.5 doesn't say it.
- `more` and `easy` in `slicers.json` hold settings Bambu Studio keeps outside its print settings, such as `flush_multiplier`.
