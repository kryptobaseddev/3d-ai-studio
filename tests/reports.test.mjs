// Reports about the app, the activity log and the folders an admin passes through: nothing private gets out, and each person sees only what is theirs. Needs a build of web/.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { text, tool } from './fakes/claude.mjs'
import { BEN, NEW, open } from './fakes/people.mjs'
import { box, stl } from './fakes/solids.mjs'
import { errors, talking } from './fakes/talk.mjs'
import { Asker, ROOT, cookies, engine, folder, group, until } from './kit.mjs'

const it = group('reports')
const PROBLEM = { kind: 'problem', title: 'The list stays empty', happened: 'Nothing shows.', expected: 'My prints show.' }, IDEA = { kind: 'idea', title: 'A bigger clock', want: 'See the time from afar.', why: 'It is small now.' }
const SECRETS = {
  'access code': '48213377', 'Meshy key': 'msy_Qk39vLx02TtPq', 'Claude key': 'sk-ant-api03-Zz81kLmQ', bearer: 'Bearer eyJhbGciOiJ9.e30.Qx7', cookie: 'session_token=Vb6hTq0pLw', serial: '01P00A3B1700982', address: '192.168.47.203', MAC: 'a4:cf:12:9e:07:5b',
  host: 'someones-nas.local', email: 'ada.byron@example.org', person: 'Ada Byron', 'home path': '/Users/adabyron/prints', model: 'gift for ben.stl', print: 'Bens birthday clip',
}
const HIDDEN = Object.values(SECRETS).join('; ')
/** What the page does with it, without the page. */
function page(code, given) {
  const r = spawnSync('node', ['--no-warnings', '--experimental-strip-types', '--input-type=module', '-e', `import * as m from ${JSON.stringify(join(ROOT, 'web/src/features/report/link.ts'))}; import { readFileSync } from 'node:fs'; const given = JSON.parse(readFileSync(0, 'utf8')); console.log(JSON.stringify(${code}))`], { input: JSON.stringify(given), encoding: 'utf8' })
  assert.equal(r.status, 0, r.stderr)
  return JSON.parse(r.stdout)
}

// ---- what an agent prepares
it('each person has their own', async (t) => {
  const h = await open(t), { me, no, as, home } = h, ben = await h.add(), mine = await h.agent(me), his = await h.agent(ben), on = (who, id, v = true) => who.code('/api/account/agent/allow', { id, what: 'reports', on: v })
  assert.match((await his('report_prepare', PROBLEM)).content[0].text, /only the person can allow this/)
  assert.deepEqual([await on(me, mine.id), await on(ben, his.id), await on(ben, mine.id, false)], [200, 200, 400]) // nobody flips someone else's
  const waiting = async (who) => (await who.ok('/api/report/prepared')).waiting, count = async () => (await waiting(ben)).length, r = JSON.parse((await his('report_prepare', { ...PROBLEM, steps: 'Open 192.168.47.9' })).content[0].text)
  assert.deepEqual(r.looks_private, [{ box: 'steps', looks: 'an IP address' }])
  assert(!JSON.stringify(r).includes('192.168') && r.next.includes('Nothing was sent'))
  assert.deepEqual(await waiting(me), [])
  const [w] = await waiting(ben)
  assert(r.waits_for_the_person_at.endsWith(`/report?prepared=${w.id}`) && w.agent === 'Laptop')
  for (const a of [mine, his]) for (const [p, body] of [['/api/report/prepared'], ['/api/report/delete', { id: w.id }], ['/api/account/agent/allow', { id: a.id, what: 'reports', on: true }]]) assert.equal((await no(p, body, { headers: { Authorization: `Bearer ${a.key}` } })).status, 401) // a key opens /mcp and nothing else
  assert.deepEqual((await me.ok('/api/report/delete', { id: w.id })).waiting, []) // an id from someone else does nothing
  assert.equal(await count(), 1)
  const files = () => readdirSync(home.tmp, { recursive: true }).filter((f) => f.endsWith('_reports.json')).map((f) => join(home.tmp, f)), [kept] = files()
  assert.equal(statSync(kept).mode & 0o777, 0o600)
  // without the right to have agents, or blocked, the key opens nothing. What waits stays theirs, and off can always be pressed
  const change = (o) => me.ok('/api/auth/people/change', { id: ben.id, ...o }), { extra } = await h.person(ben.id)
  await change({ extra: extra.filter((x) => x !== 'agents'), role: null })
  assert.deepEqual([await his('report_prepare', IDEA), await count(), await on(ben, his.id), await on(ben, his.id, false)], [401, 1, 400, 200])
  await change({ extra: ['agents'] })
  assert((await his('report_prepare', IDEA)).isError)
  assert.equal(await on(ben, his.id), 200)
  await change({ blocked: true })
  assert.equal(await his('report_prepare', IDEA), 401)
  await change({ blocked: false })
  const back = as(cookies(await no('/api/auth/sign-in/email', { ...BEN, password: NEW })))
  assert(!(await his('report_prepare', IDEA)).isError && (await waiting(back)).length === 2)
  // a removed key is gone, and a new one starts with everything off
  assert.deepEqual([await back.code('/api/account/agent/remove', { id: his.id }), await his('report_prepare', IDEA)], [200, 401])
  assert((await (await h.agent(back))('report_prepare', IDEA)).isError && (await waiting(back)).length === 2)
  writeFileSync(kept, '{') // a damaged file is no reason for the page to fail
  assert.deepEqual(await waiting(back), [])
  assert('version' in await back.ok('/api/report'))
  await me.ok('/api/auth/people/remove', { id: ben.id })
  assert.deepEqual(files(), [])
})

