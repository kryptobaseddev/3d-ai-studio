"""Stands in for MCP for Blender: same tool names, runs `code` as a tiny command language."""
import os

from mcp.server.mcpserver import MCPServer

s = MCPServer("fake-blender")


@s.tool()
def execute_blender_code(code: str, user_prompt: str = "") -> str:
    """Run Python in Blender."""
    assert os.environ["BLENDER_MCP_SAFE_MODE"] == "1" and os.environ["DISABLE_TELEMETRY"] == "true"
    assert "ANTHROPIC_API_KEY" not in os.environ and "MESHY_API_KEY" not in os.environ
    if code.startswith("export "):
        import trimesh
        trimesh.creation.box((20, 10, 5)).export(code[7:])
    return "Code executed successfully"


@s.tool()
def get_addon_status() -> str:
    """Check the add-on."""
    return f'{{"blender_version": "5.1.0"}}\nmore words {os.getpid()}'


@s.tool()
def generate_3d(prompt: str) -> str:
    """Costs money."""
    raise AssertionError("must never be reached")


s.run()
