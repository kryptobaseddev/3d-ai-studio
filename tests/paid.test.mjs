// What costs money and what reaches into the person's own programs: Meshy and their Blender. Nothing of it happens without their yes, and nothing is paid twice.
import assert from 'node:assert/strict'
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { join } from 'node:path'
import { test } from 'node:test'
import { KEY, PHOTO, agents, start } from './fakes/meshy.mjs'
import { box, stl } from './fakes/solids.mjs'
import { Asker, engine, folder, rest, says } from './kit.mjs'

const close = (a, b, off) => assert(Math.abs(a - b) <= off, `${a}, not ${b}`)
/** A chat's tools, as the web server calls them. */
async function world(t, more = {}) {
  const home = folder(t), fake = await start(t)
  Object.assign(home.env, { STUDIO3D_MESHY_URL: fake.url, STUDIO3D_MESHY_EVERY: '0.05', ...more })
  const app = new Asker(t, home), w = { home, fake, app, go: await engine(t, home) }
  w.key = (key) => app.ask('keys._keep', { service: 'meshy', key })
  w.at = async (path, body, o = {}) => { const r = await w.go(`/api/maker/${path}`, { body, ...o, headers: o.private ? { 'X-Private': '1', 'X-Person': undefined } : o.headers }); return { status: r.status, body: r.body, get json() { return r.json } } }
  w.chat = async () => (await w.at('new', {})).json.chat
  w.raw = async (body, yes) => {
    const r = await w.at('tool', body, { private: true, on: (d) => { for (const l of String(d).split('\n')) if (l.includes('"type":"ask"') || l.includes('"type": "ask"')) yes?.(JSON.parse(l)) } })
    const all = r.body.toString().trim().split('\n').map((l) => JSON.parse(l)), last = all.at(-1)
    assert.equal(last.type, 'result')
    return { all, last, error: last.error, said: last.content.filter((b) => b.type === 'text').map((b) => b.text).join(' '), of: (k) => all.filter((e) => e.type === k) }
  }
  w.use = (chat, tool, inputs, yes) => w.raw({ chat, call: 't1', tool, inputs }, yes)
  w.answer = (e, yes, o) => w.at('answer', { ask: e.ask, yes }, o)
  w.photo = async () => (await w.at('attach', PHOTO, { headers: { 'X-File-Name': 'dog.jpg' } })).json.attachment
  return w
}

for (const yes of [true, false]) test(`Meshy spends only after a yes (${yes ? 'yes' : 'no'})`, async (t) => {
  const w = await world(t)
  await w.key(KEY)
  const attachment = await w.photo(), r = await w.use(await w.chat(), 'sculpt', { attachment, longest_mm: 80 }, async (e) => {
    assert(e.cost.includes('20 Meshy credits of the 100') && e.text.includes('photo is sent to Meshy'), JSON.stringify(e))
    await rest(500)
    assert.deepEqual(w.fake.orders, [])
    assert.equal((await w.answer(e, true, { private: true })).status, 404) // the conversation can't say yes for them
    assert.equal((await w.answer(e, yes)).status, 200)
  })
  const { total, chats } = (await w.go('/api/costs')).json
  assert.deepEqual([total.credits, total.credits_sure, chats.length], yes ? [15, 1, 1] : [null, null, 0]) // what Meshy says it took, not the 20 it should have
  if (!yes) return assert(!w.fake.orders.length && r.said.includes('said no'), r.said)
  const [[path, body], ...more] = w.fake.orders
  assert(!more.length && path.endsWith('/v2/image-to-3d') && body.should_texture === false && body.image_url.startsWith('data:image/jpeg;base64,'))
  const [c] = r.of('model')
  assert(c.ready, r.said)
  close(Math.max(...c.size_mm), 80, 3)
  assert.equal(c.size_mm[2], Math.max(...c.size_mm)) // standing up, not lying down
})

