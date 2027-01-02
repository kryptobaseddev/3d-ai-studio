# Setting up a printer and a filament

A person presses **Optimize** on a printer, a loaded slot or a spool. Bambuly then goes through the steps one by one: it makes each test print, follows it, asks what came out, works out the setting, keeps it, and goes
on. Nothing here asks Claude; the arithmetic is Rust. No test has been judged on a real print yet.

## The parts

| Where | What |
|---|---|
| `harness/studio3d/data/calibrate.json` | The two runs, `printer` and `filament`: which steps, in which order, and every word a person reads |
| `rust/calibrate/src/lib.rs` | What each answer means: `begin`, `test` (what to print), `judge` (answer to settings), `after`, `skip`, `redo` |
| `rust/calibrate/src/plates.rs` | The test models, drawn here. None is anyone else's |
| `rust/app/src/features/calibrate.rs` | The addresses and agents' tools, test prints as ordinary jobs, following the printer, problems, care |
| `rust/settings/src/measured.rs` | What was measured, in `measured.json` in the settings folder, with undo |
| `rust/spools/src/machines.rs`, `harness/studio3d/data/print_tables.json` | The printers: limits, what they measure themselves, how they are told to start; and their slicer profiles |
| `web/src/features/optimize/` | The screens, `/optimize` and `/optimize/<id>`, Problems in the guide, and Care on a printer |

A run is one file, `_optimize/<id>.json`, in the person's own folder of prints, so it survives restarts and can wait for days.

## The steps

| Step | In | What is printed | What the answer sets |
|---|---|---|---|
| `setup` | printer | nothing, a list to go through | |
| `own` | printer | the printer measures itself | kept by the printer |
| `dry` | filament | nothing, how warm and how long | |
| `heat` | filament | a tower, each floor at another temperature | nozzle temperature |
| `dynamics` | filament, on the P1P and P1S | a tower, each floor with more pressure advance | pressure advance. The others measure it before each print |
| `flow`, `fine` | filament | tiles with more and less plastic, first in big steps, then small ones | flow ratio |
| `melt` | filament | frames that ask for more and more plastic | the most it may melt per second |
| `strings` | filament | towers that pull back further each time | retraction |
| `layer` | both | squares all over the plate | first layer temperature, flow, and plate temperature |
| `size` | both | a block with a hole, measured with a caliper | size of parts, of holes, and the squeezed bottom edge |
| `reach` | printer | slopes and bridges | from which angle supports are made, and the longest bridge without them |
| `speed` | printer | frames at several speeds | outer wall speed |

- Three rounds at most for one step, so nobody prints in circles.
- What changes inside one test is set per object, or by lines put between the layers of the sliced file (`ready/src/steps.rs`).
- A test print waits for the person's yes like any other. An agent may prepare one and enter what a person saw. It starts one only with the switch for prints.
- A finish counts only some minutes after the start, because a printer reports the last print's end until the new one begins.
- The printer's own measuring moves it, so only a person at the page can start it.

## Whose setting wins

From weak to strong: Bambu Studio's profile, the maker's temperatures, what was measured for the printer, what was measured for this filament on this printer, Bambuly's rules for the shape, what the person chose
for a print. A measurement belongs to a printer model and a filament by brand and line (`SUNLU PETG`), not to one spool, so the next spool of the same has it too.

## Printers

Ten can be used for everything up to the print file: H3C, A1, A1 mini, A2L, P1P, P1S, P2S, X1C, H2S and P3C. Starting a print from Bambuly works on the H3C and the A1, where the way to do it is known. For the
others the page gives the file and waits for "It is printed". More are known by name and serial number only.

To add one: a line in `machines.rs`, its profiles in `print_tables.json`, its words in `docs/knowledge/printers.json`, and its key in the lists in `tools.json` and `chat.json`. Then slice every test for it once with
the real slicer: corners that a printer keeps free for itself have caught us before.

## When something goes wrong

`docs/knowledge/problems.json` has 31 problems, each with what to try, likeliest first. A step can name a `test` from the table above, or settings to `set`. "Helped" and "Didn't" are counted in `fixes.json` in the
settings folder, and what helped here before is said beside the step. `care.json` has 33 tasks with how often they are due. When one was done is in `care.json` in the settings folder.

## Where the ideas come from

Axiom asked for everything in a beginner's book on Bambu Lab printers to be in the app. The book is sold by its writer, so neither its text nor its pictures are here; what it teaches is written in our own words
and checked against Bambu Lab's pages. Where each part went:

| In the book | In Bambuly |
|---|---|
| Table of seven printers, open and closed ones | `machines.rs`, `knowledge/printers.json`, with the H3C, H2S and P3C added |
| Names of the parts | `knowledge/parts.json` |
| Unpacking, a firm place, first start | `setup` in the printer run, `care.json` under `new` and `moved` |
| First print, models from others, watching the first layer | The Find page, the print page, `guide.json` |
| The slicer's settings, what to touch and what not | `guide.json`, the goals, and `rules.json` |
| Each filament, its temperatures, drying and storing | `materials.json`, `lines.json`, `guide.json` under Filament, the `dry` step |
| The AMS: loading, kinds of spools, damp, less waste | `guide.json` under Filament feeding, `problems.json` |
| 30 problems, and what to do when nothing helps | `problems.json`. It also has too small holes and a bulging bottom edge |
| Flow, temperature and other tests | The steps above |
| Care each week, month and quarter, and per printer | `care.json` |
| Tools to have at hand | `guide.json` |
