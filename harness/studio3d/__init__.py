"""studio3d — the engine behind Bambuly.

A local-first, manifold-by-construction 3D modeling engine that turns a
structured ModelSpec into print-ready files.

Subpackages / modules:
    dsl       - the CSG geometry DSL the agent writes against
    sandbox   - safe execution of authored geometry scripts
    validate  - print-readiness validation
    exporters - STL / 3MF / GLB / thumbnail / manifest emission
    spec      - the ModelSpec contract
    cli       - the `studio3d` command-line entrypoint
"""
__version__ = "0.3.0"
