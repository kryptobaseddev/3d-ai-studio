// Updating from inside the app, and backups: who may, what it waits for, and that it lets go when it fails. Needs a build of web/. The helper itself: updater.test.mjs.
import assert from 'node:assert/strict'
import { mkdirSync, readFileSync } from 'node:fs'
import { createServer as http } from 'node:http'
import { createServer } from 'node:net'
import { join } from 'node:path'
import { KEY, start } from './fakes/meshy.mjs'
import { open } from './fakes/people.mjs'
import { Asker, ROOT, folder, group, rest, until } from './kit.mjs'

const it = group('updates'), OLD = 'a'.repeat(40), NEW = 'b'.repeat(40), MINE = { revision: OLD, at: '2026-12-30T09:00:00Z' }

/** Where new versions are published. */
async function registry(t) {
  const labels = { 'org.opencontainers.image.revision': NEW, 'org.opencontainers.image.created': '2026-12-30T10:00:00.000Z', 'org.opencontainers.image.source': 'https://github.com/me/app', 'org.opencontainers.image.version': 'latest' }
  const s = http((q, r) => {
    if (q.url.endsWith('/blobs/cfg')) return r.writeHead(307, { Location: '/store' }).end()
    const said = { '/v2/me/app/manifests/edge': { config: { digest: 'cfg' } }, '/store': { config: { Labels: labels } } }[q.url]
    r.writeHead(said ? 200 : 404).end(JSON.stringify(said ?? {}))
  })
  await new Promise((d) => s.listen(0, '127.0.0.1', d))
  t.after(() => { s.closeAllConnections(); s.close() })
  return `localhost:${s.address().port}/me/app:edge`
}
/** In place of rust/updater, with its words. */
async function helper(t, tmp, { old = false } = {}) {
  const h = { now: { state: 'idle', percent: 0, why: null, last: null, ...(old ? {} : { copies: [], copied: null, restored: null }) }, heard: [], path: join(tmp, 'u.sock'), slow: false }
  const copied = () => { const at = Math.floor(Date.now() / 1000); h.now = { ...h.now, state: 'idle', copied: { ok: true, at, why: null }, copies: [{ name: `copy-${at}.tar.gz`, at, size: 1234 }] } }
  const s = createServer((c) => {
    let all = ''
    c.on('error', () => {})
    c.on('data', (d) => {
      all += d
      if (!all.includes('\n')) return
      const [word] = all.trim().split(' ')
      if (word !== 'status') h.heard.push(all.trim())
      if (word === 'fetch' && h.now.state !== 'copying') h.now = { ...h.now, state: 'fetching', percent: 40 }
      if (word === 'install') h.now = { ...h.now, state: 'installing' }
      if (h.now.state === 'copying' && !h.slow) copied()
      if (word === 'copy') h.now = { ...h.now, state: 'copying' }
      if (word === 'restore') h.now.state = 'restoring'
      c.end(`${JSON.stringify(h.now)}\n`)
    })
  })
  await new Promise((d) => s.listen(h.path, d))
  t.after(() => s.close())
  return h
}
async function app(t, o) {
  const home = folder(t), h = await helper(t, home.tmp, o), fake = await start(t), data = join(home.tmp, 'data')
  mkdirSync(data)
  const more = { STUDIO3D_VERSION_FILE: home.write('v.json', MINE), STUDIO3D_IMAGE: await registry(t), STUDIO3D_UPDATES: h.path, STUDIO3D_DATA: data, STUDIO3D_MESHY_URL: fake.url, STUDIO3D_MESHY_EVERY: '0.05' }
  const w = await open(t, { home, more })
  return { ...w, h, fake, home, see: () => w.me.ok('/api/updates') }
}

