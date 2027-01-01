"""The rest of the workshop, for the chat: ready-made designs, printers, filament and print jobs.

Nothing here can start a print. `ask_to_print` leaves a ticket that only a signed-in person's button approves.
Handlers take the chat's Work first, then the tool's inputs.
"""
from __future__ import annotations

import json
import os
import shutil
from concurrent.futures import ThreadPoolExecutor

from .. import know, notices
from .. import plate as plates
from ..bambu.state import describe_filaments
from ..easy import about, options, printer, settings
from ..spools import api as spools
from . import asks, incoming, screen, shape

NUM, STR = {"type": "number"}, {"type": "string"}


def _t(name, description, props, required=()):
    return {"name": name, "description": description, "input_schema": {
        "type": "object", "properties": props, "required": list(required), "additionalProperties": False}}


CHANGES = {"type": "object", "additionalProperties": False, "properties": {"process": {"type": "object"}, "filament": {"type": "object"}, "fins": {"type": "object"}},
           "description": "single settings, like {\"process\": {\"wall_loops\": 4}, \"filament\": {\"nozzle_temperature\": 235}, \"fins\": {\"fin_grip\": 40}}. "
                          "Keys and ranges come from print_settings"}
SETUP = {"printer": {"type": "string", "enum": sorted(settings.PRINTERS)}, "material": {"type": "string", "enum": sorted(settings.MATERIALS)},
         "goal": {"type": "string", "enum": list(settings.GOALS)}, "brand": STR}
ACTIONS = ["status", "camera", "pause", "resume", "cancel", "skip", "speed", "light", "dry"]
EVENTS = {"weighed": "weigh", "used": "use", "dried": "dried", "finished": "archive", "back": "restore",
          "placed": "place", "taken_out": "take-out"}

# What a tool needs its person to be allowed. Looking is always fine; the camera shows someone's home, so it isn't only looking.
NEEDS = {"printer": "prints", "set_slot": "filament", "save_spool": "filament", "log_spool": "filament", "ask_to_print": "prints"}


def needs(name: str, args: dict) -> str | None:
    if name == "printer" and args.get("action") == "status" or name == "saved_settings" and args.get("action") == "list":
        return None
    return "settings" if name == "saved_settings" else NEEDS.get(name)


