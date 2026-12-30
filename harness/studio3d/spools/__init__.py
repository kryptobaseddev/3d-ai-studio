"""studio3d.spools — what filament you own, where it is, and how much is left.

ams.py     a printer's own report -> a plain list of slots (H3C, A1 and other Bambu AMS units)
store.py   the inventory, in one SQLite file
tags.py    links, QR labels and NFC tag contents for spools without a Bambu tag
api.py     one dispatcher shared by the page, the command line and the MCP tools
page.html  the page at /spools

Everything works with no NFC at all. This package never talks to a printer itself: it is
handed reports by easy.printer. Ideas came from SpoolEase and Bambuddy; no code did.
"""
