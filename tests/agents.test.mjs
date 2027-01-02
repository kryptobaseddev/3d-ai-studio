// Agents from outside: with a key through the running app, and on this computer through `studio3d mcp`. Signing in: connect.test.mjs. Needs a build of web/.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { existsSync, readFileSync, readdirSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { open } from './fakes/people.mjs'
import { CODE, FakePrinter, SERIAL } from './fakes/printer.mjs'
import { Asker, folder, group, http, until } from './kit.mjs'
import { ROOT, programs } from './tapes.mjs'

const it = group('agents')
/** An agent of the first person. `data(name, args)` is its answer, `wrong(name, args)` what it was told instead. */
async function agent(t, o = {}) {
  const h = await open(t, o), { id, key } = await h.me.ok('/api/account/agent', { name: 'Laptop' })
  const rpc = async (method, params = {}, path = '/mcp') => (await h.no(path, { jsonrpc: '2.0', id: 1, method, params }, { headers: { Authorization: `Bearer ${key}` } })).json.result
  const call = (name, args = {}) => rpc('tools/call', { name, arguments: args })
  return {
    ...h, id, key, rpc, call,
    data: async (name, args) => { const r = await call(name, args); assert(!r.isError, r.content[0].text); return JSON.parse(r.content[0].text) },
    wrong: async (name, args) => { const r = await call(name, args); assert(r.isError, r.content[0].text); return r.content[0].text },
    names: async (path) => (await rpc('tools/list', {}, path)).tools.map((x) => x.name),
    allow: (what, on = true) => h.me.ok('/api/account/agent/allow', { id, what, on }),
    mine: async () => (await h.me.ok('/api/account')).agents.find((a) => a.id === id),
  }
}

it('an agent makes, sends, prepares and deletes', async (t) => {
  const a = await agent(t), { data, wrong } = a, hello = await a.rpc('initialize', { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'Codex', version: '1.0' } })
  assert(hello.serverInfo.title === 'Bambuly MCP' && hello.instructions.includes('overview'))
  assert((await a.rpc('resources/list')).resources.length)
  const made = await a.call('design_make', { tool: 'spacer', params: { outside: 30 }, name: 'foot' })
  assert.equal(made.content[1].type, 'image')
  assert((await data('build_model', { project: 'block', name: 'block', script: 'result = box(20, 20, 10)' })).file.endsWith('.stl'))
  const { send_to } = await data('file_send', { name: 'brought.stl' }), stl = await http(JSON.parse(made.content[0].text).links.stl), up = await http(send_to, { method: 'PUT', body: stl.body })
  assert.deepEqual(up.json, { file: 'brought.stl' })
  for (const what of [{ file: 'brought.stl' }, { project: 'block' }]) assert.equal((await data('print_prepare', { ...what, printer: 'a1', material: 'PLA' })).slice.sliced, false) // there is no slicer here
  assert.deepEqual((await data('prints_list', { search: 'brought' })).jobs.map((j) => j.job), ['brought'])
  await data('prints_delete', { jobs: ['brought'] })
  assert.match(await wrong('print_request', { job: 'block', printer: 'H3C' }), /no printer/)
  const ids = (await a.me.ok('/api/designs')).designs.map((d) => d.id)
  assert(['foot', 'block'].every((d) => ids.includes(d))) // the person sees what agents made
  assert.equal((await a.me('/api/designs/picture?id=block')).body.subarray(1, 4).toString(), 'PNG')
  const seen = await a.mine()
  assert(seen.today >= 8 && seen.last.tool === 'print_request' && !seen.last.ok, JSON.stringify(seen))
})

it('the daily list is short, and the rest can be found and used', async (t) => {
  const a = await agent(t), { data, wrong } = a, daily = await a.names(), all = await a.names('/mcp?tools=all')
  assert(daily.length < 40 && !daily.includes('prints_delete') && daily.every((n) => all.includes(n)) && all.length > daily.length)
  assert(new Set(all).size === all.length && all.every((n) => /^[a-z_]{3,40}$/.test(n)))
  assert(JSON.stringify((await data('find_tools')).tools).includes('prints_delete'))
  const { tools } = await data('find_tools', { words: 'spools_places' })
  assert(tools.length === 1 && tools[0].name === 'spools_places' && 'new' in tools[0].inputs)
  await data('use_tool', { name: 'spools_places', inputs: { new: 'Shelf' } })
  await wrong('use_tool', { name: 'use_tool', inputs: {} })
  await wrong('use_tool', { name: 'nothing' })
  await data('printers_list') // its own name works too
})

it('a hinge and a latch are tested before they are printed', async (t) => {
  const { data, wrong } = await agent(t), ask = (name, inputs) => data('use_tool', { name, inputs })
  const clip = (wall_mm, mouth_mm) => ask('joint_test', { joint: 'clip', pin_mm: 3, hole_mm: 3.3, wall_mm, mouth_mm, wide_mm: 16 }), [thin, thick] = [await clip(1.2, 2.8), await clip(2, 2.7)]
  assert(thin.verdict === 'good' && thick.verdict === 'fails' && thick.fixes.length && thick.notes.some((n) => n.includes('estimate')), JSON.stringify(thick))
  // a wall behind a lid that turns on its back edge
  const lid = (gap) => data('build_model', { project: `lid-${gap * 10}`, name: 'lid', script: `result = union(box(20, 20, 2).translate(0, 11, 1), box(20, 2, 20).translate(0, ${-1 - gap}, 11))` })
  const swing = (gap) => ask('swing_test', { project: `lid-${gap * 10}`, moving_at: [0, 10, 1], axis_at: [0, gap / 2 - 9.5, 1], axis_along: 'x', open_deg: 80 })
  await lid(0.5); await lid(3)
  assert.equal((await swing(0.5)).verdict, 'fails')
  assert.notEqual((await swing(3)).verdict, 'fails')
  assert.match(await wrong('use_tool', { name: 'joint_test', inputs: { joint: 'glue' } }), /joint/)
  assert.match(JSON.stringify(await ask('look_up', { question: 'hinge pins' })), /M3/)
})

