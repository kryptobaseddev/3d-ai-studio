// What the app knows and remembers (AKB), through the running app: what ships, newer knowledge without a new app, and what each person keeps. Needs a build of web/.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from 'node:test'
import { KEY, start, text, tool } from './fakes/claude.mjs'
import { open } from './fakes/people.mjs'
import { words } from './fakes/talk.mjs'
import { box, stl } from './fakes/solids.mjs'
import { unzip } from './fakes/zip.mjs'
import { Asker, ROOT, group } from './kit.mjs'
import { BAMBU } from './tapes.mjs'

const it = group('knowledge'), json = (p) => JSON.parse(readFileSync(p)), NAMES = ['rules', 'materials', 'pairs', 'guide', 'sources', 'lines', 'problems', 'care', 'printers', 'parts']
const SHIPPED = Object.fromEntries(NAMES.map((n) => [n, json(join(ROOT, 'docs/knowledge', `${n}.json`))])), NOW = json(join(ROOT, 'docs/knowledge/about.json')).news[0].version
const PETG = { name: 'SUNLU PETG, cooler', when: { filament: 'SUNLU PETG' }, set: { filament: { nozzle_temperature: 236 } }, why: 'It strung at 247 and not at 236.' }
const copy = (v) => JSON.parse(JSON.stringify(v))
function node(args, input, cwd) {
  const r = spawnSync('node', ['--no-warnings', ...args], { input, cwd, encoding: 'utf8', maxBuffer: 1 << 26 })
  assert.equal(r.status, 0, r.stderr)
  return r.stdout
}
const pack = (files, version, form = 2) => JSON.parse(node([join(ROOT, 'tests/fakes/pack.ts'), version, String(form)], JSON.stringify(files)))

/** One install. `h.published` is what the main branch has. */
async function install(t, more = {}) {
  const o = { published: null }, site = createServer((q, r) => { const b = Buffer.from(JSON.stringify(o.published)); r.writeHead(o.published ? 200 : 404, { 'Content-Length': b.length }).end(b) })
  await new Promise((d) => site.listen(0, '127.0.0.1', d))
  t.after(() => { site.closeAllConnections(); site.close() })
  const h = Object.assign(o, await open(t, { more: { STUDIO3D_KNOWLEDGE_URL: `http://127.0.0.1:${site.address().port}/pack.json`, STUDIO3D_KNOWLEDGE_WAIT: '3600000', ...more } }))
  const at = (...p) => join(h.home.config, ...p), file = () => json(at('knowledge/system.json'))
  return Object.assign(h, {
    at, file,
    look: () => h.me.ok('/api/knowledge', { check: true }),
    again: async (f) => { await h.s.stop(); await f?.(); await h.s.start() },
    db(f) { const d = new DatabaseSync(at('chats.db')); try { return f(d) } finally { d.close() } },
    /** Nothing of this is left anywhere in the databases. */
    gone: (said, which) => { for (const f of readdirSync(h.home.config)) if (which.test(f)) assert(!readFileSync(at(f)).includes(said), f) },
  })
}
const texts = async (who) => (await who.ok('/api/memory')).memories.map((m) => m.text), NOTHING = { memories: [], notes: [], settings: [] }

test('the pack is what the files say', () => { node(['knowledge.ts', '--check'], '', join(ROOT, 'web')) })

it('newer knowledge comes without a new app, and only when it is good', async (t) => {
  const h = await install(t), { me, look } = h
  let d = await me.ok('/api/knowledge')
  assert(d.version === NOW && d.auto && d.at)
  assert.deepEqual(h.file().files, SHIPPED)
  assert.match((await look()).problem, /still works/) // nobody answers
  const next = copy(SHIPPED)
  next.rules[0].say = 'Said better.'
  next.rules.pop()
  next.rules.splice(1, 0, { ...next.rules[0], id: 'same-again' }) // the same conditions under another name
  next.lines.find((x) => x.line === 'PETG' && x.brand === 'SUNLU').bed_c = [65, 75]
  h.published = pack(next, '2090.1.2')
  d = await look()
  assert.deepEqual([d.version, d.problem, d.say], ['2090.1.2', null, 'Made for a test.'])
  assert.deepEqual(h.file().files, next)
  const { makers } = (await me.ok('/api/know')).materials.find((m) => m.id === 'PETG')
  assert(makers.some((m) => m.brand === 'SUNLU' && String(m.bed_c) === '65,75'))
  // nothing of these is taken, and what was there goes on
  const changes = {
    'a script': (f) => { f.rules[0].set.process.post_process = 'rm -rf /' }, 'too hot': (f) => { f.lines[0].nozzle[0].c = [250, 340] }, 'the plate': (f) => { f.lines[0].bed_c = [60, 125] }, empty: (f) => { f.lines = [] },
    ...(existsSync(BAMBU) ? { nonsense: (f) => { f.rules[0].set.process = { wall_loops: '9000' } } } : {}),
  }
  const bad = Object.fromEntries(Object.entries(changes).map(([n, change]) => { const f = copy(next); change(f); return [n, pack(f, '2090.2.1')] })), good = pack(next, '2090.2.1')
  bad.altered = copy(good)
  bad.altered.entries[0].title = "Somebody else's"
  bad.unsealed = { ...good, digest: undefined }
  bad['for one person'] = copy(good)
  bad['for one person'].entries[0].space = 'user:x'
  for (const [name, p] of Object.entries(bad)) {
    h.published = p
    d = await look()
    assert(d.version === '2090.1.2' && d.problem.includes("didn't pass"), name)
  }
  for (const p of [pack(next, '2090.3.1', 3), pack(SHIPPED, '2090.1.1')]) { // for a later app, and an older one
    h.published = p
    assert.equal((await look()).version, '2090.1.2')
  }
  assert.deepEqual(h.file().files, next)
  h.published = null
  await h.again()
  d = await me.ok('/api/knowledge', { auto: false })
  assert(d.version === '2090.1.2' && !d.auto)
  assert.deepEqual(h.file().files.lines, next.lines)
})

