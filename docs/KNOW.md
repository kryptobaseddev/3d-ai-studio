# What the app knows about printing

Settings that suit a model, which filament for what, and what sticks to what. It ships with the app, works offline, and feeds the print page, the guide (`/guide`) and every agent.

## Where it is

`harness/studio3d/data/know/`, plain JSON:

| File | What |
|---|---|
| `rules.json` | settings to pick for a model, and ideas to offer |
| `materials.json` | each filament: what it is for, what to watch, scores from 0 to 3; the uses to choose by; special kinds such as silk |
| `pairs.json` | what happens when two plastics meet in one print |
| `guide.json` | settings and habits, with a verdict: worth it, sometimes, skip it |
| `sources.json` | where each of these came from |

Makers' temperatures and drying are **not** here. They stay in `data/filament_lines.json` and `easy/brands.py`, which also set the print; the guide only shows them.
The scores are our own reading of the sources, not measurements.

The reasoning is `rust/know`, called through `know.py`. There is no Python version: without Rust, `advise` answers None and prints get the settings of their goal, as before.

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

Every claim needs a source someone opened. `slices` means our own test slices, which are the slicer's estimates and no real prints. `tests/test_know.py` checks that every rule is allowed on every printer, filament and goal.

## In a print

`pipeline.prepare` and `prepare_plate` call `know.tune` after the model is turned and its supports are decided. The plan keeps a person's own `changes` apart from `advice`
(`used`, `off`, `ideas`, `set`, `facts`). Rules a person turned off are in `asked.skip` and stay off when the print is made again; `["*"]` is all of them.
`POST /api/prints/tune {job, rule, on}` turns one off or on, or takes up an idea.

Agents: `print_prepare` returns `advice` and takes `skip`; `print_tune`, `filament_advice` and `look_up`. The chat has `filament_advice`, `look_up`, and `skip` on `change_print`.

## Not yet

Nothing here has been judged on a real print. Colors that lie flush in a surface are measured as one shape, so thin letters among them aren't noticed. Prints still use one kind of plastic each, so a contact layer in another filament is only explained.