it('mistakes are explained', async (t) => {
  const { data, wrong } = await agent(t)
  assert.match(await wrong('model_check', { model: 1 }), /takes file/)
  assert.match(await wrong('model_check'), /needs file/)
  assert.match(await wrong('print_prepare', { file: '/etc/passwd.stl', printer: 'a1', material: 'PLA' }), /not a path/)
  assert.match(await wrong('model_check', { file: 'none.stl' }), /file_send/)
  assert.deepEqual((await data('spools_save', { material: 'PETG', color: '#ffffff' })).added, [1])
  assert.equal((await data('spools_get', { spool: 1 })).material, 'PETG')
})

it('an agent starts a print only while a person allows it', async (t) => {
  const home = folder(t), fake = await FakePrinter.start(join(home.tmp, 'printer')), app = new Asker(t, home), file = join(home.config, 'bambu.json')
  t.after(() => fake.close())
  await app.ask('printer.save_printer', { name: 'Small', model: 'a1', host: '127.0.0.1', serial: SERIAL, access_code: CODE, allow_start: true })
  const change = (f) => { const c = JSON.parse(readFileSync(file)); f(c.printers.Small); writeFileSync(file, JSON.stringify(c)) }
  change((p) => { p.ports = fake.ports })
  home.write('out/clip/print.gcode.3mf', Buffer.from('sliced'.repeat(5000)))
  home.write('out/clip/plan.json', { job: 'clip', name: 'clip', printer: 'A1', material: 'PLA', files: {} })
  const a = await agent(t, { home }), ask = (more = { plate_is_ready: true }) => ({ job: 'clip', printer: 'Small', ...more }), waits = async () => assert.match((await a.data('print_request', ask())).status, /Waiting/)
  await waits() // off at first
  await a.allow('credits')
  await waits() // one switch is not the other
  await a.allow('prints')
  assert.match(await a.wrong('print_request', ask({})), /plate_is_ready/)
  const sent = () => Object.keys(fake.files).length
  assert.equal(sent(), 0)
  assert.equal((await a.data('print_request', ask())).started, 'clip')
  assert.equal(sent(), 1)
  assert.equal((await a.mine()).did.what, 'Started clip on Small')
  await a.allow('prints', false)
  await a.call('print_request', ask())
  assert.equal(sent(), 1)
  await a.allow('prints')
  change((p) => { p.allow_start = false }) // the printer's own switch still counts
  assert.match(await a.wrong('print_request', ask()), /off for this printer/)
  assert.equal(sent(), 1)
})

it('on this computer the same tools are there without a key', async (t) => {
  const home = folder(t), p = spawn(programs()[1], ['mcp'], { env: { ...home.env, STUDIO3D_APP_OUT: join(home.tmp, 'out') }, stdio: ['pipe', 'pipe', 'inherit'] }), lines = createInterface({ input: p.stdout })[Symbol.asyncIterator]()
  const over = new Promise((d) => p.on('exit', d))
  t.after(async () => { p.stdin.end(); await over })
  let n = 0
  const ask = async (method, params = {}) => { p.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: ++n, method, params })}\n`); const r = JSON.parse((await lines.next()).value); assert.equal(r.id, n); return r.result }
  const call = async (name, args) => { const r = await ask('tools/call', { name, arguments: args }); return r.isError ? r.content[0].text : JSON.parse(r.content[0].text) }
  await ask('initialize', { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'x', version: '1' } })
  p.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })}\n`)
  assert((await ask('tools/list')).tools.some((x) => x.name === 'print_prepare'))
  const file = (await call('build_model', { project: 'b', name: 'b', script: 'result = box(9, 9, 9)' })).links['model.stl']
  assert(existsSync(file))
  assert.equal((await call('model_check', { file })).print_ready, true)
  assert.match(await call('report_prepare', { kind: 'idea', title: 'x', want: 'y', why: 'z' }), /without a key/) // there is no switch for it here
})

it('every tool that is listed is written', () => {
  const walk = (d) => readdirSync(d, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? (e.name === 'target' ? [] : walk(join(d, e.name))) : e.name.endsWith('.rs') ? [readFileSync(join(d, e.name), 'utf8')] : [])
  const code = ['rust/app/src', 'rust/chat/src'].flatMap((d) => walk(join(ROOT, d))).join('\n')
  const { tools } = JSON.parse(readFileSync(join(ROOT, 'harness/studio3d/app/tools.json'), 'utf8'))
  assert.deepEqual(tools.map((t) => t.name).filter((n) => !code.includes(`"${n}"`)), [])
})

it.go()
