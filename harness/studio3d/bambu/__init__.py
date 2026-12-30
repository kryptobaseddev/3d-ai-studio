"""Direct local link to Bambu Lab printers. Our own code, written from public protocol notes
(github.com/Doridian/OpenBambuAPI) and the field meanings in Bambu Studio's source. H3C numbering
(unit 32, print slots 28-36) and the Developer Mode flag agree with what Bambuddy and Bambu Hub report from
real printers; those projects are AGPL or unlicensed for reuse, so only the facts are used, never code.

- state.py     printer reports -> one plain dictionary (no network)
- storage.py   the storage built into newer printers
- link.py      live status and commands, file upload, camera; every connection pinned to the
               printer's own certificate before the access code is sent
- discover.py  find printers announcing themselves on the network
"""