TOOLS = [
    _t("find_design", "Search over 100 ready-made designs and the person's own templates (name signs, keychains, lithophanes, cookie cutters, boxes, brackets, "
       "dice, flexi toys, changes to an existing model such as split, hollow or add text). Try this before writing a script "
       "for a common object. Give `id` instead to read one design's settings before using it.",
       {"words": {**STR, "description": "plain words, like 'box with a hinged lid'"}, "id": STR}),
    _t("use_design", "Make the current model with a ready-made design. Give only settings that differ from the defaults, in mm. "
       "For a picture, SVG or 3D file setting pass an attachment id, or 'current' for the model in this chat. "
       "If the current model already came from this design, its other settings are kept. Returns four views and a print check.",
       {"id": STR, "settings": {"type": "object"}}, ["id", "settings"]),
    _t("save_template", "Keep something as one of the person's own templates, to reuse from the Library. Only when they ask. Give just "
       "a name to keep the current model with its settings, whether it came from a design or your script. Only templates from a design or a "
       "recipe can be shared with other people: for that, call with `guide` true first, then give recipe and params.",
       {"name": STR, "blurb": STR, "group": {"type": "string", "enum": ["names", "pictures", "home", "parts", "play", "wear", "change"]},
        "ask": {"type": "array", "items": STR, "description": "settings to ask for each time"},
        "guide": {"type": "boolean"}, "recipe": {"type": "object"}, "params": {"type": "array", "items": {"type": "object"}}}),
    _t("find_models", "Look for models on Thingiverse that can be brought in at once, or see what any pasted link to a model is. The person sees the results as cards. "
       "Gives each one's id, creator and license, and the `files` of a single model.",
       {"words": {**STR, "description": "what to look for in a few plain words, or the address they pasted"}, "page": {"type": "integer", "minimum": 1},
        "sort": {"type": "string", "enum": ["relevant", "popular", "newest", "makes"]}}, ["words"]),
    _t("get_model", "Bring in one model from Thingiverse, or from the address of a model file anywhere on the web, and make it the current model, with its creator and license kept. Give the link, or `model` and `file` from "
       "find_models. Only when they picked it or gave the link. Returns four views and a print check, like use_file, or what to choose from.", {"link": STR, "model": STR, "file": STR}),
    _t("my_library", "The person's own models and the ones others here share. words searches it. id gives one's facts and its `source`, for "
       "open_model and plate. keep puts a model in the library, when they ask: 'current', or print:JOB. Only the person can share it with others, "
       "in the Library.", {"words": STR, "id": STR, "keep": STR, "name": STR, "collection": {**STR, "description": "a folder name, such as Hooks"}}),
    _t("my_printers", "Every saved printer: what it is doing, problems, and the filament in each slot. "
       "If there are none, the person adds one on the Printers screen; they type its access code there, never here.", {}),
    _t("printer", "Look at or control one printer. camera shows you the print, to check on it or see what went wrong. Pause at "
       "once if a print is clearly failing. The rest only when asked; resume, cancel, skip and dry also wait for the person's yes.",
       {"name": STR, "action": {"type": "string", "enum": ACTIONS},
        "value": {**STR, "description": "speed: silent, standard, sport, ludicrous. light: on, off. dry: PETG, stop. skip: the numbers of the models in status to stop printing for good, such as 26,40"}},
       ["name", "action"]),
    _t("set_slot", "Tell a printer what filament is in a slot. Only when the person said what it is.",
       {"printer": STR, "unit": {"type": "integer"}, "slot": {"type": "integer"},
        "material": {"type": "string", "enum": sorted(printer.FILAMENT_IDS)}, "color": {**STR, "description": "#rrggbb"}},
       ["printer", "unit", "slot", "material", "color"]),
    _t("my_filament", "The person's spools: grams left, where each is, what is in each printer slot. need_g finds spools with "
       "enough for a print. A slot with `spool: null` holds one nobody has named; ask which (`maybe` lists likely ones).",
       {"material": STR, "need_g": NUM}),
    _t("filament_advice", know.ADVICE, {"use": {"type": "string", "enum": know.USES}, "mix": know.MIX, "printer": {**STR, "description": "a saved printer's name, to know what is loaded in it"},
        "need_g": {**NUM, "description": "grams the print takes"}, "material": {**STR, "description": "what they have in mind now"}}),
    _t("save_spool", "Add a spool, or change one by giving `spool`. Leave the brand out if unknown.",
       {"spool": STR, "material": STR, "color": {**STR, "description": "#rrggbb"}, "brand": STR, "name": STR,
        "net_g": {**NUM, "description": "filament on a full spool, default 1000"}, "left_g": NUM, "location": STR, "notes": STR,
        "count": {"type": "integer", "minimum": 1, "maximum": 50}}),
    _t("log_spool", "Record what happened to a spool. weighed takes scale_g (spool on the scale) or left_g; used takes grams; "
       "placed takes printer and slot and changes nothing on the printer itself. Pass on any `warning`.",
       {"spool": STR, "event": {"type": "string", "enum": list(EVENTS)}, "scale_g": NUM, "left_g": NUM, "grams": NUM,
        "printer": STR, "slot": {**STR, "description": "as my_filament names it, like '0:1'"}, "location": STR}, ["spool", "event"]),
    _t("print_settings", "Every process and filament setting there is: quality, walls, infill, speed, supports, temperature, "
       "cooling, retraction, flow. Shows the value now, the usual one and the allowed range. Alone it lists the main ones; use "
       "search for any other. With changes it checks them and says what each does and what to watch for. Changes nothing by itself.",
       {**SETUP, "search": {**STR, "description": "one or two words, like 'bridge' or 'fan'"},
        "kind": {"type": "string", "enum": list(options.KINDS)}, "changes": CHANGES}, ["printer", "material", "goal"]),
    _t("saved_settings", "Settings the person keeps under a name. list shows them, save keeps or replaces one, undo goes back to "
       "the version before. Save only when the person asks or agrees. Only the person can delete one.",
       {"action": {"type": "string", "enum": ["list", "save", "undo"]}, "name": STR, **SETUP, "changes": CHANGES}, ["action"]),
    _t("my_prints", "Recent print jobs with the settings used and what the slicer said. Read it before fixing a bad print. Give a job to see "
       "that one print whole: its picture, its supports, which way it faces and every note.", {"job": STR}),
    _t("change_print", "Remake a print in place with something changed, and slice it again. Everything you leave out stays as it is. "
       "The page they have open shows the result by itself. Never prints; a Print button that was waiting has to be asked for again.",
       {"job": STR, **SETUP, "changes": CHANGES, "reset": {"type": "boolean", "description": "drop earlier single settings and use only the changes given here"},
        "fins": {"type": "boolean", "description": "false leaves out the snap-off supports"},
        "pull": {"type": "array", "items": NUM, "minItems": 3, "maxItems": 3, "description": "direction of the main force on it"},
        "skip": {"type": "array", "items": STR, "description": "the settings picked for this model that should be left out, by id from `advice`. Replaces the earlier list; [] picks them all again"},
        "new_shape": {"type": "boolean", "description": "true puts this chat's current model in it"},
        "name": {**STR, "description": "rename it. With nothing but name or note, it isn't remade"}, "note": {**STR, "description": "the person's own note, kept with the print. Replaces the old one"}}, ["job"]),
    _t("plate", "The build plate: arrange, copy, size, cut, color and paint models before a print, the same as the person does by hand on its page. Give "
       "`source` to put a model on a new plate, or `id` for one there already. Without ops it only looks. All changes happen, or none. Returns "
       "the plate, its `problems` and a picture: look at it before you reply. For coloring a model that has no color settings, or part of "
       "it, this is the tool. The page updates by itself.\n" + plates.OPS,
       {"id": STR, "source": {**STR, "description": "'current' for this chat's model, or print:JOB, design:NAME or file:UPLOAD. Add takes the same"},
        "printer": {**STR, "description": "for a new plate: a saved printer's name, or its model"},
        "ops": {"type": "array", "maxItems": 100, "items": {"type": "object"}}}),
    _t("plate_ready", "Slice a build plate in its colors and make a print of it. Never prints: ask_to_print is next.",
       {"id": STR, "goal": {"type": "string", "enum": list(settings.GOALS)},
        "changes": {"type": "object", "description": 'print settings for the whole plate, like {"process": {"wall_loops": 4}}. Left out, the ones chosen for it before stay'}}, ["id"]),
    _t("ask_to_print", "Put a job from get_ready_to_print in front of the person with a Print button. It never starts a print "
       "itself. If it can't, it says why. Tell them any `warning`.",
       {"job": STR, "printer": STR, "unit": {"type": "integer"},
        "slot": {"type": "integer", "description": "with unit, when more than one slot fits"},
        "slots": {"type": "object", "description": 'for several colors, the slot of each: {"1": [32, 0], "2": [32, 1]}. Left out, the nearest loaded colors are used'}},
       ["job", "printer"]),
]