it('a newer app brings its own, and a lost file comes back', async (t) => {
  const h = await install(t), at = h.at('knowledge/system.json'), petg = async () => (await h.me.ok('/api/know')).materials.find((m) => m.id === 'PETG'), was = await petg()
  rmSync(at)
  assert.deepEqual(await petg(), was) // straight from the app
  await h.again()
  await h.me.ok('/api/knowledge')
  assert.equal(h.file().version, NOW)
  for (const said of [JSON.stringify({ version: '2020.1.1', files: { rules: [], lines: [], materials: [] } }), '{half']) {
    writeFileSync(at, said)
    assert.deepEqual(await petg(), was)
  }
})

it('a person reads, corrects and deletes what is kept', async (t) => {
  const h = await install(t), { me } = h, keep = (b) => me.ok('/api/memory', b), no = async (b) => assert.equal(await me.code('/api/memory', b), 400)
  let d = await keep({ text: 'Likes navy tags' })
  assert.deepEqual(d.memories.map((m) => m.text), ['Likes navy tags'])
  const one = d.memories[0].id
  assert.equal((await keep({ id: one, text: 'Likes teal tags, version 2.0' })).memories[0].text, 'Likes teal tags, version 2.0')
  const [note] = (await keep({ title: 'Drying v2.1', text: 'Slot 6, 12 hours.\nThen print.' })).notes
  assert(note.title === 'Drying v2.1' && note.id > one)
  assert.equal((await keep({ id: note.id, title: 'Drying', text: 'Slot 6, 10 hours.' })).notes[0].text, 'Slot 6, 10 hours.')
  await no({ text: 'my password is x' })
  await no({ id: 999, text: 'nobody' })
  assert.deepEqual((await keep({ forget: one })).memories, [])
  await no({ forget: one })
  await h.again(() => h.gone('teal tags', /^(knowledge|chats)\.db/))
  d = await me.ok('/api/memory')
  assert.deepEqual([d.memories, d.notes.map((n) => n.title)], [[], ['Drying']])
  assert.deepEqual(await keep({ forget: 'all' }), NOTHING)
  assert.deepEqual(readdirSync(h.at('knowledge/people')), [])
})

it('going back a version and forward again', async (t) => {
  const h = await install(t), { me } = h, ids = []
  for (const s of ['Has a cat', 'Has a dog', 'Has a bird']) ids.push((await me.ok('/api/memory', { text: s })).memories.at(-1).id)
  const now = ['Has a big dog', 'Has a bird', 'Has a fish']
  await h.again(() => h.db((db) => { // an older app finds them, and changes them
    const all = db.prepare('select person, text from memories order by id').all()
    assert.deepEqual(all.map((r) => r.text), ['Has a cat', 'Has a dog', 'Has a bird'])
    db.prepare('delete from memories where id=?').run(ids[0])
    db.prepare("update memories set text='Has a big dog' where id=?").run(ids[1])
    db.prepare("insert into memories(person, text, at) values(?, 'Has a fish', 1)").run(all[0].person)
  }))
  assert.deepEqual(await texts(me), now)
  await h.again(() => { for (const f of readdirSync(h.home.config)) if (f.startsWith('knowledge.db')) rmSync(h.at(f)) }) // from before AKB: only the table is there
  assert.deepEqual(await texts(me), now)
})

it('people are apart, and gone when removed', async (t) => {
  const h = await install(t), { me, no } = h
  await me.ok('/api/memory', { text: 'The admin likes navy' })
  const ben = await h.add(undefined, { chat: true })
  assert.deepEqual(await ben.ok('/api/memory'), NOTHING)
  assert.deepEqual((await ben.ok('/api/memory', { text: 'Ben likes orange' })).memories.map((m) => m.text), ['Ben likes orange'])
  const { id } = (await me.ok('/api/memory')).memories[0]
  assert.deepEqual([await ben.code('/api/memory', { forget: id }), await ben.code('/api/memory', { id, text: 'changed' }), await ben.code('/api/knowledge'), await ben.code('/api/knowledge', { auto: false }), await no.code('/api/memory')], [400, 400, 403, 403, 401])
  assert.equal(await me.code('/api/knowledge/agent', { user: 'x', agent: 'x', do: 'list' }), 403) // the engine's door
  const kept = () => readdirSync(h.at('knowledge/people')).length
  assert.equal(kept(), 2)
  await me.ok('/api/auth/people/remove', { id: ben.id })
  assert.equal(kept(), 1)
  assert.equal(h.db((db) => db.prepare('select count(*) n from memories where person=?').get(ben.id).n), 0)
  await h.again(() => h.gone('likes orange', /^knowledge\.db/))
})

