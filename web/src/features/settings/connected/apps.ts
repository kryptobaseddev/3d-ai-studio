import { brand } from "../../../lib/api";

/** What this server is called wherever a person names it. The same as in rust/app/src/agents.rs. */
export const NAME = `${brand.name} MCP`;
const id = NAME.toLowerCase().replace(/[^a-z0-9]+/g, "-");
const json = (o: unknown) => JSON.stringify(o, null, 2);

interface App { label: string; about: string; group: "Claude" | "Other agents"; where: string; text: (url: string, key: string) => string }
/** Every app with steps of its own, checked against its own documentation on 2026-12-31. All but `claude` use a key. */
export const APPS = {
  claude: { label: "Claude app", about: "Phone, web and computer", group: "Claude", where: "", text: (url) => url },
  code: { label: "Claude Code", about: "In a terminal", group: "Claude", where: "Run this in a terminal on that computer.",
    text: (url, key) => `claude mcp add --transport http --scope user ${id} ${url} --header "Authorization: Bearer ${key}"` },
  desktop: { label: "Claude Desktop", about: "With a key, needs Node.js", group: "Claude", where: "In Claude Desktop, open Settings, Developer, Edit Config, and add this. Then restart it.",
    text: (url, key) => json({ mcpServers: { [id]: { command: "npx", args: ["-y", "mcp-remote", url, ...(url.startsWith("http:") ? ["--allow-http"] : []), "--header", "Authorization:${AUTH}"], env: { AUTH: `Bearer ${key}` } } } }) },
  codex: { label: "Codex", about: "OpenAI", group: "Other agents", where: "Add this to ~/.codex/config.toml.", text: (url, key) => `[mcp_servers.${id}]\nurl = "${url}"\nhttp_headers = { "Authorization" = "Bearer ${key}" }` },
  cursor: { label: "Cursor", about: "Editor", group: "Other agents", where: "Add this to ~/.cursor/mcp.json.", text: (url, key) => json({ mcpServers: { [id]: { url, headers: { Authorization: `Bearer ${key}` } } } }) },
  vscode: { label: "VS Code", about: "Copilot", group: "Other agents", where: "In VS Code, run the command MCP: Open User Configuration, and add this.", text: (url, key) => json({ servers: { [id]: { type: "http", url, headers: { Authorization: `Bearer ${key}` } } } }) },
  agy: { label: "Antigravity", about: "Google", group: "Other agents", where: "Run this in a terminal on that computer.", text: (url, key) => `agy mcp add --type http -H "Authorization: Bearer ${key}" ${id} ${url}` },
  kimi: { label: "Kimi Code", about: "Moonshot", group: "Other agents", where: "Add this to ~/.kimi-code/mcp.json.", text: (url, key) => json({ mcpServers: { [id]: { url, headers: { Authorization: `Bearer ${key}` } } } }) },
  other: { label: "Another app", about: "Anything with MCP over HTTP", group: "Other agents", where: "Give the app these.", text: (url, key) => `Name: ${NAME}\nAddress: ${url}\nHeader: Authorization: Bearer ${key}` },
} as const satisfies Record<string, App>;
export type AppId = keyof typeof APPS;
export const GROUPS = ["Claude", "Other agents"] as const;
