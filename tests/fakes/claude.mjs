// A stand-in for Claude's streaming API. `script` holds the replies to give, in order; `seen` the requests it got.
import { createServer } from 'node:http'
import { setTimeout as rest } from 'node:timers/promises'

export const KEY = 'sk-ant-test-1'
export const tool = (id, name, input = {}) => ({ type: 'tool_use', id, name, input })
export const text = (t) => ({ type: 'text', text: t })
/** What a web search brings back: [address, title] pairs, or an error's name. */
export const pages = (...found) => [{ type: 'server_tool_use', id: 's1', name: 'web_search', input: { query: 'x' } },
  { type: 'web_search_tool_result', tool_use_id: 's1', content: typeof found[0] === 'string' ? { type: 'web_search_tool_result_error', error_code: found[0] }
    : found.map(([url, title]) => ({ type: 'web_search_result', url, title, encrypted_content: 'x', page_age: null })) }, text('done')]
export const opus = (v, day) => ({ type: 'model', id: `claude-opus-${v}`, display_name: `Claude Opus ${v.replaceAll('-', '.')}`, line: 'opus', lifecycle: 'active', created_at: `${day}T00:00:00Z` })

function events(blocks, model, n, slow) {
  const last = blocks.at(-1)
  const stop = typeof last === 'string' ? last : blocks.some((b) => b.type === 'tool_use') ? 'tool_use' : 'end_turn'
  if (typeof last === 'string') blocks = blocks.slice(0, -1)
  const ev = [['message_start', { message: { id: `msg_${n}`, type: 'message', role: 'assistant', model, content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: 1000, output_tokens: 1 } } }]]
  for (const [index, b] of [{ type: 'thinking', thinking: '', signature: '' }, ...blocks].entries()) {
    const start = { ...b }
    let parts
    if (b.type === 'tool_use') { start.input = {}; parts = [{ type: 'input_json_delta', partial_json: JSON.stringify(b.input) }] }
    else if (b.type === 'text') { start.text = ''; parts = (slow ? b.text.match(/\S+\s*/g) : [b.text]).map((t) => ({ type: 'text_delta', text: t })) }
    else parts = [{ type: 'signature_delta', signature: `sig-${n}` }]
    ev.push(['content_block_start', { index, content_block: start }], ...parts.map((delta) => ['content_block_delta', { index, delta }]), ['content_block_stop', { index }])
  }
  return [...ev, ['message_delta', { delta: { stop_reason: stop, stop_sequence: null }, usage: { output_tokens: 500 } }], ['message_stop', {}]]
}

/** `slow`: seconds between words. `refuse`: models it says no to. */
export async function start() {
  const f = { seen: [], script: [], slow: 0, hungUp: 0, refuse: new Set(), models: [opus('5-5', '2026-09-21'), opus('5-6', '2026-11-20'), { ...opus('9', '2027-01-01'), id: 'claude-sonnet-9', line: 'sonnet' }] }
  const server = createServer(async (q, a) => {
    const say = (status, d) => a.writeHead(status, { 'Content-Type': 'application/json' }).end(JSON.stringify(d))
    const ok = [q.headers['x-api-key'], (q.headers.authorization ?? '').replace(/^Bearer /, '')].includes(KEY)
    if (q.method === 'GET') return say(ok ? 200 : 401, ok ? { data: f.models } : { type: 'error' }) // /v1/models, the free check of a key
    const all = []
    for await (const d of q) all.push(d)
    const body = JSON.parse(Buffer.concat(all))
    f.seen.push([body, q.headers])
    if (!ok) return say(401, { type: 'error', error: { type: 'authentication_error', message: 'invalid x-api-key' } })
    if (f.refuse.has(body.model)) return say(400, { type: 'error', error: { type: 'invalid_request_error', message: 'thinking.type: unsupported' } })
    const blocks = f.script.shift()
    if (!blocks) return say(500, { type: 'error', error: { type: 'api_error', message: 'the script is over' } })
    if (!body.stream) return say(200, { id: 'msg_1', type: 'message', role: 'assistant', model: body.model, content: blocks, stop_reason: 'end_turn', stop_sequence: null, usage: { input_tokens: 1000, output_tokens: 5 } })
    a.writeHead(200, { 'Content-Type': 'text/event-stream' })
    for (const [type, d] of events(blocks, body.model, f.seen.length, f.slow)) {
      if (a.destroyed) { f.hungUp++; return }
      a.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...d })}\n\n`)
      if (f.slow && type === 'content_block_delta') await rest(f.slow * 1000)
    }
    a.end()
  })
  await new Promise((done) => server.listen(0, '127.0.0.1', done))
  f.url = `http://127.0.0.1:${server.address().port}`
  f.close = () => { server.close(); server.closeAllConnections() }
  return f
}