# ---- ready-made designs

def find_design(work, words="", id=None):
    from .. import tools as T
    if id:
        return T.get(id).public()
    hits = T.find(words)
    return {"designs": [{k: h[k] for k in ("id", "name", "blurb")} for h in hits[:12]], "more": max(0, len(hits) - 12)}


def use_design(work, id, settings):
    from .. import tools as T
    from ..tools import core
    t = T.get(id)
    try:
        now = work.info().get("design")
    except ValueError:
        now = None
    before = {x["picture"] for x in (now or {}).get("params", {}).get("items") or [] if x.get("picture")}
    given = core.with_paths(t, settings, lambda name: name if name in before else _file(work, name))
    if now and now["tool"] == id:
        given = {**now["params"], **given}
    work.emit(type="working", text=f"Making the {t.name.lower()}")
    r = make(work, id, given)
    return r if t.makes == "answer" else work._show(r)


def save_template(work, name="", blurb="", group=None, ask=None, guide=False, recipe=None, params=None):
    from .. import templates as X
    if guide:
        with open(os.path.join(os.path.dirname(X.__file__), "GUIDE.md"), encoding="utf-8") as f:
            return {"guide": f.read()}
    if recipe:
        return {"saved": X.save(name, recipe=recipe, params=params, group=group, blurb=blurb)}
    now = work.info()
    d = now.get("design")
    if not d:
        from .tools import as_params
        if not os.path.isfile(work.path(now, "script.py")):
            raise ValueError("this is a plain shape with no settings. Rebuild it with build_model and sliders first, or keep it as it is from the Library")
        if now.get("engine"):
            raise ValueError("a shape made in Sculta or Blender can't become a template with settings yet. The person can keep it as it is from the Library")
        with open(work.path(now, "script.py"), encoding="utf-8") as f:
            script = f.read()
        ps = [{**p, "advanced": p["name"] not in ask} if ask is not None else p for p in as_params(now["sliders"])]
        return {"saved": X.save(name, script=script, params=ps, group=group, blurb=blurb)}
    return {"saved": X.save(name, base=d["tool"], values=d["params"], ask=ask, group=group, blurb=blurb)}