test('nothing stays that a person cannot see', async (t) => {
  const app = new Asker(t, folder(t)), clean = async (s) => (await app.say({ ask: 'prepared.clean', given: [s] })).said
  for (const c of [0x200b, 0x200d, 0x2060, 0xfeff, 0xad, 0x202e, 0x2066, 0x200f, 0, 0x1b, 0x7f, 0x3164, 0x2800, 0x34f, 0xfe0f, 0xe0041, 0xe0101, 0xe000]) {
    const hidden = String.fromCodePoint(c)
    assert.deepEqual([await clean(`a${hidden}b`), await clean(`a <${hidden}!-- x -->`)], ['ab', 'a < !-- x -->'], c.toString(16))
  }
  for (const space of ['\t', '\u00a0', '\u2003', '\u3000']) assert.equal(await clean(`a${space}b`), 'a b')
  for (const [was, is = was] of [
    ['a\r\nb\rc\u2028d', 'a\nb\nc\nd'], ['x <!-- y --> <b>z</b> <?p?> <https://example.com>', 'x < !-- y --> < b>z< /b> < ?p?> < https://example.com>'],
    [`top${'\n \t \n'.repeat(500)}far below${' '.repeat(5000)}far right`, `top\n\nfar below${' '.repeat(8)}far right`], [`top\n${'.\n - \n\n'.repeat(300)}far below`, 'top\n\nfar below'],
    ['one\n---\n...\ntwo'], ['It took < 5 minutes, 220 °C → 230 °C'], ['Straße 漢字 שלום 😀'], ['- one\n- two\n\n1 <= 2']]) assert.equal(await clean(was), is)
})

test("the page takes only the form's boxes, and says that an agent helped", () => {
  const bad = 'x&labels=bug&template=other.yml&title=y#z', given = { kind: 'problem', add: true, repo: 'https://example.com', v: { title: bad, happened: bad, expected: 'y', steps: '', version: 'FAKE', details: 'FAKE', labels: 'bug', template: 'other.yml' } }
  const [d, url] = page("[m.begin(given), m.link('https://github.com/someone/something', 'problem', m.boxes(m.begin(given))).url]", given)
  assert.deepEqual(d, { kind: 'problem', add: true, look: false, got: false, v: { title: bad, happened: `${bad}\n\nAn agent helped to write this.`, expected: 'y', steps: '' } })
  assert(url.startsWith('https://github.com/someone/something/issues/new?template=problem.yml&title=x%26labels') && !/FAKE|&labels|Helper/.test(url))
  const x = (n) => 'x'.repeat(n)
  assert.deepEqual(page("given.map((v) => m.long('problem', v))", [{ happened: x(1490) }, { happened: x(800), steps: x(800) }, { happened: 'x\n'.repeat(50) }, { happened: 'x', details: x(4000) }]), [false, true, true, false])
  const code = readFileSync(join(ROOT, 'web/src/features/report/index.tsx'), 'utf8')
  assert(code.split('window.open(').length === 2 && !code.includes('dangerouslySetInnerHTML') && !/href=\{(?!url\})/.test(code)) // GitHub opens in one place, and nothing is drawn as markup
})