test('paid work a restart cut off is picked up, and never paid twice', async (t) => {
  const w = await world(t)
  await w.key(KEY)
  const chat = await w.chat()
  await w.use(chat, 'sculpt', { words: 'a dog', longest_mm: 80 }, (e) => w.answer(e, true))
  const [kept] = readdirSync(w.home.tmp, { recursive: true }).filter((p) => /\/calls\/[^/]+\.json$/.test(p))
  writeFileSync(join(w.home.tmp, kept), JSON.stringify({ tool: 'sculpt', at: 1 })) // as if the app stopped before it was done
  const again = (call) => w.raw({ chat, call, again: true }), r = await again('t1')
  assert(r.said.includes('already paid') && r.said.includes('charged twice') && w.fake.orders.length === 1, r.said)
  assert((await again('never-began')).said.includes('nothing was done'))
})

test('a picture is approved before it becomes a model', async (t) => {
  const w = await world(t)
  await w.key(KEY)
  const chat = await w.chat(), asked = [], say = (yes) => (e) => { asked.push(e); return w.answer(e, yes) }
  let r = await w.use(chat, 'make_picture', { words: 'a round owl' }, say(true))
  const [pic] = r.of('picture')
  assert(asked[0].cost.includes('4 Meshy credits of the 100') && asked[0].text.includes('round owl'))
  assert.equal((await w.go(pic.url)).body.subarray(0, 2).toString('hex'), 'ffd8')
  assert.deepEqual(r.last.content.map((b) => b.type), ['text', 'image'])
  assert(w.fake.orders[0][0] === '/openapi/v2/text-to-image' && w.fake.orders[0][1].prompt === 'a round owl')
  const start = JSON.parse(r.last.content[0].text).picture
  await w.use(chat, 'make_picture', { words: 'give it a hat', start }, say(true))
  assert(w.fake.orders[1][0].endsWith('/image-to-image') && w.fake.orders[1][1].reference_image_urls[0].startsWith('data:image/jpeg'))
  assert(asked[1].picture === pic.url && !asked[1].text.includes('photo is sent'))
  r = await w.use(chat, 'sculpt', { attachment: start, longest_mm: 60 }, say(false))
  assert(asked[2].picture === pic.url && asked[2].text.includes('Turn this picture') && asked[2].cost.includes('20 Meshy credits'))
  assert(r.error && w.fake.orders.length === 2)
  await w.key('')
  assert((await w.use(chat, 'make_picture', { words: 'x' })).said.includes("isn't connected"))
})

test('Stop withdraws the question', async (t) => {
  const w = await world(t)
  await w.key(KEY)
  const chat = await w.chat(), r = await w.use(chat, 'sculpt', { words: 'a cat', longest_mm: 80 }, () => w.at('stop', { chat }))
  assert(r.error && !w.fake.orders.length)
  assert.deepEqual((await w.at('asks')).json.asks, [])
  assert(!(await w.use(chat, 'look_up', { question: 'wall thickness' })).error) // the next message works
})

test('a yes covers one attempt at exactly that', async (t) => {
  const home = folder(t), app = new Asker(t, home), root = home.tmp, state = {}, of = {}, ids = []
  let seed = 5
  const any = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648 }, pick = (a) => a[Math.floor(any() * a.length)]
  for (let n = 0; n < 400; n++) {
    const what = pick(['a', 'b', 'c']), chat = pick(['c1', 'c2']), once = any() < 0.7
    if (any() < 0.5 || !ids.length) {
      const mine = ids.filter((i) => of[i] === chat + what), r = await app.ask('asks._claim', { root, chat, text: 'Spend “5”?', what, cost: pick([null, '5 credits']), once }), yes = mine.find((i) => state[i] === 'yes')
      if (yes) { assert(r.yes.id && state[r.yes.id] === 'yes' && mine.includes(r.yes.id)); if (once) state[r.yes.id] = 'used' } else {
        const waits = mine.find((i) => state[i] === 'waiting')
        assert.equal(r.new, !waits)
        if (waits) assert.equal(r.ask.id, waits)
        else { ids.push(r.ask.id); state[r.ask.id] = 'waiting'; of[r.ask.id] = chat + what }
      }
    } else {
      const aid = pick(ids), yes = any() < 0.5, only_waiting = any() < 0.8, r = await app.ask('asks.answer', { root, aid, yes, only_waiting }).catch((e) => e.message)
      if (only_waiting && state[aid] !== 'waiting') assert.equal(r, 'that question is no longer open')
      else assert.equal(r.state, state[aid] = yes ? 'yes' : 'no')
    }
    assert.deepEqual((await app.ask('asks.pending', { root })).map((a) => a.id), ids.filter((i) => state[i] === 'waiting'))
  }
})

