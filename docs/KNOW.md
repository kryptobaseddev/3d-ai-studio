# What the app knows

There are two sides. **Bambuly's own knowledge** says which settings suit a model, which filament is for what, and what sticks to what. It ships with the app,
is renewed without a new app version, and works offline. **A person's knowledge** is what they and their agents learned: memories, notes, and print settings that
worked for them. Both live in one store, `knowledge.db` in the settings folder, kept by [AKB](https://www.npmjs.com/package/@cleocode/akb-core). A person's own side is read first and wins.

## Bambuly's own knowledge

`docs/knowledge/`, plain JSON. Change these, never `pack.json`:

| File | What |
|---|---|
| `rules.json` | settings to pick for a model, and ideas to offer |
| `materials.json` | each filament: what it is for, what to watch, scores from 0 to 3; the uses to choose by; special kinds such as silk |
| `pairs.json` | what happens when two plastics meet in one print |
| `guide.json` | settings and habits, with a verdict: worth it, sometimes, skip it |
| `lines.json` | the makers' temperatures, speeds and drying (made by `scripts/filament_lines.mjs`) |
| `problems.json` | what goes wrong, and what to try, likeliest first (docs/CALIBRATE.md) |
| `care.json` | looking after a printer: what, when, which printers |
| `printers.json`, `parts.json` | the printers in words, and what their parts are called. Their numbers are in `rust/spools/src/machines.rs` |
| `sources.json` | where each of these came from |
| `about.json` | the version of the knowledge, and what each one brought |

The scores are our own reading of the sources, not measurements.

### Sending out new knowledge

1. Change the files. Add a line at the top of `news` in `about.json`: a version of its own (`2027.1.14`, or `2027.1.14.2` for a second one that day) and what it brings, in plain words.
2. `node web/knowledge.ts` checks everything and writes `pack.json`. `tests/akb.test.mjs` fails if you forget.
3. Merge it into `main`. A merge that touches only `docs/` builds no new app.

Every Bambuly looks at `pack.json` on `main` every six hours (`knowledge` in `app/brand.json`), or when an admin presses Check now under Settings, System. It takes a pack only when all of this holds:
it is whole, it is newer, its `format` is one this app can read (`FORMAT` in `web/src/server/knowledge/pack.ts`), it goes into an empty test store, every rule sets only what a rule may set and within the
limits in `rust/settings` for every printer, filament and goal, and no temperature is out of bounds. It is taken as a whole or not at all, and what was there keeps working.
Prints that are ready keep their settings. An admin can turn this off.

Trust rests on HTTPS and on who can merge into `main`, the same as for the app itself. The digest inside the pack finds damage; it is not a signature.
A change that an older app couldn't use needs a higher `FORMAT` (2 since problems, care and printers came in). Older apps then stay with what they have until they are updated.

### Who reads it

Only the web server opens the store (`web/src/server/knowledge/`): `store.server.ts` opens and installs, `updates.server.ts` looks for newer, `mine.server.ts` is a person's side. For the engine it writes
`knowledge/system.json` and, for each person with something of their own, `knowledge/people/<home>.json`. `rust/spools/src/known.rs` reads those, or the files that came with
the app when those are missing, broken or older.

The reasoning is `rust/know`.

## A rule

```json
{"id": "slim-trees", "when": {"supports": true, "ceiling_mm2": {"min": 100}}, "leave": ["support_type", "support_style"],
 "set": {"process": {"support_style": "tree_slim"}}, "apply": true, "sure": "high", "name": "…", "say": "…", "why": "…", "sources": ["slices"]}
```

- `when`: every condition must hold. A list means one of these, `min` and `max` a range, `has` a word in it. Facts about the shape come from `rust/know/src/facts.rs`; the rest are `printer`, `material`, `goal`, `brand`, `supports` and `braced`.
- `leave`: if a person or a design chose one of these settings, the rule stays out of it. It must name everything in `set`.
- `apply`: true sets it by itself. False only offers it as an idea. Set it by itself only when it is cheap to be wrong or well tested, never for `layer_height`, because fins are drawn for one.
- `sure`: `high` when we checked it in sliced files or the maker says it, otherwise `fair`.
- When two rules want the same setting, the first in the file wins.

Every claim needs a source someone opened. `slices` means our own test slices, which are the slicer's estimates and no real prints. `tests/akb.test.mjs` checks that every rule is allowed on every printer, filament and goal.

## A person's knowledge

Each person has a space of their own (`user:<id>`), which nobody else's agent can read, and which goes when the account goes. Never write anything of a person's in `main`: it could clash with the next version there.
They read, correct and delete it under Settings, AI and tools. Limits: 60 memories, 100 notes, 40 settings. Keys and passwords are refused.

- The chat has `remember`, `keep_note`, `keep_setting`, `forget`, and `look_up`, which searches theirs first. Other agents have `memory_read`, `memory_keep`, `memory_keep_setting` and `memory_forget`.
- A setting of their own is a rule like the ones above, checked for everywhere it applies. It comes before Bambuly's rules, shows on the print with a switch, and what they pick for one print still wins.
- Memories are also kept in the old `memories` table in `chats.db`, so that going back to an older version of the app loses nothing. What such a version changed or deleted is taken over at the next start.

## In a print

`rust/job` asks it (`tune.rs`) after the model is turned and its supports are decided. The plan keeps a person's own `changes` apart from `advice`
(`used`, `off`, `ideas`, `set`, `facts`). Rules a person turned off are in `asked.skip` and stay off when the print is made again; `["*"]` is all of them.
`POST /api/prints/tune {job, rule, on}` turns one off or on, or takes up an idea.

Agents: `print_prepare` returns `advice` and takes `skip`; `print_tune`, `filament_advice` and `look_up`. The chat has `filament_advice`, `look_up`, and `skip` on `change_print`.

## Not yet

Nothing here has been judged on a real print. Colors that lie flush in a surface are measured as one shape, so thin letters among them aren't noticed. Prints still use one kind of plastic each, so a contact layer in another filament is only explained.
