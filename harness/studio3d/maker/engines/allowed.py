"""What a Blender script may say. Checked by blender_job.py in the very Python that then runs the script, so both read it the same way.

It is on its own here: Blender's Python can't see the app."""
import ast

BUILTINS = ("abs", "all", "any", "bool", "dict", "divmod", "enumerate", "filter", "float", "frozenset", "int", "len", "list", "map", "max", "min", "next",
            "pow", "print", "range", "reversed", "round", "set", "slice", "sorted", "str", "sum", "tuple", "zip", "isinstance",
            "ValueError", "TypeError", "RuntimeError", "ZeroDivisionError", "IndexError", "KeyError", "Exception")
OPS = {"object", "mesh", "curve", "curves", "surface", "mball", "transform", "sculpt", "geometry", "lattice", "armature", "pose", "particle",
       "cloth", "node", "collection", "uv", "rigidbody", "paint"}
IMPORTS = {"bpy", "bmesh", "mathutils", "mathutils.noise", "mathutils.geometry", "mathutils.kdtree", "mathutils.bvhtree", "math", "numpy", "random",
           "itertools", "functools"}
_NO = {"app", "utils", "wm", "libraries", "texts", "handlers", "timers", "msgbus", "driver_add", "drivers", "preferences", "expression", "types",
       "path_resolve", "driver_namespace", "script", "extensions",
       # what reaches files, programs or Python itself through numpy and the others; the same list as in sandbox.py
       "tofile", "fromfile", "save", "savez", "savez_compressed", "savetxt", "load", "loadtxt", "genfromtxt", "fromregex",
       "memmap", "open_memmap", "DataSource", "ctypeslib", "ctypes", "f2py", "lib", "testing", "dump", "export", "open",
       "os", "sys", "io", "subprocess", "builtins", "importlib", "trimesh", "shutil", "socket", "exchange"}
_PART = ("filepath", "filename", "directory", "cache_file", "cache_path", "save", "driver", "export", "import_")


def refuse(script: str) -> None:
    """Stop a script that reaches past modeling, before it runs. The job also refuses files and programs while it runs."""
    try:
        tree = ast.parse(script, "<script>")
    except SyntaxError as e:
        raise ValueError(f"line {e.lineno}: {e.msg}") from None

    def no(what, node):
        raise ValueError(f"line {node.lineno}: {what} isn't available to modeling scripts")
    for n in ast.walk(tree):
        if isinstance(n, (ast.Import, ast.ImportFrom)):
            if isinstance(n, ast.ImportFrom) and (n.level or n.module == "bpy"):
                no("importing parts of bpy", n)
            for name in [n.module] if isinstance(n, ast.ImportFrom) else [a.name for a in n.names]:
                if name not in IMPORTS:
                    no(name, n)
        names = [n.attr] if isinstance(n, ast.Attribute) else [a.name for a in n.names] if isinstance(n, ast.ImportFrom) else \
            [n.arg] if isinstance(n, ast.keyword) and n.arg else [n.id] if isinstance(n, ast.Name) else []
        for name in names:
            if name.startswith("__") or (not isinstance(n, ast.Name) and (name.startswith("_") or name in _NO)) or any(p in name.lower() for p in _PART):
                no(name, n)
        if isinstance(n, ast.Call) and any(k.arg is None for k in n.keywords):
            no("** in a call", n)
    # bpy.ops only as bpy.ops.<area>.<tool>
    fine = {id(n.value) for n in ast.walk(tree) if isinstance(n, ast.Attribute) and isinstance(n.value, ast.Attribute)
            and n.value.attr == "ops" and n.attr in OPS}
    # bmesh.ops.<tool>(...) only when called on the spot, which does nothing if `bmesh` was made to mean bpy
    fine |= {id(n.func.value) for n in ast.walk(tree) if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute)
             and isinstance(n.func.value, ast.Attribute) and isinstance(n.func.value.value, ast.Name) and n.func.value.value.id == "bmesh"}
    for n in ast.walk(tree):
        if isinstance(n, ast.Attribute) and n.attr == "ops" and id(n) not in fine:
            no("that part of bpy.ops", n)