def find_models(work, words, page=1, sort="relevant"):
    return incoming.search(work, words, page, sort)


def get_model(work, link=None, model=None, file=None):
    got = incoming.fetch(work, link, model, file)
    return work.use_upload(got) if isinstance(got, str) else got


def my_library(work, words="", id=None, keep=None, name=None, collection=""):
    from .. import origin, shelf
    from ..shelf import store
    from ..templates import me
    who, creator = me()
    if keep:
        made, path, title = origin.locate(work.out, f"design:{work.chat}" if keep == "current" else keep)
        return {"kept": shelf.add_model(who, creator, path, name or shelf.title(title), folder=collection, made=made)}
    facts = lambda d: {**{k: d[k] for k in ("id", "name", "note", "collection", "mine", "creator") if d[k] not in (None, "")}, "size_mm": d["about"].get("size_mm"),
                       **({"license": d["about"]["licence"]["plain"]} if d["about"].get("licence") else {})}
    if id:
        d = store.get(who, id)
        if d["kind"] != "model":
            raise ValueError("that is a template: use find_design and use_design")
        return {**facts(d), "source": f"file:{shelf.use(who, id, os.path.join(work.out, '_uploads'))}"}
    hits = [d for d in store.listing(who) if d["kind"] == "model" and not d["hide"] and all(w in f"{d['name']} {d['note']} {d['collection']} {d['creator']}".lower() for w in words.lower().split())]
    return {"models": [facts(d) for d in hits[:20]], "more": max(0, len(hits) - 20)}


def _file(work, ref: str) -> str:
    from .tools import attachment
    if ref != "current":
        return attachment(work.root, ref)
    now = work.info()
    keep = os.path.join(work.dir, "used", f"v{now['version']}.stl")      # a copy, so remaking never feeds on itself
    os.makedirs(os.path.dirname(keep), exist_ok=True)
    shutil.copyfile(work.path(now), keep)
    return keep


def remake(work, now: dict, values: dict) -> dict:
    """Sliders on a ready-made design."""
    d = now["design"]
    return make(work, d["tool"], {**d["params"], **values}, now["name"])


def make(work, tool: str, params: dict, name: str | None = None, **more):
    from .. import tools as T
    from ..easy import pipeline
    out = os.path.join(work.dir, "design")
    shutil.rmtree(out, ignore_errors=True)
    with work.lock:
        r = T.make(tool, params, out=out)
    if "stl" not in (r.get("files") or {}):
        return {k: v for k, v in r.items() if k not in ("dir", "params", "files")}
    made = os.path.join(r["dir"], r["files"]["stl"])
    mesh = shape.load(made)
    colors = len({p["color"] for p in r["parts"]})
    notes = [*r["notes"], *r["warnings"]]
    t = T.get(tool)
    sliders = [{"key": p.name, "label": p.label, "value": r["params"][p.name], "min": p.min, "max": p.max, "unit": p.unit or ""}
               for p in t.params if p.type in ("number", "integer") and not p.advanced and not p.show_if
               and p.min is not None and p.max is not None and r["params"][p.name] is not None][:6]      # the few Claude hears about each time
    info = work._keep(mesh, name or r["name"].replace("-", " "), "design", max(1, int(mesh.body_count)), notes, sliders=sliders,
                      design={"tool": tool, "params": r["params"]}, colors=colors,
                      parts=[{k: p[k] for k in ("name", "color", "size_mm")} for p in r["parts"]][:12],
                      files={n: os.path.join(r["dir"], r["files"][k]) for n, k in (("model.glb", "glb"), ("preview.png", "preview"), ("color.3mf", "3mf"))
                             if r["files"].get(k) and (n != "color.3mf" or colors > 1)}, **more)
    if pipeline.is_laid_out(made):
        pipeline.keep_as_laid(work.path(info))
    return info


# ---- printers

