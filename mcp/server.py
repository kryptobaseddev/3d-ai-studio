#!/usr/bin/env python3
"""Bambuly's tools over stdio, for an agent on this computer. The tools are in harness/studio3d/app/features/."""
import os
import sys

ROOT = os.environ.get("CLAUDE_PLUGIN_ROOT") or os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.execvp("bash", ["bash", os.path.join(ROOT, "bin", "studio3d"), "mcp", *sys.argv[1:]])      # bash, in case a checkout lost the exec bit
