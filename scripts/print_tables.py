"""Write harness/studio3d/data/print_tables.json: the goals, materials, limits and plain words the Rust print settings read.

The tables are still written in easy/settings.py, easy/options.py and easy/brands.py. Run this after changing one:
    .venv/bin/python scripts/print_tables.py
Once that Python is gone, the JSON file itself is where they are kept."""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "harness"))
PATH = os.path.join(ROOT, "harness", "studio3d", "data", "print_tables.json")


def tables() -> str:
    from studio3d.easy import brands, options, settings
    printers = {k: {**p, "layers": {str(h): name for h, name in p["layers"].items()}} for k, p in settings.PRINTERS.items()}
    flow = [{"brand": b, "line": line, **by} for (b, line), by in settings._FLOW.items()]
    return json.dumps({"version": settings.BUNDLE_VERSION, "plate": settings.PLATE, "printers": printers, "goals": settings.GOALS,
                       "materials": settings.MATERIALS, "petg_speeds": settings._PETG_SPEEDS, "flow": flow, "stock_flow": settings._STOCK_FLOW,
                       "easy": options.EASY, "limits": options.LIMITS, "chamber": options._CHAMBER, "kin": brands._KIN, "gritty": brands._GRITTY},
                      indent=1, ensure_ascii=False) + "\n"


if __name__ == "__main__":
    with open(PATH, "w", encoding="utf-8") as f:
        f.write(tables())
