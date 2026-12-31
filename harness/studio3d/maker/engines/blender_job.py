"""Runs inside Blender's own Python: one script in, one STL per object out. See __init__.py for what a script may do."""
import builtins
import io
import json
import os
import runpy
import sys
import traceback

D = sys.argv[1]
with open(os.path.join(D, "job.json"), encoding="utf-8") as f:
    JOB = json.load(f)
RULES = runpy.run_path(os.path.join(os.path.dirname(os.path.abspath(__file__)), "allowed.py"))


def answer(**out):
    with open(os.path.join(D, "out.json"), "w", encoding="utf-8") as f:
        json.dump(out, f)
    sys.stdout.flush()
    os._exit(0)                # Blender's own tidying up takes longer than the job


try:
    RULES["refuse"](JOB["script"])
except (ValueError, RecursionError, MemoryError) as e:
    answer(refused=str(e) or "that script can't be read")
try:
    import resource
    resource.setrlimit(resource.RLIMIT_CPU, (900, 900))
    resource.setrlimit(resource.RLIMIT_FSIZE, (2 << 30, 2 << 30))
except (ImportError, ValueError, OSError):
    pass

import bpy  # noqa: E402  (first: it brings the others)
import bmesh  # noqa: E402
import math  # noqa: E402
import mathutils  # noqa: E402
import numpy  # noqa: E402
import random  # noqa: E402

guard = {"on": False}
INSIDE = tuple(os.path.realpath(p) + os.sep for p in {sys.prefix, sys.base_prefix, os.path.dirname(bpy.__file__)})


def watch(event, args):
    """Python reports everything it does with files, programs and the network here, and a script can't switch this off."""
    if not guard["on"]:
        return
    if event == "open":
        path, mode = args[0], args[1]
        reading = not mode or not any(c in str(mode) for c in "wax+")
        if isinstance(path, (str, bytes)) and reading and os.path.realpath(os.fsdecode(path)).startswith(INSIDE):
            return                     # Blender loading its own parts
    elif not event.startswith(("subprocess", "socket", "ctypes", "shutil", "os.", "urllib", "ftplib", "smtplib", "winreg", "webbrowser")) \
            or event in ("os.listdir", "os.scandir"):
        return
    raise PermissionError("files, programs and the network aren't available to modeling scripts")


sys.addaudithook(watch)


def bring_in(name):
    import importlib
    return importlib.import_module(name)


def start():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.preferences.filepaths.use_scripts_auto_execute = False
    unit = bpy.context.scene.unit_settings
    unit.system, unit.length_unit, unit.scale_length = "METRIC", "MILLIMETERS", 0.001        # one Blender unit is one mm
    if not JOB["start"]:
        return None
    bpy.ops.wm.stl_import(filepath=os.path.join(D, "current.stl"))
    ob = bpy.context.object
    ob.name = "current"
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-4)
    bm.to_mesh(ob.data)
    bm.free()
    return ob


def results():
    """Every visible object, as it looks with its modifiers."""
    if bpy.context.object and bpy.context.object.mode != "OBJECT":
        bpy.ops.object.mode_set(mode="OBJECT")
    bpy.context.view_layer.update()
    deps, files = bpy.context.evaluated_depsgraph_get(), []
    balls = set()
    for ob in list(bpy.context.view_layer.objects):
        if ob.type not in ("MESH", "CURVE", "SURFACE", "META", "FONT") or ob.hide_render or ob.hide_get():
            continue
        if ob.type == "META":                      # one family of balls is one surface
            if ob.name.split(".")[0] in balls:
                continue
            balls.add(ob.name.split(".")[0])
        ev = ob.evaluated_get(deps)
        me = ev.to_mesh()
        if me is None or not me.polygons:
            continue
        me.calc_loop_triangles()
        co = numpy.empty(len(me.vertices) * 3, "f4")
        me.vertices.foreach_get("co", co)
        tri = numpy.empty(len(me.loop_triangles) * 3, "i4")
        me.loop_triangles.foreach_get("vertices", tri)
        m = numpy.array(ob.matrix_world)
        at = co.reshape(-1, 3) @ m[:3, :3].T + m[:3, 3]
        tri = tri.reshape(-1, 3)
        if numpy.linalg.det(m[:3, :3]) < 0:
            tri = tri[:, ::-1]
        ev.to_mesh_clear()
        rec = numpy.zeros(len(tri), dtype=[("n", "<f4", 3), ("v", "<f4", (3, 3)), ("a", "<u2")])
        rec["v"] = at[tri]
        name = f"part{len(files)}.stl"
        with open(os.path.join(D, name), "wb") as f:
            f.write(b"\0" * 80 + numpy.uint32(len(tri)).tobytes() + rec.tobytes())
        files.append(name)
    return files


def allowed(name, globals=None, locals=None, fromlist=(), level=0):
    return builtins.__import__(name, globals, locals, fromlist, level)      # which ones is checked before the script gets here


said, out = io.StringIO(), {"files": []}
try:
    first = start()
    safe = {n: getattr(builtins, n) for n in RULES["BUILTINS"] if hasattr(builtins, n)}
    safe["__import__"] = allowed
    safe["print"] = lambda *a, sep=" ", end="\n", **_: said.write(sep.join(map(str, a)) + end) if said.tell() < 20000 else None
    code = compile(JOB["script"], "<script>", "exec")
    bpy.ops.mesh.primitive_cube_add()                       # loads Blender's own helpers before the guard goes up
    bpy.data.objects.remove(bpy.context.object)
    if first:
        bpy.context.view_layer.objects.active = first
        first.select_set(True)
    guard["on"] = True
    try:
        exec(code, {"__builtins__": safe, "__name__": "script", "bpy": bpy, "bmesh": bmesh, "math": math, "mathutils": mathutils,
                    "Vector": mathutils.Vector, "np": numpy, "random": random, "P": JOB["params"], "current": first})
    finally:
        guard["on"] = False
    out["files"] = results()
except BaseException as e:
    lines = [f"line {f.lineno}: " for f in traceback.extract_tb(e.__traceback__) if f.filename == "<script>"]
    out["error"] = f"{lines[-1] if lines else ''}{type(e).__name__}: {e}"
answer(**out, said=said.getvalue())