def my_printers(work):
    def look(p):
        try:
            s = printer.summary(p["name"])
            return {**p, "state": s["state_text"], "now": s["text"], "filament": describe_filaments(s),
                    "can_start_from_here": bool(p["allow_start"] and s["developer_mode"] is not False)}
        except (RuntimeError, OSError) as e:
            return {**p, "state": "Not answering", "now": str(e)}
    saved = printer.list_printers()
    if not saved:
        return {"printers": [], "note": "No printer is saved yet. The person adds it on the Printers screen."}
    with ThreadPoolExecutor(len(saved)) as ex:
        return {"printers": list(ex.map(look, saved))}


def use_printer(work, name, action, value=None):
    from .tools import picture, seen
    if action == "status":
        s = printer.summary(name)
        return _plain({k: s[k] for k in ("state", "text", "problems", "speed", "light", "nozzle_mm", "filaments", "filament_units")})
    if action == "camera":
        work.emit(type="working", text=f"Looking at {name}")
        p = printer.read(name, "camera", os.path.join(work.dir, "camera.jpg"))["path"]
        with open(p, "rb") as f:
            work.emit(type="picture", url=seen(work, f.read(), "jpg"), text=f"{name}'s camera")
        return [{"type": "text", "text": f"{name}'s camera, just now"}, picture(p)]
    ask = {"resume": f"Resume the print on {name}?", "cancel": f"Cancel the print on {name}? This can't be undone.",
           "dry": f"Dry filament on {name}? It heats to 65°C for 12 hours, so take any PLA out first."}.get(action)
    if ask and not (action == "dry" and value == "stop"):
        work._yes(ask, asks.digest("printer", name, action, value))
    return printer.control(name, action, value)


def set_slot(work, printer, unit, slot, material, color):
    return _printer.set_filament(printer, unit, slot, material, color)


_printer = printer      # `printer` is also an input name


def my_prints(work, job=None):
    from .tools import picture
    if job:
        p = screen.plan(work.out, job)
        shown = os.path.join(work.out, job, "preview.png")
        return [{"type": "text", "text": json.dumps({k: v for k, v in p.items() if k not in ("dir", "files")})}, *([picture(shown)] if os.path.isfile(shown) else [])]
    jobs = []
    for e in os.scandir(work.out):
        try:
            with open(os.path.join(e.path, "plan.json"), encoding="utf-8") as f:
                p = json.load(f)
            jobs.append((os.stat(f.name).st_mtime, {
                **about.read(e.path, p),
                **{k: p.get(k) for k in ("job", "printer", "material", "goal", "changes", "size_mm", "slice", "warnings", "notes")},
                "waiting_for_a_yes": bool(printer.waiting(e.path))}))
        except (OSError, ValueError):
            continue
    return {"jobs": [j for _, j in sorted(jobs, key=lambda x: -x[0])[:8]]}


def change_print(work, job, printer=None, material=None, goal=None, brand=None, changes=None, reset=False, fins=None, pull=None, new_shape=False, name=None, note=None, skip=None):
    from ..easy import about, pipeline
    p, folder = screen.plan(work.out, job), os.path.join(work.out, job)
    if name is not None or note is not None:
        said = about.write(folder, name, note)
        if not new_shape and not reset and all(x is None for x in (printer, material, goal, brand, changes, fins, pull, skip)):
            work.emit(type="job", job=job)
            return {"job": job, **said}
    asked = p.get("asked") or {}
    printer, same = printer or p["printer"].lower(), material in (None, p["material"])
    old = {} if reset else dict(p.get("changes") or {})
    if not same or printer != p["printer"].lower():          # what suits one filament or printer can harm another
        old.pop("filament", None)
    material, check = material or p["material"], None
    if new_shape:
        now = work.info()
        check, path = work._fit_to_print(now, printer, material), work._copy(now)
    else:
        path = pipeline.source_of(folder, os.path.join(work.out, "_uploads"))
    work.emit(type="working", text="Making the print again")
    with work.lock:
        plan = pipeline.prepare(path, printer, material, goal or p["goal"], pull=pull or asked.get("pull"), fins=asked.get("fins", True) if fins is None else fins,
                                out=work.out, brand=brand or (asked.get("brand") if same else None), into=job,
                                changes={k: {**old.get(k, {}), **(changes or {}).get(k, {})} for k in options.KINDS}, skip=skip)
    return work._made_ready(plan, check)