test('keys are private, and connected is only said after asking', async (t) => {
  const w = await world(t), put = (key) => w.at('keys', { service: 'meshy', key }), check = async () => (await w.at('test', { service: 'meshy' })).json
  assert.deepEqual(await check(), { ok: false, text: 'No key yet' })
  assert.equal((await put('hello')).status, 400)
  const typo = await put('msy_typo')
  assert(typo.status === 400 && typo.json.error.includes("didn't accept"))
  const r = await put(KEY)
  assert(r.status === 200 && r.json.meshy.connected && !r.body.includes(KEY))
  assert.deepEqual(await check(), { ok: true, text: 'Connected, 100 credits left' })
  const kept = readdirSync(w.home.config, { recursive: true }).map((f) => join(w.home.config, f)).filter((f) => statSync(f).isFile() && readFileSync(f).includes(KEY))
  assert(kept.length && kept.every((f) => (statSync(f).mode & 0o777) === 0o600), kept.join())
  await w.key('msy_typo') // revoked since it was saved
  const now = await check()
  assert(!now.ok && now.text.includes("didn't accept") && !now.text.includes('msy_typo'))
  await w.app.ask('keys._keep', { service: 'claude', key: 'sk-ant-test-1' })
  assert.equal((await w.at('claude-key', undefined, { private: true })).json.key, 'sk-ant-test-1') // only for the web server
  for (const p of ['claude-key', 'tools']) assert((await w.at(p)).json.error)
  assert.equal((await w.at('keys', { service: 'claude', key: '' }, { private: true })).status, 404)
  for (const q of ['chat=../x&name=v1/model.stl', 'chat=none&name=v1/model.stl', 'attachment=../../x']) assert.equal((await w.at(`file?${q}`)).status, 400)
})

