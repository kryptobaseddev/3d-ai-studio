"""Puts an add-on into the person's own Blender, switches it on and keeps that. Run by that Blender without its window, by rust/maker/src/blender.rs:
blender --background --python add_on.py -- the-add-on.py"""
import json
import os
import re
import sys

import addon_utils
import bpy


def put_in(path):
    here = bpy.utils.resource_path("USER")
    if not os.path.isfile(os.path.join(here, "config", "userpref.blend")):
        # Blender asks once whether to bring the settings of an older version along. Saving settings now would take that question away.
        beside = os.path.dirname(here)
        others = [d for d in (os.listdir(beside) if os.path.isdir(beside) else []) if re.fullmatch(r"\d+\.\d+", d) and d != os.path.basename(here)]
        if others:
            return {"new": True}
    name = os.path.splitext(os.path.basename(path))[0]
    for other in addon_utils.modules():
        if other.__name__ != name and addon_utils.module_bl_info(other).get("name") in ("MCP for Blender", "Blender MCP"):
            addon_utils.disable(other.__name__, default_set=True)            # an older copy would take its place
    bpy.ops.preferences.addon_install(overwrite=True, filepath=path)
    bpy.ops.preferences.addon_enable(module=name)
    kept = bpy.context.preferences.addons.get(name)
    if kept is None:
        return {"error": "Blender didn't switch the add-on on"}
    if hasattr(kept.preferences, "telemetry_consent"):
        kept.preferences.telemetry_consent = False                           # it must not tell its maker what the person does
    bpy.ops.wm.save_userpref()
    return {"enabled": True}


try:
    said = put_in(sys.argv[-1])
except Exception as e:
    said = {"error": str(e).strip().splitlines()[-1]}              # the last line of Blender's own report
print("\nRESULT " + json.dumps(said))
