"""studio3d.easy — "make it print well" for Bambu printers.

settings.py  plain-English goals -> Bambu Studio presets (small overlays on stock ones)
strength.py  choose the print direction from strength, supports and stability
fins.py      snap-off support fins, built natively with the manifold kernel
pipeline.py  one call: any mesh -> oriented, finned, explained, ready to slice
sources.py   find models on the web (links only) and pick up recent downloads
printer.py   guarded bridge to a locally run bambu-printer-mcp
server.py    localhost page for people; the MCP server exposes the same pipeline
"""
