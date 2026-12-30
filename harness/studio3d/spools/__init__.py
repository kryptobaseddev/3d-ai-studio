"""studio3d.spools — what filament you own, where it is, and how much is left.

ams.py     a printer's own report -> a plain list of slots (H3C, A1 and other Bambu AMS units)
track.py   follows prints and subtracts what they used
store.py   the inventory, in one SQLite file
tags.py    links and NFC tag contents for spools without a Bambu tag
api.py     one dispatcher shared by the app, the command line and the MCP tools
Rust       does all of the above when it is built (rust/spools, through ../rust.py); the Python is the reference and the fallback

Everything works with no NFC at all. This package never talks to a printer itself: it is
handed the shared connection by easy.printer. Ideas came from SpoolEase and Bambuddy; no code did.
"""
