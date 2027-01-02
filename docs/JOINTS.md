# Hinges, snaps and latches, tested before they are printed

`rust/joints` opens and closes a joint thousands of times on paper, says what fails first, and which size to change. It costs no tokens and takes about a second.
**Every answer is an estimate.** The numbers come from printed bars that labs pulled, not from printed hinges, and no answer has been compared with a real print over thousands of openings.
The advice for people and agents is in `docs/knowledge/guide.json`, groups "Hinges" and "Latches and snaps".

## The three tests

Agents have them as tools, the chat has them for the model it is working on, and the terminal runs them with `studio3d use`.

| Tool | Needs | Says |
|---|---|---|
| `joint_test` | sizes only: `screw_hinge`, `printed_hinge`, `snap_arm`, `clip`, `spring_latch` | does it turn, hold, wear out or crack, and the nearest size that lasts |
| `swing_test` | a file, a place on the moving part, the axis | where the parts hit or come too close at every angle; reads the hinge's sizes off the shapes and tests those |
| `bend_test` | a file, where the latch is pushed and held, or the pin that it snaps over | where the real shape is pulled hardest, the force, and how many openings it lasts |

```bash
studio3d use joint_test --json '{"joint": "clip", "pin_mm": 3, "hole_mm": 3.3, "wall_mm": 1.2, "mouth_mm": 2.8, "wide_mm": 16}'
studio3d use swing_test --json '{"file": "case.stl", "moving_file": "lid.stl", "axis_at": [0, 0, 0], "axis_along": "x", "open_deg": 110}'
```

Parts that touch when shut, as a lid on its rim, count as one piece in one file. Give them as two.

The verdict is `good`, `risky` (1 in 20 pretend prints or more fail, or something to watch) or `fails`. `fixes` name the input to change and what to.

## How it works

- **2,000 pretend prints.** Each gets its own stiffness, gaps and luck, as real prints differ. `life.rs` opens each one until it cracks, or up to the number asked (10,000 when left out: five times a day for over five years).
- **Cracks.** The pull at the worst place, against how many pulls printed bars survived (`plastics.rs`, with the source of each number). Across the layers a print holds half.
- **Bending.** `bend.rs` cuts the latch through, fills the outline with triangles (`flat.rs`) and bends it. An arm and a ring come out within about 12% of the textbook. `sizes.rs` uses the textbook for a straight arm and the same triangles for a ring.
- **Hinges.** `swing.rs` turns the real part in steps and measures the nearest gap. Under 0.1 mm will rub or catch in a print; under 0.2 mm might (`least_gap_mm`).
- **Wear.** Printed plastic rubbing on steel, a few hundredths of a millimeter in 10,000 openings.
- **Springs.** One that stays bent keeps between 40 and 80% of its push.

## What it can't see

- Bad printing: damp filament, a weak first layer, a seam at the worst place.
- Heat, sunlight, drops, and dirt in the hinge.
- A latch that bends sideways or twists: it is bent as one flat outline.
- Carbon and glass fiber and TPU, which it refuses. ABS borrows the numbers of ASA, and says so.

The first pen case is the one real comparison so far. Its lid caught when it was printed, and `swing_test` finds 0.07 mm between the lid and the hinge at 11 degrees.
When a real print disagrees with an answer, correct the number in `plastics.rs` or `sizes.rs` and write down the print.

Tests: `cargo test --profile tests -p studio3d-joints`.
