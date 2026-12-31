"""Stands in for Meshy's MCP server, on the port given. Refuses anyone without the key."""
import sys

import uvicorn
from mcp.server.mcpserver import MCPServer

s = MCPServer("fake-meshy")
asked: list[str] = []


@s.tool()
def get_balance() -> str:
    """How many credits are left."""
    return "120 credits, paid calls: " + ",".join(asked)


@s.tool()
def remesh_model(id: str, request_id: str = "") -> str:
    """Costs money."""
    asked.append(request_id)
    if id == "bad":
        raise ValueError("no such model")
    return f"remeshed {id}"


@s.tool()
def brand_new_paid_tool() -> str:
    """Not one the app knows."""
    raise AssertionError("must never be reached")


inner = s.streamable_http_app(json_response="json" in sys.argv)


async def app(scope, receive, send):
    if scope["type"] == "http" and dict(scope["headers"]).get(b"authorization") != b"Bearer msy_right":
        await send({"type": "http.response.start", "status": 401, "headers": []})
        return await send({"type": "http.response.body", "body": b"who are you, msy_wrong?"})
    await inner(scope, receive, send)

uvicorn.run(app, port=int(sys.argv[1]), log_level="error")