// ---- the activity log, and what a report takes from it
it('nothing private is in the log or in a report', async (t) => {
  const home = folder(t), app = new Asker(t, home), codes = JSON.parse(readFileSync(join(ROOT, 'harness/studio3d/app/log.json')))
  for (const [name, model] of [[SECRETS.person, 'h3c'], ['Attic', 'a1']]) await app.ask('printer.save_printer', { name, model, host: '127.0.0.1', serial: SECRETS.serial, access_code: SECRETS['access code'], allow_start: true })
  for (const [service, key] of [['meshy', SECRETS['Meshy key']], ['claude', SECRETS['Claude key']]]) await app.ask('keys._keep', { service, key })
  await app.stop()
  const go = await engine(t, home, { ENGINE_LOG: '1', ENGINE_START: '1', STUDIO3D_VERSION_FILE: home.write('v.json', { revision: 'a'.repeat(40), version: '2026.12.82', source: SECRETS.host }) })
  const say = async (code, fields, who = 'nobody') => (await go('/private/log', { body: { code, fields }, headers: { 'X-Private': '1', 'X-Person': undefined, 'X-Home': who, 'X-May': '' } })).status
  for (const [code, c] of Object.entries(codes)) for (const s of [...Object.values(SECRETS), HIDDEN]) assert.equal(await say(code, Object.fromEntries([...Object.keys(c.fields ?? {}), 'message', 'at', 'home', 'printer'].map((k) => [k, s]))), 200)
  for (const error of ['KeyError', 'AdaByron', SECRETS['Meshy key']]) await say('notifications.unsent', { error })
  await say('server.web_error', { error: 'TypeError' })
  await say('chat.failed', { why: 'busy' }, 'otherfolder1')
  assert.equal((await go('/private/log', { body: {} })).status, 404) // a browser can't say it
  const log = async (home_, may, q = '') => (await go(`/api/log?kind=&part=&before=&limit=100${q}`, { headers: { 'X-Home': home_, 'X-May': may } })).json
  await until(async () => (await log('otherfolder1', '')).entries.some((e) => e.code === 'chat.failed'))
  await until(async () => (await log('main', 'admin,prints,chat')).entries.some((e) => e.code.startsWith('printer.')), 20).catch(() => {}) // its printers are out of reach
  const all = await log('main', 'admin,prints,chat')
  assert(all.entries.some((e) => e.code === 'server.web_error' && e.fields.error === 'TypeError') && all.entries.every((e) => e.fields.error !== 'AdaByron'))
  assert((await log('otherfolder1', '')).entries.every((e) => e.code.startsWith('chat.') || e.whose), JSON.stringify(await log('otherfolder1', '')))
  for (const q of ['kind=x', 'part=x', 'before=x', 'printer=x', 'limit=-1', 'printer=1%20or%201']) assert.equal((await go(`/api/log?${q}`)).status, 400, q)
  const d = { admin: (await go('/api/report', { headers: { 'X-Home': 'main', 'X-May': 'admin,prints,chat' } })).json, none: (await go('/api/report', { headers: { 'X-Home': 'newfolder123', 'X-May': '' } })).json }
  assert.equal(d.admin.version, '2026.12.82')
  assert.match(d.admin.where, /^(Docker|Without Docker), (x86-64|ARM64|another processor)$/)
  assert.match(d.admin.printer, /^(H3C|A1), not connected/)
  for (const line of d.admin.details.split('\n').slice(1)) assert.match(line, /^- [a-z]+\.[a-z_]+, \d+x, \d{4}-\d\d-\d\d \d\d:\d\d, 2026\.12\.82(, (H3C|A1|another printer))?(, [a-z_]+=[\w .-]+)*$/)
  assert.deepEqual([d.none.printer, d.none.details], ['', ''])
  const raw = Buffer.concat(readdirSync(home.config).filter((f) => f.startsWith('log.db')).map((f) => readFileSync(join(home.config, f)))), told = JSON.stringify([d, all.entries.map((e) => ({ ...e, printer: null }))])
  assert(raw.includes('server.web_error'))
  for (const [what, s] of Object.entries(SECRETS)) for (const w of new Set([s, ...s.split(' ').filter((x) => x.length > 4 && x !== 'Bearer')])) assert(!raw.includes(w) && !raw.includes(Buffer.from(w, 'utf16le')) && !told.includes(w), what)
})

