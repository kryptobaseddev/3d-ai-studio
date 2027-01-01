# support-fins.mjs

The fin engine of [printfins.com](https://printfins.com), by gittrahan: https://github.com/gittrahan/support-fins at commit
`d879acc88413` (release 1.0.31), MIT, see LICENSE-support-fins.txt. Its code is unchanged; `scripts/fins_engine.mjs` bundles it into one file and adds a `draw` command that calls its drawWall.
We only pass it a model and read back the fins.

Inside the bundle, under their own licences (LICENSES-bundled.txt): three.js and three-mesh-bvh (MIT), clipper-lib (Boost 1.0, with Tom Wu's BSD-style
jsbn) and Manifold (Apache 2.0). Its STEP reader (LGPL) is not used by the command line and not included.
