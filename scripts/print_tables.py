"""Write harness/studio3d/data/print_tables.json: the goals, materials, limits and plain words the Rust print settings read, and tool_names.json
tools/tools.json, the built-in design tools and their settings, and maker/chat.json, what Claude can do in the chat.

The tables are still written in easy/settings.py, easy/options.py and easy/brands.py. Run this after changing one, or adding a tool:
    .venv/bin/python scripts/print_tables.py
Once that Python is gone, the JSON file itself is where they are kept."""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "harness"))
DATA = os.path.join(ROOT, "harness", "studio3d", "data")
PATH, NAMES = os.path.join(DATA, "print_tables.json"), os.path.join(DATA, "tool_names.json")
TOOLS = os.path.join(ROOT, "harness", "studio3d", "tools", "tools.json")

CHAT = os.path.join(ROOT, "harness", "studio3d", "maker", "chat.json")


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
    from studio3d.maker import look, meshy, tools
    tools_ = ",\n".join(json.dumps(t, ensure_ascii=False) for t in tools.TOOLS)
    more = {"guides": {"sculta": tools.SCULTA_GUIDE, "blender": tools.BLENDER_GUIDE}, "look": look.ASK, "cost": {"sculpt": meshy.CREDITS, "picture": meshy.PICTURE}}
    return f'{{"tools": [\n{tools_}\n],\n' + json.dumps(more, indent=1, ensure_ascii=False)[2:] + "\n"


if __name__ == "__main__":
    with open(CHAT, "w", encoding="utf-8") as f:
        f.write(chat())
    with open(PATH, "w", encoding="utf-8") as f:
        f.write(tables())
    with open(NAMES, "w", encoding="utf-8") as f:
        f.write(tool_names())
    with open(TOOLS, "w", encoding="utf-8") as f:
        f.write(tools())
