"""studio3d.tools — ready-made design tools: pick one, fill in a few settings, get a printable model.

core.py      tool registry, settings, build and layout       export.py   files and preview picture
shapes.py    geometry on the manifold kernel                 pictures.py pictures and SVG -> outlines
names / picture_tools / home / fixings / play / wear / change / onto / sell / cases   the tools themselves
"""
from .core import GROUPS, TOOLS, build, catalog, find, get, make  # noqa: F401
from . import names, picture_tools, home, fixings, play, wear, change, onto, sell, cases  # noqa: E402,F401
