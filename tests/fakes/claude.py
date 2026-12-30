"""A stand-in for Claude's streaming API. `script` holds the replies to give, in order; `seen` the requests it got."""
import json
import re
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = "sk-ant-test-1"


def tool(tid, use, /, **inp):
    return {"type": "tool_use", "id": tid, "name": use, "input": inp}


def text(t):
    return {"type": "text", "text": t}


def pages(*found):
    """What a web search brings back: (address, title) pairs, or an error's name."""
    content = {"type": "web_search_tool_result_error", "error_code": found[0]} if isinstance(found[0], str) else [
        {"type": "web_search_result", "url": u, "title": t, "encrypted_content": "x", "page_age": None} for u, t in found]
    return [{"type": "server_tool_use", "id": "s1", "name": "web_search", "input": {"query": "x"}},
            {"type": "web_search_tool_result", "tool_use_id": "s1", "content": content}, text("done")]


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):                                  # /v1/models, the free check of a key
        ok = self.headers.get("x-api-key") == KEY
        b = json.dumps({"data": self.server.models} if ok else {"type": "error"}).encode()
        self.send_response(200 if ok else 401)
        self.send_header("Content-Length", str(len(b)))
        self.end_headers()
        self.wfile.write(b)

    def do_POST(self):
        f, body = self.server, json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        f.seen.append((body, dict(self.headers)))
        if KEY not in (self.headers.get("x-api-key"), (self.headers.get("Authorization") or "").removeprefix("Bearer ")):
            b = json.dumps({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}).encode()
            self.send_response(401)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(b)))
            self.end_headers()
            self.wfile.write(b)
            return
        if body["model"] in f.refuse:
            b = json.dumps({"type": "error", "error": {"type": "invalid_request_error", "message": "thinking.type: unsupported"}}).encode()
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(b)))
            self.end_headers()
            self.wfile.write(b)
            return
        blocks = f.script.pop(0)
        if not body.get("stream"):
            b = json.dumps({"id": "msg_1", "type": "message", "role": "assistant", "model": body["model"], "content": blocks, "stop_reason": "end_turn",
                            "stop_sequence": None, "usage": {"input_tokens": 1000, "output_tokens": 5}}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(b)))
            self.end_headers()
            self.wfile.write(b)
            return
        stop = blocks.pop() if isinstance(blocks[-1], str) else "tool_use" if any(b["type"] == "tool_use" for b in blocks) else "end_turn"
        ev = [("message_start", {"message": {"id": f"msg_{len(f.seen)}", "type": "message", "role": "assistant", "model": body["model"],
                                             "content": [], "stop_reason": None, "stop_sequence": None,
                                             "usage": {"input_tokens": 1000, "output_tokens": 1}}})]
        for i, b in enumerate([{"type": "thinking", "thinking": "", "signature": ""}] + blocks):
            start = dict(b)
            if b["type"] == "tool_use":
                start["input"], d = {}, [{"type": "input_json_delta", "partial_json": json.dumps(b["input"])}]
            elif b["type"] == "text":
                start["text"], d = "", [{"type": "text_delta", "text": w} for w in re.findall(r"\S+\s*", b["text"])] if f.slow else [{"type": "text_delta", "text": b["text"]}]
            else:
                d = [{"type": "signature_delta", "signature": f"sig-{len(f.seen)}"}]
            ev += [("content_block_start", {"index": i, "content_block": start}),
                   *(("content_block_delta", {"index": i, "delta": x}) for x in d), ("content_block_stop", {"index": i})]
        ev += [("message_delta", {"delta": {"stop_reason": stop, "stop_sequence": None}, "usage": {"output_tokens": 500}}), ("message_stop", {})]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        try:
            for n, d in ev:
                self.wfile.write(f"event: {n}\ndata: {json.dumps({'type': n, **d})}\n\n".encode())
                self.wfile.flush()
                if f.slow and n == "content_block_delta":
                    time.sleep(f.slow)
        except OSError:
            f.hung_up += 1


def opus(v, day):
    return {"type": "model", "id": f"claude-opus-{v}", "display_name": f"Claude Opus {v.replace('-', '.')}", "line": "opus",
            "lifecycle": "active", "created_at": f"{day}T00:00:00Z"}


def start():
    import threading
    s = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    s.seen, s.script, s.slow, s.hung_up = [], [], 0, 0
    s.refuse, s.models = set(), [opus("5-5", "2026-09-21"), opus("5-6", "2026-11-20"),
                                 {**opus("9", "2027-01-01"), "id": "claude-sonnet-9", "line": "sonnet"}]
    s.url = f"http://127.0.0.1:{s.server_address[1]}"
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return s
