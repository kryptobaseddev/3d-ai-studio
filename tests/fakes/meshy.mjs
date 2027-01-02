// Meshy's side: its addresses for models and pictures, and its tools for agents (MCP), as answered on 2026-12-30.
import { createServer } from 'node:http'
import { randomUUID } from 'node:crypto'
import { glb, round } from './solids.mjs'

export const KEY = 'msy_test_1'
const PHOTO = Buffer.from('/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/wAALCAABAAEBAREA/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/9oACAEBAAA/APn+v//Z', 'base64')
export { PHOTO }

async function serve(t, f) {
  const s = createServer(async (q, r) => {
    const all = []
    for await (const d of q) all.push(d)
    const json = (o, status = 200, head = {}) => r.writeHead(status, { 'Content-Type': 'application/json', ...head }).end(JSON.stringify(o))
    await f(q, all.length ? JSON.parse(Buffer.concat(all)) : {}, { json, bytes: (b) => r.end(b), r })
  })
  await new Promise((d) => s.listen(0, '127.0.0.1', d))
  t.after(() => { s.closeAllConnections(); s.close() })
  return `http://127.0.0.1:${s.address().port}`
}

/** `m.orders` are the paid ones; `m.hold` is waited for before an order is answered. A figure comes as AI makers send them: lying down, one unit tall, two shells in each other, one with a hole. */
export async function start(t) {
  const m = { orders: [], polls: 0, hold: null }, tall = (p, x, y, z) => [p[0] * x, p[2] * y + z, -p[1] * x]
  const figure = [...round(0.5, 3).map((f) => f.map((p) => tall(p, 0.6, 0.8, 0))), ...round(0.25, 2).slice(5).map((f) => f.map((p) => tall(p, 1, 1, 0.5)))]
  m.url = await serve(t, async (q, body, a) => {
    const mine = q.headers.authorization === `Bearer ${KEY}`
    if (q.method === 'POST' && q.url.startsWith('/openapi/')) { m.orders.push([q.url, body]); await m.hold; return a.json({ id: 'task-1', status: 'PENDING', output: null }, 202) }
    if (q.url === '/openapi/v2/balance') return mine ? a.json({ balance: 100 }) : a.json({}, 401)
    if (q.url === '/openapi/v2/tasks/task-1' && mine) {
      const done = ++m.polls % 2 === 0, output = m.orders.at(-1)[0].endsWith('-to-image') ? { image_urls: [`${m.url}/p.png`] } : { model_urls: { glb: `${m.url}/m.glb` } }
      return a.json({ id: 'task-1', status: done ? 'SUCCEEDED' : 'IN_PROGRESS', progress: 50, output: done ? output : null, consumed_credits: done ? 15 : null })
    }
    if (q.headers.authorization) return a.json({ error: 'the key was sent to where the files are' }, 500)
    if (q.url === '/p.png') return a.bytes(PHOTO)
    return q.url === '/m.glb' ? a.bytes(glb(figure)) : a.json({}, 404)
  })
  return m
}

const TOOLS = [['get_balance', {}], ['remesh_model', { id: { type: 'string' }, request_id: { type: 'string' } }], ['brand_new_paid_tool', {}]].map(([name, properties]) => ({ name, description: `${name}.`, inputSchema: { type: 'object', properties } }))
/** Its tools for agents. `stream`: answered as events. `modern`: only the newest way of talking, and the second call is hung up on. */
export async function agents(t, { stream = false, modern = false } = {}) {
  const s = { ids: [], calls: [] }, id = randomUUID()
  s.url = `${await serve(t, (q, m, { json, r }) => {
    if (q.headers.authorization !== 'Bearer msy_right') return r.writeHead(401).end('who are you, msy_wrong?')
    if (q.method !== 'POST') return r.writeHead(q.method === 'DELETE' ? 200 : 405).end()
    const say = (x, status = 200) => {
      const o = { jsonrpc: '2.0', id: m.id, ...x }
      return stream ? r.writeHead(status, { 'Content-Type': 'text/event-stream', 'Mcp-Session-Id': id }).end(`event: message\ndata: ${JSON.stringify(o)}\n\n`) : json(o, status, modern ? {} : { 'Mcp-Session-Id': id })
    }
    if (m.id === undefined) return r.writeHead(202).end()
    const { name, arguments: given = {} } = m.params ?? {}, text = (v, isError) => say({ result: { content: [{ type: 'text', text: v }], ...(isError ? { isError } : {}) } })
    if (modern && m.method === 'initialize') return say({ error: { code: -32022, message: 'too old', data: { supported: ['2026-07-28'] } } }, 400)
    if (!modern && m.method !== 'initialize' && q.headers['mcp-session-id'] !== id) return r.writeHead(404).end()
    if (m.method === 'initialize') return say({ result: { protocolVersion: m.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'x', version: '1' } } })
    if (m.method === 'server/discover') return say({ result: { supportedVersions: ['2026-07-28'], capabilities: { tools: {} } } })
    if (m.method === 'tools/list') return say({ result: { tools: TOOLS } })
    s.calls.push(name)
    if (modern) {
      if (q.headers['mcp-name'] !== name || m.params._meta['io.modelcontextprotocol/protocolVersion'] !== '2026-07-28') return r.writeHead(400).end()
      return s.calls.length === 2 ? q.socket.destroy() : text('fine')
    }
    if (name === 'get_balance') return text('120 credits')
    s.ids.push(given.request_id)
    return given.id === 'bad' ? text('remesh_model: no such model', true) : text(`remeshed ${given.id}`)
  })}/mcp`
  return s
}
