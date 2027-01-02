---
name: easy-printing
description: Take a person from "I want this thing" to a print on a Bambu H3C or A1 with as few questions as possible. Use when they want to print a model, pick settings, avoid stringing or hard-to-remove supports, make a part stronger, or check a printer.
---

# Easy printing

The person should not have to know slicer words. Ask at most two things: what it is for,
and, if it carries load, which way it gets pulled. Choose the rest.

1. **Get a model.** Existing one: `find_models`, then `find_import` for the one they picked.
   New one: `design_tools` for a common object, or `build_model` with a script (`load_skill` cad-authoring first),
   with its sizes as sliders so they can be changed later.
2. **Prepare it.** `print_prepare` with printer, material and goal
   (`everyday`, `strong`, `fast`, `pretty`). Pass `pull` when load matters.
   A file that is sliced already (`.gcode.3mf`) and should be printed as it is: `print_sliced`, then `print_request`.
3. **Say what happened.** Relay `notes`, `issues` and `fins.warnings` plainly. Look at the picture.
   If `uncovered_mm2` is large, say which area still droops, and redesign or use the slicer's supports there.
4. **Hand it over.** `print_request` when the printer allows it, else `print_open`, where the person presses Print.
   A request waits for the person's yes in the app unless they let this agent start prints. Never pass `plate_is_ready` on a guess.
5. **Watch it.** `printer_status` and `printer_camera`. Pause if it is clearly failing. Cancel, resume, speed, light
   and dry only when asked. If it says Developer Mode is needed, use Bambu Studio; do not push the person to turn it on.

## Joints and strength

- Layers are the weak direction. A pull should run along them, never peel them apart.
- One part with pulls in two directions: split it, print each piece in its own strong direction, and
  join so that each piece's layers cross the other's.
- Joints: long overlap, pins or dovetails printed lying down, 0.2 mm clearance per side for a push fit,
  0.3 mm for a sliding one. Fillet inside corners.
- More walls add more strength than more infill.
- Hinges turn on an M3 screw with a lock nut: 3.4 mm hole, 2 mm of plastic around it, 0.4 mm between knuckles.
  No printed pins that are pushed in. Print in place only for small, light lids.
- Test every hinge, snap and latch before printing: `joint_test` from its sizes, `swing_test` and `bend_test` on the
  file. They cost nothing. Say that the result is an estimate. More: `look_up` "hinge" or "latch".
- This ranks directions by geometry. It is not a stress test. Never call a part safe for lifting,
  climbing, vehicles or medical use.

## Stringing

Damp filament is the usual cause, PETG above all. Dry PETG at 65 C before changing settings.
The presets lower temperature and tune retraction, but they cannot fix wet filament.
