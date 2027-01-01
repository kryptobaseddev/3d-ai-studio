// Loaded into the web server by tests/connect.test.mjs: the pages where agents describe themselves, without the internet.
import dns from "node:dns/promises";
import http from "node:http";
import https from "node:https";
import { syncBuiltinESMExports } from "node:module";

const doc = (path, more) => ({ client_id: `https://claude.ai${path}`, client_uri: "https://claude.ai", grant_types: ["authorization_code", "refresh_token"], response_types: ["code"], token_endpoint_auth_method: "none", ...more });
const DOCS = Object.fromEntries([
  doc("/oauth/hosted", { client_name: "Claude", redirect_uris: ["https://claude.ai/api/mcp/auth_callback"] }),
  doc("/oauth/code", { client_name: "Claude Code", application_type: "native", redirect_uris: ["http://localhost/callback", "http://127.0.0.1/callback"] }),
].map((d) => [new URL(d.client_id).pathname, d]));

const pages = http.createServer((q, r) => { const d = DOCS[q.url]; r.writeHead(d ? 200 : 404, { "content-type": "application/json" }); r.end(JSON.stringify(d ?? {})); });
pages.listen(0, "127.0.0.1").unref();
const { lookup } = dns, { request } = https;
dns.lookup = (name, o) => (name === "claude.ai" ? Promise.resolve([{ address: "93.184.215.14", family: 4 }]) : lookup(name, o));
https.request = (url, o, cb) => (new URL(url).hostname === "claude.ai" ? http.request(`http://127.0.0.1:${pages.address().port}${new URL(url).pathname}`, { method: o?.method, headers: o?.headers, signal: o?.signal }, cb) : request(url, o, cb));
syncBuiltinESMExports();
