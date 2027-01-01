"""What the chat does in the person's own open Blender. Sent there by rust/maker/src/blender.rs, after allowed.py, and run by the add-on.

Only things Blender itself documents. Everything here prints its answer, and nothing it changes for a picture stays changed."""
import base64
import json
import math
import struct
import zlib

import bmesh
import bpy
import gpu
import mathutils


def run(code):
    """A script from the chat, read before it runs."""
    import builtins
    try:
        refuse(code, window=True)                                              # noqa: F821  (from allowed.py)
    except (ValueError, RecursionError, MemoryError) as e:
        raise ValueError(f"Not run: {e or 'that script cannot be read'}. Scripts here may model, render, import and export, and nothing else") from None
    safe = {n: getattr(builtins, n) for n in (*BUILTINS, "repr", "ord", "chr", "hasattr", "AttributeError", "StopIteration", "bytes", "complex",   # noqa: F821
                                             "__build_class__", "object", "property", "staticmethod", "classmethod", "super")}
    safe["__import__"] = lambda name, g=None, l=None, want=(), level=0: builtins.__import__(name, g, l, want, level)   # which ones was checked above
    exec(compile(code, "<script>", "exec"), {"__builtins__": safe, "__name__": "script", "bpy": bpy,
                                            "bmesh": bmesh, "mathutils": mathutils, "math": math})


def _shown(names=()):
    layer = bpy.context.view_layer
    every = [o for o in layer.objects if o.visible_get() and o.type not in ("CAMERA", "LIGHT", "SPEAKER", "LIGHT_PROBE")]
    if not names:
        return every
    gone = [n for n in names if n not in layer.objects]
    if gone:
        raise ValueError(f"there is no object called {gone[0]}")
    want = {layer.objects[n] for n in names}
    return [o for o in every if o in want or any(p in want for p in _parents(o))]


def _parents(o):
    while o.parent:
        o = o.parent
        yield o


def _room(objects):
    """Two corners around them, in the scene's own units."""
    at = [o.matrix_world @ mathutils.Vector(c) for o in objects for c in o.bound_box]
    if not at:
        return None
    return [mathutils.Vector(f(v[i] for v in at) for i in range(3)) for f in (min, max)]


def _n(x, places=3):
    return round(float(x), places)


def scene(find="", names=(), limit=40, health=False):
    s = bpy.context.scene
    objects = _shown(names) if names else list(bpy.context.view_layer.objects)
    objects = [o for o in objects if find.lower() in o.name.lower()]
    deps, out = bpy.context.evaluated_depsgraph_get(), []
    for o in objects[:limit]:
        r = {"name": o.name, "type": o.type.lower(), "at": [_n(v) for v in o.matrix_world.translation], "size": [_n(v) for v in o.dimensions]}
        if o.parent:
            r["parent"] = o.parent.name
        if not o.visible_get():
            r["hidden"] = True
        if o.modifiers:
            r["modifiers"] = [f"{m.name} ({m.type.lower()})" for m in o.modifiers]
        if o.material_slots:
            r["materials"] = [m.name for m in o.material_slots if m.name]
        if o.type == "MESH":
            ev = o.evaluated_get(deps)
            me = ev.to_mesh()
            r["faces"] = len(me.polygons)
            if health:
                bm = bmesh.new()
                bm.from_mesh(me)
                r["open_edges"] = sum(e.is_boundary for e in bm.edges)
                r["edges_with_more_than_two_faces"] = sum(len(e.link_faces) > 2 for e in bm.edges)
                r["loose_points"] = sum(not v.link_edges for v in bm.verts)
                r["volume"] = _n(bm.calc_volume(signed=True) * o.matrix_world.determinant())
                bm.free()
            ev.to_mesh_clear()
        out.append(r)
    u, active = s.unit_settings, bpy.context.view_layer.objects.active
    print(json.dumps({"file": bpy.data.filepath or "not saved yet", "scene": s.name, "objects_in_all": len(bpy.context.view_layer.objects), "matching": len(objects),
                      "active": active.name if active else None, "selected": [o.name for o in bpy.context.view_layer.objects if o.select_get()][:50],
                      "mode": bpy.context.mode.lower(), "engine": s.render.engine, "frame": s.frame_current,
                      "millimeters_per_unit": _n(u.scale_length * 1000, 6), "objects": out}))