def ask_to_print(work, job, printer, unit=None, slot=None, slots=None):
    from ..spec import slugify
    folder = os.path.join(work.out, job)
    if slugify(job) != job or not os.path.isfile(os.path.join(folder, "plan.json")):
        raise ValueError(f"there is no job called {job!r}; my_prints lists them")
    if (unit is None) != (slot is None):
        raise ValueError("give unit and slot together")
    r = _printer.request_start(printer, folder, None if slot is None else [unit, slot], slots)
    work.emit(type="print", job=job, ticket=r["ticket"], printer=printer, filament=r["filament"])
    notices.asks({"folder": folder, "ticket": r["ticket"]}, printer, job, chat=work.chat)
    return {**{k: r[k] for k in ("filament", "filaments", "warning") if r.get(k)}, "status": "The person now sees a Print button. Nothing starts until they press it."}


def plate(work, id=None, source=None, printer="h3c", ops=()):
    from .tools import picture, seen
    if bool(id) == bool(source):
        raise ValueError("give the plate's id, or a source to start a new plate from")
    here = lambda s: f"design:{work.chat}" if s == "current" else s
    if source:
        work.emit(type="working", text="Putting it on a plate")
        id = plates.start(work.out, here(source), printer)["id"]
    if ops:
        work.emit(type="working", text="Changing the plate")
        plates.change(work.out, id, [{**o, "source": here(o["source"])} if "source" in o else o for o in ops])
    now, shown = plates.read(work.out, id), plates.picture(work.out, id, close=True)
    if source or ops:
        with open(shown, "rb") as f:
            work.emit(type="plate", plate=id, name=now["name"], picture=seen(work, f.read(), "png"))
    return [{"type": "text", "text": json.dumps(now)}, picture(shown)]


def plate_ready(work, id, goal="everyday", changes=None):
    work.emit(type="working", text="Getting the plate ready to print")
    return work._made_ready(plates.ready(work, id, goal, changes))


# ---- filament

def my_filament(work, material=None, need_g=None):
    return _plain(spools.run("list", {k: v for k, v in (("material", material), ("need_g", need_g)) if v is not None}))


def filament_advice(work, **d):
    return _plain(know.filament_advice(**d))


def _plain(x):
    """Without the serial numbers of spools and tags, which mean nothing to a conversation."""
    if isinstance(x, dict):
        return {k: _plain(v) for k, v in x.items() if k not in ("uuid", "tag_uid", "tray_uuid", "key", "bambu_id")}
    return [_plain(v) for v in x] if isinstance(x, list) else x


def save_spool(work, **d):
    return _plain(spools.run("update" if d.get("spool") else "add", d))


def log_spool(work, event, **d):
    return _plain(spools.run(EVENTS[event], d))


# ---- print settings

def print_settings(work, printer, material, goal, brand=None, search="", kind=None, changes=None):
    s = options.Setup(printer, material, goal, brand)
    r = options.check(s, changes) if changes else {}
    if search or not changes:
        rows = options.listing(s, changes, search=search, kind=kind)
        keep = ("kind", "key", "name", "help", "value", "usual", "unit", "min", "max", "choices")
        r["settings"] = [{k: x[k] for k in keep if x.get(k) is not None} for x in rows[:40]]
        if len(rows) > 40:
            r["more"] = f"{len(rows) - 40} more match; use narrower words"
    return r


def saved_settings(work, action, name=None, printer=None, material=None, goal="everyday", brand=None, changes=None):
    if action == "list":
        return {"saved": [{"name": n, **{k: v for k, v in s.items() if k not in ("before", "saved")}} for n, s in sorted(options.saved().items())]}
    if not name:
        raise ValueError("give the name")
    if action == "undo":
        return options.undo(name)
    if not printer or not material:
        raise ValueError("saving needs the printer and the material")
    return options.save(name, printer, material, goal, changes or {}, brand)


RUN = {"plate": plate, "plate_ready": plate_ready, "print_settings": print_settings, "saved_settings": saved_settings, "find_design": find_design, "use_design": use_design,
       "save_template": save_template, "my_library": my_library, "find_models": find_models, "get_model": get_model, "my_printers": my_printers, "printer": use_printer,
       "set_slot": set_slot, "my_filament": my_filament, "filament_advice": filament_advice, "save_spool": save_spool, "log_spool": log_spool,
       "my_prints": my_prints, "change_print": change_print, "ask_to_print": ask_to_print}