if (existsSync(BAMBU)) it('the agent learns a setting, and prints get it', async (t) => {
  const fake = await start()
  t.after(() => fake.close())
  const h = await install(t, { ANTHROPIC_BASE_URL: fake.url }), { me } = h, app = new Asker(t, h.home)
  await app.ask('keys._keep', { service: 'claude', key: KEY })
  fake.script = [[tool('a', 'keep_setting', PETG), tool('b', 'keep_setting', { ...PETG, set: { filament: { nozzle_temperature: 900 } } }), tool('c', 'keep_setting', { ...PETG, when: {} }),
    tool('d', 'keep_note', { title: 'Drying', text: 'Dry it in slot 6 for 12 hours.' })], [text('Kept.')], [tool('e', 'look_up', { question: 'how do I dry SUNLU PETG' })], [text('In slot 6.')]]
  const { chat } = await me.ok('/api/maker/new', {})
  const events = (r) => (assert.equal(r.status, 200), r.body.toString().split('\n').filter((l) => l.startsWith('data: {')).map((l) => JSON.parse(l.slice(6))))
  const say = async (content, runId) => { const parts = [{ type: 'text', content }]; return events(await me('/api/chat', { threadId: chat, runId, state: {}, tools: [], context: [], forwardedProps: {}, messages: [{ id: runId, role: 'user', content, parts }] }, { headers: { 'X-Run-Id': runId } })) }
  const results = (i) => fake.seen[i][0].messages.at(-1).content.filter((x) => x.type === 'tool_result')
  assert.equal(words(await say('235 was better', 'r1')), 'Kept.')
  const [a, b, c, d] = results(1)
  assert(JSON.stringify(a).includes('236') && !a.is_error && b.is_error && JSON.stringify(b).includes('must be from') && c.is_error && !d.is_error)
  await say('how do I dry it?', 'r2')
  for (const s of ['slot 6 for 12 hours', 'Their own knowledge', 'Dry filament']) assert(JSON.stringify(results(3)).includes(s), s)
  const [kept] = (await me.ok('/api/memory')).settings
  assert(kept.name === PETG.name && kept.says.includes('236'))
  const up = await me('/api/upload', stl(box(20, 20, 5)), { headers: { 'Content-Type': 'application/octet-stream', 'X-File-Name': 'b.stl' } })
  const hot = async (brand, changes) => {
    const made = await me.ok('/api/prepare', { upload: up.json.upload ?? up.json.file, printer: 'h3c', material: 'PETG', goal: 'everyday', brand, ...(changes ? { changes } : {}) })
    const files = unzip(readFileSync(join(h.home.tmp, 'out', made.job, 'bambu-settings.zip'))), one = Object.values(files).map((b) => { try { return JSON.parse(b) } catch { return {} } }).find((f) => f.nozzle_temperature)
    return [...new Set([one.nozzle_temperature].flat())].join()
  }
  assert.equal(await hot('SUNLU PETG'), '236')
  assert.notEqual(await hot('ELEGOO PETG'), '236')
  assert.equal(await hot('SUNLU PETG', { filament: { nozzle_temperature: 241 } }), '241') // what they pick for a print still wins
  h.published = pack(SHIPPED, '2090.1.1') // newer knowledge leaves it alone
  assert.equal((await h.look()).version, '2090.1.1')
  assert.equal(await hot('SUNLU PETG'), '236')
  assert.equal((await me.ok('/api/memory')).settings[0].id, kept.id)
  assert.deepEqual((await me.ok('/api/memory', { forget: kept.id })).settings, [])
  assert.notEqual(await hot('SUNLU PETG'), '236')
})

it('outside agents use it too', async (t) => {
  const h = await install(t), { me } = h, use = await h.agent(me), go = async (name, args) => { const r = await use(name, args); return [r.isError ?? false, r.content[0].text] }
  assert(!(await go('memory_keep', { text: 'Prints signs for a cafe' }))[0])
  assert(!(await go('memory_keep', { title: 'Sign sizes', text: 'Table signs are 80 by 50 mm, 3 mm thick.' }))[0])
  assert((await go('memory_read', { question: 'how big are the table signs' }))[1].includes('80 by 50'))
  const [err, said] = await go('memory_keep', { text: 'the password is hunter' })
  assert(err && said.includes('never remembered'))
  const { id: number } = JSON.parse((await go('memory_read'))[1]).memories[0]
  assert(!(await go('memory_forget', { number }))[0])
  const d = await me.ok('/api/memory')
  assert.deepEqual([d.memories, d.notes[0].title], [[], 'Sign sizes'])
})

it.go()
