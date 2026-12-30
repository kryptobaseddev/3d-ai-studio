"""The app: one web server for the phone and desktop screens, the API and the MCP endpoint.

The name people see lives in brand.json and nowhere else.
Add an area by dropping a module in features/ and a folder in web/src/features/ (see docs/APP.md).
"""
import json
import os

with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "brand.json"), encoding="utf-8") as _f:
    BRAND = json.load(_f)