it('a chat that fails is in the log', async (t) => {
  const { me, fake, key, chat } = await talking(t)
  fake.script = [[tool('t1', 'build_model', { name: 'x', script: 'def build():\n    return nope' })], [text('Sorry.')]]
  await me.say(await chat(), 'hi')
  await key('claude', 'sk-ant-wrong')
  assert(errors(await me.say(await chat(), 'hi', { run: 'r2' })).length)
  let got = {}
  await until(async () => { got = Object.fromEntries((await me.go('/api/log')).json.entries.map((e) => [e.code, e.fields])); return got['chat.failed'] })
  assert(got['chat.failed'].why === 'key refused' && 'chat.step' in got)
})

// ---- folders an admin passes through
test('models in a folder of the NAS are found and used, and nothing outside it', async (t) => {
  const home = folder(t), models = join(home.tmp, 'models'), cube = stl(box(10, 10, 10))
  for (const f of ['Hooks/wall hook.stl', 'cube.stl', '@eaDir/cube.stl', '.hidden.stl']) home.write(`models/${f}`, cube)
  home.write('models/notes.txt', 'x')
  symlinkSync(home.write('secret.stl', cube), join(models, 'link.stl'))
  mkdirSync(join(home.tmp, 'templates'))
  const go = await engine(t, home, { STUDIO3D_MODELS: models, STUDIO3D_TEMPLATES: join(home.tmp, 'templates'), STUDIO3D_MODELS_NAME: '/volume1/3d/models' }), admin = { headers: { 'X-May': 'admin,prints', 'X-Home': 'main' } }
  const list = async (q = '') => (await go(`/api/library?q=${encodeURIComponent(q)}`, admin)).json.files.map((f) => f.path).sort(), use = (path) => go('/api/library/use', { ...admin, body: { path } })
  assert.deepEqual([await list(), await list('hooks wall')], [['Hooks/wall hook.stl', 'cube.stl'], ['Hooks/wall hook.stl']])
  const { upload } = (await use('Hooks/wall hook.stl')).json
  assert(readdirSync(join(home.tmp, 'out'), { recursive: true }).some((f) => f.endsWith(upload)), upload)
  for (const bad of ['../secret.stl', 'link.stl', '/etc/passwd', 'notes.txt', '', null, 'gone.stl']) assert((await use(bad)).status >= 400, String(bad))
  const places = (await go('/api/storage', admin)).json.places
  assert(places.every((p) => p.ready) && places.find((p) => p.id === 'models').name === '/volume1/3d/models')
  // Docker without a chosen folder counts as not set up
  const other = folder(t), none = await engine(t, other, { STUDIO3D_MODELS: models, STUDIO3D_MODELS_NAME: '' }), empty = await engine(t, folder(t))
  for (const x of [none, empty]) assert.deepEqual((await x('/api/library', admin)).json, { connected: false, files: [], more: 0 })
  assert((await empty('/api/library/use', { ...admin, body: { path: 'cube.stl' } })).status >= 400 && existsSync(join(models, 'cube.stl')))
})

it.go()