it('only admins at the page, and it waits for what must not be cut off', async (t) => {
  const { me, no, add, see, h, fake, home } = await app(t), ben = await add(undefined, { prints: true, chat: true })
  for (const [p, body] of [['', undefined], ['/changes', undefined], ['/check', {}], ['/install', {}], ['/cancel', {}]]) assert.deepEqual([await ben.code(`/api/updates${p}`, body), await no.code(`/api/updates${p}`, body)], [403, 401], p)
  assert.deepEqual(h.heard, [])
  const s = await me.ok('/api/updates/check', {})
  assert(s.new.revision === NEW && s.button && s.changes.startsWith('https://github.com/me/app/compare/aaaa'))
  assert.deepEqual(s.here, { ...MINE, version: null })

  // Meshy is taking an order just now: cut off there, the credits would be lost
  const keys = new Asker(t, home)
  await keys.ask('keys._keep', { service: 'meshy', key: KEY })
  let go
  fake.hold = new Promise((d) => { go = d })
  const agent = await h_agent(me, no)
  const order = agent('make_picture', { project: 'owl', words: 'an owl' })
  await until(() => fake.orders.length, 20)
  assert.equal((await me.ok('/api/updates/install', {})).state, 'downloading')
  await me.ok('/api/updates/install', {}) // pressed twice
  await until(() => h.heard.length)
  h.now = { ...h.now, state: 'ready' }
  await until(async () => (await see()).why === 'Meshy to take an order', 20, async () => JSON.stringify(await see()))
  assert((await see()).state === 'waiting' && h.heard.join() === 'fetch')
  await me.ok('/api/updates/cancel', {})
  await until(async () => (await see()).state === 'idle')
  assert((await see()).why === null && h.heard.join() === 'fetch')
  go()
  await order

  // and when it fails, it lets go
  await me.ok('/api/updates/install', {})
  await until(() => h.now.state === 'fetching')
  h.now = { ...h.now, state: 'ready' }
  await until(async () => (await see()).state === 'installing', 30)
  const r = await agent('make_picture', { project: 'cat', words: 'a cat' })
  assert(r.isError && /nothing was sent/.test(r.content[0].text) && fake.orders.length === 1, JSON.stringify(r)) // not while it goes in
  h.now = { ...h.now, state: 'idle', why: 'the backup failed' }
  await until(async () => (await see()).state === 'idle', 30)
  assert.deepEqual([h.heard, (await see()).why], [['fetch', 'fetch', 'install'], 'The backup failed.'])
  fake.hold = null
  assert(!(await agent('make_picture', { project: 'cat', words: 'a cat' })).isError) // things start again
})
/** An agent this person lets spend credits. */
async function h_agent(me, no) {
  const { id, key } = await me.ok('/api/account/agent', { name: 'Desk' })
  await me.ok('/api/account/agent/allow', { id, what: 'credits', on: true })
  return async (name, args) => (await no('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }, { headers: { Authorization: `Bearer ${key}` } })).json.result
}

it('backups: only admins, and with the same care as an update', async (t) => {
  const { me, no, add, h } = await app(t), ben = await add(undefined, { prints: true, chat: true }), see = () => me.ok('/api/backups')
  for (const [p, body] of [['', undefined], ['', { on: false }], ['/now', {}], ['/restore', { name: 'x' }], ['/cancel', {}]]) assert.deepEqual([await ben.code(`/api/backups${p}`, body), await no.code(`/api/backups${p}`, body)], [403, 401], p)
  assert.deepEqual(h.heard, [])
  let s = await me.ok('/api/backups', { hour: 4, keep: 14 })
  assert.deepEqual([s.on, s.hour, s.keep], [true, 4, 14])
  for (const bad of [{ hour: 24 }, { hour: '3' }, { keep: 1000 }]) assert.equal(await me.code('/api/backups', bad), 400)
  h.slow = true
  assert((await me.ok('/api/backups/now', {})).busy)
  h.slow = false
  await until(async () => { s = await see(); return s.last && !s.busy }, 20)
  assert(h.heard.join() === 'copy 14' && s.why === null)
  assert.equal(await me.code('/api/backups/restore', { name: '../state.json' }), 400)
  const [{ name }] = s.copies
  await me.ok('/api/backups/restore', { name })
  assert(h.heard.join() === 'copy 14' && (await see()).restoring.state === 'waiting') // the page is answered first
  await until(() => h.heard[1] === `restore ${name}`)
  assert.equal((await see()).restoring.state, 'installing')
  assert.equal((await me.ok('/api/updates')).state, 'idle')
})

it('an updater that cannot make backups yet shows nothing', async (t) => {
  const { me } = await app(t, { old: true })
  assert.equal((await me.ok('/api/backups')).copies, null)
  assert.notEqual(await me.code('/api/backups/now', {}), 200)
})

it('when a backup is due', async (t) => {
  const app = new Asker(t, folder(t)), usual = { on: true, hour: 3, keep: 7 }, at = (d, h) => `2026-12-${d}T0${h}:30:00`, due = async (now, last, w = usual) => (await app.say({ ask: 'backups.due', given: [now, w, last && new Date(last).getTime() / 1000] })).said
  const all = [await due(at(30, 3), at(29, 3)), await due(at(30, 3), at(30, 3)), await due(at(30, 2), at(29, 3)), await due('2026-12-30T15:30:00', at(29, 3)), await due(at(30, 1), 0), await due(at(30, 3), 0, { ...usual, on: false })]
  assert.deepEqual(all, [true, false, false, true, true, false]) // the fourth: the night was missed
})

it("the list of what's new has every line of CHANGELOG.md", async (t) => { // a line written another way would silently be left out
  const ours = (await new Asker(t, folder(t)).say({ ask: 'updates._ours', given: [] })).said, lines = readFileSync(join(ROOT, 'CHANGELOG.md'), 'utf8').split('\n'), at = ours.map((r) => r.at)
  assert.deepEqual(at, [...new Set(at)].sort().reverse())
  assert.equal(lines.filter((l) => l.startsWith('## ')).length, ours.length)
  assert.equal(lines.filter((l) => l.startsWith('- ')).length, ours.flatMap((r) => r.items).length)
})

it.go()