// ---- Meshy's own tools for agents
for (const stream of [true, false]) test(`Meshy's own tools (${stream ? 'events' : 'plain answers'})`, async (t) => {
  const s = await agents(t, { stream }), home = folder(t)
  Object.assign(home.env, { STUDIO3D_MESHY_MCP_URL: s.url, STUDIO3D_MESHY_URL: 'http://127.0.0.1:9' })
  const a = new Asker(t, home), key = (k) => a.ask('keys._keep', { service: 'meshy', key: k }), call = (tool, args = {}) => a.ask('extras.call', { service: 'meshy', tool, args })
  await key('msy_right')
  assert.deepEqual((await a.ask('extras.list_tools', { service: 'meshy' })).map((x) => [x.name, x.costs]), [['get_balance', null], ['remesh_model', '5 Meshy credits']])
  assert.deepEqual(await call('remesh_model', { id: 'héart 7' }), [{ type: 'text', text: 'remeshed héart 7' }])
  await assert.rejects(call('remesh_model', { id: 'bad' }), says('runtime', /remesh_model/))
  await assert.rejects(call('brand_new_paid_tool'), says('value', /./))
  assert(s.ids.length === 2 && s.ids.every((i) => i.length === 36) && s.ids[0] !== s.ids[1], 'each paid call has its own number, so a repeat is never charged')
  await key('msy_wrong') // a changed key needs a new connection
  await assert.rejects(call('get_balance'), (e) => /Meshy didn't answer/.test(e.message) && !e.message.includes('msy_wrong'))
})
for (const [tool, times] of [['get_balance', 2], ['remesh_model', 1]]) test(`a call that got no answer: ${tool} is sent ${times} times`, async (t) => {
  const s = await agents(t, { modern: true }), home = folder(t)
  home.env.STUDIO3D_MESHY_MCP_URL = s.url
  const a = new Asker(t, home), call = (name) => a.ask('extras.call', { service: 'meshy', tool: name, args: {} })
  await a.ask('keys._keep', { service: 'meshy', key: 'msy_right' })
  assert.equal((await call('get_balance'))[0].text, 'fine')
  if (times === 1) await assert.rejects(call(tool), says('runtime', /didn't answer/))
  else assert.equal((await call(tool))[0].text, 'fine')
  assert.equal(s.calls.length, 1 + times)
})
test("Meshy's paid tools ask first", async (t) => {
  const s = await agents(t), w = await world(t, { STUDIO3D_MESHY_MCP_URL: s.url }), asked = []
  await w.key('msy_right')
  const chat = await w.chat(), use = (tool, inputs = {}, yes = true) => w.use(chat, 'use_extra', { service: 'meshy', tool, inputs }, (e) => { asked.push(e); return w.answer(e, yes) })
  assert((await use('get_balance')).said.includes('120 credits') && !asked.length)
  assert((await use('remesh_model', { id: '1' }, false)).error && asked[0].cost === '5 Meshy credits' && !s.ids.length)
  assert((await use('remesh_model', { id: '1' })).said.includes('remeshed 1') && asked.length === 2)
  assert((await use('brand_new_paid_tool')).error && asked.length === 2)
  const [line, ...more] = (await w.go('/api/costs/entries')).json.entries
  assert.deepEqual([line.what, line.credits, line.sure, more.length], ['remesh_model', 5, 0, 0]) // this one doesn't say what it took
})

// ---- the person's own Blender
/** The add-on in it. `run` is what its scripts do here. */
async function blender(t) {
  const b = { seen: [] }, s = createServer((c) => {
    let all = ''
    c.on('error', () => {})
    c.on('data', (d) => {
      all += d
      let q
      try { q = JSON.parse(all) } catch { return }
      const [, what, given] = q.params.code.trimEnd().match(/\n(\w+)\(\*\*json\.loads\((".*")\)\)$/), args = JSON.parse(JSON.parse(given))
      b.seen.push([what, args])
      const to = args.code?.match(/^export (.*)$/)?.[1]
      if (to) writeFileSync(to, stl(box(20, 10, 5)))
      c.end(JSON.stringify({ status: 'success', result: { result: what === 'about' ? JSON.stringify({ blender: '5.1.0', file: null, unsaved: true }) : 'Code executed' } }))
    })
  })
  await new Promise((d) => s.listen(0, '127.0.0.1', d))
  t.after(() => s.close())
  return Object.assign(b, { env: { BLENDER_HOST: '127.0.0.1', BLENDER_PORT: String(s.address().port) } })
}
test('their Blender asks once, and what it makes comes in', async (t) => {
  const b = await blender(t), w = await world(t, b.env), asked = [], chat = await w.chat(), dir = join(w.home.tmp, 'out/_maker', chat)
  const use = (tool, inputs) => w.use(chat, tool, inputs, (e) => { asked.push(e); return w.answer(e, true) })
  assert((await use('extra_tools', { service: 'blender' })).error) // not switched on
  const on = await w.at('blender', { on: true })
  assert(on.status === 200 && on.json.blender.connected, on.body.toString())
  const names = async () => { const r = await use('extra_tools', { service: 'blender' }); return JSON.parse(r.last.content[0].text) }
  assert.deepEqual((await names()).tools.map((x) => x.name), ['execute_blender_code', 'look', 'get_scene_info', 'get_addon_status'])
  assert((await use('use_extra', { service: 'blender', tool: 'generate_3d', inputs: { prompt: 'x' } })).error && !asked.length)
  const run = { service: 'blender', tool: 'execute_blender_code', inputs: { code: `export ${join(dir, 'blender/part.stl')}` } }
  for (let i = 0; i < 2; i++) { const r = await use('use_extra', run); assert(!r.error, r.said) }
  assert(asked.length === 1 && b.seen.filter(([what]) => what === 'run').length === 2)
  const r = JSON.parse((await use('use_file', { file: 'part.stl' })).last.content[0].text)
  assert.deepEqual(r.check.size_mm.sort((a, c) => a - c), [5, 10, 20])
  assert((await names()).how.includes('current-model.stl') && statSync(join(dir, 'blender/current-model.stl')).size)
  assert((await use('use_file', { file: '../../../etc/passwd' })).error)
})
