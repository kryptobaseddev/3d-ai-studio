"""Write harness/studio3d/data/print_tables.json: the goals, materials, limits and plain words the Rust print settings read, and tool_names.json
tools/tools.json, the built-in design tools and their settings, maker/chat.json, what Claude can do in the chat, app/tools.json, what outside
agents can do, and app/log.json, what the activity log can say.

The tables are still written in easy/settings.py, easy/options.py and easy/brands.py. Run this after changing one, or adding a tool:
    .venv/bin/python scripts/print_tables.py
Once that Python is gone, the JSON file itself is where they are kept."""
import json
import os
import sys
import types

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "harness"))
DATA = os.path.join(ROOT, "harness", "studio3d", "data")
PATH, NAMES = os.path.join(DATA, "print_tables.json"), os.path.join(DATA, "tool_names.json")
TOOLS = os.path.join(ROOT, "harness", "studio3d", "tools", "tools.json")

CHAT = os.path.join(ROOT, "harness", "studio3d", "maker", "chat.json")
AGENTS, LOG = (os.path.join(ROOT, "harness", "studio3d", "app", n) for n in ("tools.json", "log.json"))


def tables() -> str:
    from studio3d.easy import brands, options, settings
    printers = {k: {**p, "layers": {str(h): name for h, name in p["layers"].items()}} for k, p in settings.PRINTERS.items()}
    flow = [{"brand": b, "line": line, **by} for (b, line), by in settings._FLOW.items()]
    return json.dumps({"version": settings.BUNDLE_VERSION, "plate": settings.PLATE, "printers": printers, "goals": settings.GOALS,
                       "materials": settings.MATERIALS, "petg_speeds": settings._PETG_SPEEDS, "flow": flow, "stock_flow": settings._STOCK_FLOW,
                       "easy": options.EASY, "limits": options.LIMITS, "chamber": options._CHAMBER, "kin": brands._KIN, "gritty": brands._GRITTY},
                      indent=1, ensure_ascii=False) + "\n"


def tool_names() -> str:
    """The built-in design tools, so My Prints knows which models have settings."""
    from studio3d.tools import core
    return json.dumps(sorted(core.TOOLS), indent=1) + "\n"


def tools() -> str:
    """The built-in design tools with their settings, one on a line. Rust lists, reads and builds them from this."""
    from studio3d.tools import core
    more = lambda t: {"covers": t.covers, "free": t.free, "print_with": t.print_with}
    return "[\n" + ",\n".join(json.dumps({**t.public(), **more(t)}, ensure_ascii=False) for t in core.TOOLS.values()) + "\n]\n"


def chat() -> str:
    """What Claude can do in the chat, one tool on a line, and the texts that go with it."""
    from studio3d.app.features import maker
    from studio3d.maker import look, meshy, prompt, tools
    tools_ = ",\n".join(json.dumps(t, ensure_ascii=False) for t in tools.TOOLS)
    agents_ = [t["name"] for t in tools.TOOLS if t["name"] not in maker.ELSEWHERE]
    more = {"system": prompt.SYSTEM.replace(prompt.NAME, "{app}"), "agents": agents_, "guides": {"sculta": tools.SCULTA_GUIDE, "blender": tools.BLENDER_GUIDE}, "look": look.ASK, "cost": {"sculpt": meshy.CREDITS, "picture": meshy.PICTURE}}
    return f'{{"tools": [\n{tools_}\n],\n' + json.dumps(more, indent=1, ensure_ascii=False)[2:] + "\n"


def agents() -> str:
    """The tools of outside agents, one on a line, in the order they are listed."""
    from studio3d import __version__
    from studio3d.app import agents as a
    from studio3d.app.features import files
    from studio3d.app.server import load_features
    all_ = a.Agents(types.SimpleNamespace(features=load_features())).tools.values()
    one = lambda t: {"name": t.name, "description": t.description, "inputs": t.inputs, "required": t.required, "kind": t.kind, "needs": t.needs}
    more = {"guide": a.GUIDE, "daily": a.DAILY, "version": __version__, "files": files.KINDS}
    return json.dumps(more, indent=1, ensure_ascii=False)[:-2] + ',\n "tools": [\n' + ",\n".join(json.dumps(one(t), ensure_ascii=False) for t in all_) + "\n]}\n"


def log() -> str:
    from studio3d import journal
    one = lambda c: {"kind": c.kind, "says": c.says, "fields": {k: f.what for k, f in c.fields.items()}, "whose": c.whose, "each": c.each}
    return "{\n" + ",\n".join(f"{json.dumps(k)}: {json.dumps(one(c))}" for k, c in journal.CODES.items()) + "\n}\n"


if __name__ == "__main__":
    for path, text in ((AGENTS, agents), (LOG, log)):
        with open(path, "w", encoding="utf-8") as f:
            f.write(text())
    with open(CHAT, "w", encoding="utf-8") as f:
        f.write(chat())
    with open(PATH, "w", encoding="utf-8") as f:
        f.write(tables())
    with open(NAMES, "w", encoding="utf-8") as f:
        f.write(tool_names())
    with open(TOOLS, "w", encoding="utf-8") as f:
        f.write(tools())