def about():
    print(json.dumps({"blender_version": bpy.app.version_string, "file": bpy.data.filepath or "not saved yet"}))


# where each side looks from
SIDES = {"front": (0, -1, 0), "back": (0, 1, 0), "left": (-1, 0, 0), "right": (1, 0, 0), "top": (0, -0.01, 1), "bottom": (0, -0.01, -1),
         "three_quarter": (0.8, -1, 0.7)}


def _from(side, objects, wide, high):
    """Looking at them from that side, all of them in the picture."""
    room = _room(objects)
    if room is None:
        raise ValueError("there is nothing to see: every object is hidden")
    low, top = room
    middle, r = (low + top) / 2, max((top - low).length / 2, 1e-4)
    towards = mathutils.Vector(SIDES[side]).normalized()
    turn = towards.to_track_quat("Z", "Y").to_matrix().to_4x4()
    half = math.radians(18)
    away = r / math.sin(min(half, math.atan(math.tan(half) * wide / high)))
    view = (mathutils.Matrix.Translation(middle + towards * away) @ turn).inverted()
    near, far = max(away - 1.5 * r, away / 1000), away + 1.5 * r
    up = near * math.tan(half)
    across = up * wide / high
    lens = mathutils.Matrix(((near / across, 0, 0, 0), (0, near / up, 0, 0), (0, 0, -(far + near) / (far - near), -2 * far * near / (far - near)), (0, 0, -1, 0)))
    return view, lens


def _png(wide, high, rows):
    def part(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    lines = b"".join(b"\0" + rows[y * wide * 4:(y + 1) * wide * 4] for y in range(high - 1, -1, -1))      # Blender counts from the bottom
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", wide, high, 8, 6, 0, 0, 0)) + part(b"IDAT", zlib.compress(lines, 6)) + part(b"IEND", b"")


def look(view="now", objects=(), shading="", longest=900):
    place = [(a, r) for w in bpy.context.window_manager.windows for a in w.screen.areas if a.type == "VIEW_3D" for r in a.regions if r.type == "WINDOW"]
    if not place:
        raise ValueError("no 3D view is open in Blender")
    area, region = max(place, key=lambda p: p[1].width * p[1].height)
    space = area.spaces.active
    s, layer = bpy.context.scene, bpy.context.view_layer
    longest = max(200, min(int(longest), 2000))
    wide, high = region.width, region.height
    if view == "camera":
        if not s.camera:
            raise ValueError("the scene has no camera")
        wide, high = s.render.resolution_x, s.render.resolution_y
    elif view != "now":
        wide, high = 4, 3
    k = longest / max(wide, high)
    wide, high = max(16, round(wide * k)), max(16, round(high * k))
    if view == "now":
        seen, lens = space.region_3d.view_matrix.copy(), space.region_3d.window_matrix.copy()
    elif view == "camera":
        seen = s.camera.matrix_world.normalized().inverted()
        lens = s.camera.calc_matrix_camera(bpy.context.evaluated_depsgraph_get(), x=wide, y=high)
    else:
        seen, lens = _from(view, _shown(objects), wide, high)
    had = space.shading.type, space.overlay.show_overlays
    page = gpu.types.GPUOffScreen(wide, high)
    try:
        if shading:
            space.shading.type = {"solid": "SOLID", "wireframe": "WIREFRAME", "material": "MATERIAL", "rendered": "RENDERED"}[shading]
        space.overlay.show_overlays = view == "now" and had[1]
        page.draw_view3d(s, layer, space, region, seen, lens, do_color_management=True)
        with page.bind():
            dots = gpu.state.active_framebuffer_get().read_color(0, 0, wide, high, 4, 0, "UBYTE")
        dots.dimensions = wide * high * 4
        rows = bytearray(dots)
    finally:
        space.shading.type, space.overlay.show_overlays = had
        page.free()
    rows[3::4] = b"\xff" * (wide * high)
    print(json.dumps({"png": base64.b64encode(_png(wide, high, bytes(rows))).decode()}))
