// Several people in one app: what is theirs, what an admin gives them, and what stays shut. Needs a build of web/.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from 'node:test'
import { BEN, CAT, NEW, RIGHTS, has, open, send } from './fakes/people.mjs'
import { ME, ROOT, cookies, group } from './kit.mjs'
import { programs } from './tapes.mjs'

const it = group('people')
const KEPT = { upload: 'secret.stl', printer: 'a1', material: 'PLA', goal: 'everyday' }

it('sign-up is shut until an admin opens it', async (t) => {
  const { me, no, as, people } = await open(t), ann = { name: 'Ann', email: 'ann@example.com', password: 'long enough' }, up = '/api/auth/sign-up/email'
  assert.equal(await no.code(up, ann), 403)
  assert.equal(await no.code('/api/auth/people/signups', { on: true }), 401)
  await me.ok('/api/auth/people/signups', { on: true })
  let r = await no(up, { ...ann, role: 'admin', prints: true, home: 'main' }) // nobody can hand themselves a role or a right
  if (r.status !== 200) r = await no(up, ann)
  const her = as(cookies(r))
  assert.deepEqual([r.status, await her.code('/api/auth/people/list')], [200, 403])
  await her('/api/auth/update-user', { role: 'admin', credits: true, home: 'main' })
  const listed = await people()
  assert(listed.signups)
  assert.deepEqual(listed.people.map((p) => [p.name, p.first, p.role, p.may]), [['Ada', true, 'admin', ['admin', ...RIGHTS]], ['Ann', false, listed.start, ['share', 'agents']]])
  await me.ok('/api/auth/people/signups', { on: false })
  assert.equal(await no.code(up, { ...ann, email: 'eve@example.com' }), 403)
  for (const path of ['create-user', 'set-role', 'impersonate-user', 'remove-user', 'set-user-password', 'list-users']) assert.equal(await me.code(`/api/auth/admin/${path}`, {}), 404, path) // the plugin's own doors
})

it('a link works once and only whole', async (t) => {
  const { me, no } = await open(t), r = await me.ok('/api/auth/people/add', { ...BEN, ...has() }), enter = (code, password = NEW) => no.code('/api/auth/people/join', { code, password })
  assert.equal(await me.code('/api/auth/people/add', { ...BEN, ...has(), email: 'BEN@example.com' }), 400)
  assert(await no.code('/api/auth/sign-in/email', { ...BEN, password: '' }) >= 400)
  const { code } = await me.ok('/api/auth/people/link', { id: r.id })
  for (const bad of [r.code, code.slice(0, -1), `${code}x`, r.id, 'main.', 'main.x', `${r.id}.`]) assert.equal(await enter(bad), 400, bad) // a new link ends the old one
  assert.deepEqual([await enter(code, 'short'), await enter(code), await enter(code)], [400, 200, 400])
  assert.equal(await no.code('/api/auth/sign-in/email', { ...BEN, password: NEW }), 200)
})

it('everyone has their own things', async (t) => {
  const h = await open(t), { me } = h, ben = await h.add(), jobs = async (who, headers) => (await who('/api/jobs', undefined, { headers })).json.jobs.map((j) => j.job)
  assert.equal((await send(me, 'secret.stl')).status, 200)
  await me.ok('/api/prepare', KEPT)
  assert.deepEqual(await jobs(me), ['secret'])
  for (const forged of [{}, { 'X-Home': 'main' }, { 'X-May': 'admin' }]) assert.deepEqual(await jobs(ben, forged), [])
  assert.deepEqual([await ben.code('/files/secret/print.stl'), await me.code('/files/secret/print.stl'), await ben.code('/api/upload?name=secret.stl'), await ben.code('/api/jobs/delete', { jobs: ['secret'] })], [404, 200, 400, 400])
  assert.equal((await send(ben, 'secret.stl', '/api/upload', { 'X-Home': 'main' })).status, 200) // the same name is no clash
  await ben.ok('/api/prepare', KEPT)
  await ben.ok('/api/jobs/delete', { jobs: ['secret'] })
  assert.equal(await me.code('/files/secret/print.stl'), 200)
  // templates: everyone's are their own until they share them
  const seen = async (who) => Object.fromEntries((await who.ok('/api/tools')).tools.filter((x) => x.name.endsWith(' foot')).map((x) => [x.name, [x.from, x.creator]]))
  const { id: ada } = await me.ok('/api/templates/save', { tool: 'spacer', name: 'Ada foot', params: {} })
  await ben.ok('/api/templates/save', { tool: 'spacer', name: 'Ben foot', params: {} })
  assert.deepEqual([await seen(me), await seen(ben)], [{ 'Ada foot': ['mine', 'Ada'] }, { 'Ben foot': ['mine', 'Ben'] }])
  assert.deepEqual([await ben.code('/api/tools/make', { tool: ada, params: {} }), await ben.code(`/api/templates/share?ids=${ada}`), await ben.code('/api/shelf/share', { id: ada, on: true })], [400, 400, 400])
  await me.ok('/api/shelf/share', { id: ada, on: true })
  assert.deepEqual(await seen(ben), { 'Ada foot': ['shared', 'Ada'], 'Ben foot': ['mine', 'Ben'] })
  for (const path of ['templates/delete', 'shelf/delete', 'shelf/share']) assert([400, 403].includes(await ben.code(`/api/${path}`, { id: ada, on: false })), path)
  await ben.ok('/api/templates/mark', { id: ada, hide: true })
  assert(!(await me.ok('/api/tools')).tools.find((x) => x.id === ada).hide)
  await ben.ok('/api/tools/make', { tool: ada, params: {} })
})

it('models are shared by choice and outlive an account', async (t) => {
  const h = await open(t), { me } = h, ben = await h.add(), names = async (who) => (await who.ok('/api/shelf')).models.map((m) => [m.name, m.mine, m.creator])
  const r = await send(ben, 'Hook.stl', '/api/shelf/add', { 'X-User': 'someone', 'X-Name': 'Mallory' }), { id } = r.json.added[0]
  assert.deepEqual([await names(ben), await names(me)], [[['Hook', true, 'Ben']], []]) // an admin doesn't see it either
  for (const path of ['file', 'picture']) assert.equal(await me.code(`/api/shelf/${path}?id=${id}`), 404)
  assert.deepEqual([await ben.code('/api/shelf/folder'), await ben.code('/api/shelf/folder', { place: 'models', path: 'x.stl' })], [403, 403])
  await ben.ok('/api/shelf/share', { id, on: true })
  assert.deepEqual(await names(me), [['Hook', false, 'Ben']])
  await me.ok('/api/auth/people/remove', { id: ben.id })
  assert.deepEqual(await names(me), [['Hook', true, 'Ben']])
})

it('rights are given and taken back', async (t) => {
  const h = await open(t), { me } = h, ben = await h.add(), change = (may) => me.ok('/api/auth/people/change', { id: ben.id, ...has(may) })
  const prints = ['/api/print/request', '/api/printer/control', '/api/spools/add', '/api/print-settings/save'], admin = ['/api/printer/save', '/api/maker/keys', '/api/open', '/api/printer/%73ave']
  for (const p of [...prints, ...admin, '/api/chat']) assert.equal(await ben.code(p, {}), 403, p)
  for (const p of ['/api/printer/report?name=x', '/api/printer/camera.mjpg?name=x']) assert.equal(await ben.code(p), 403, p)
  await change({ prints: true, filament: true, settings: true })
  for (const p of prints) assert.equal(await ben.code(p, {}), 400, p) // let in, then told what is missing
  for (const p of admin) assert.equal(await ben.code(p, {}), 403, p)
  for (const p of ['list', 'add', 'change', 'link', 'remove', 'signups', 'start', 'role', 'role-remove', 'sign-out']) assert.equal(await ben.code(`/api/auth/people/${p}`, p === 'list' ? undefined : { id: ben.id, ...has({ admin: true }), on: true, may: [], ...BEN }), 403, p)
  await change()
  assert.equal(await ben.code('/api/print/request', {}), 403)
})

it('an agent can do no more than its person', async (t) => {
  const h = await open(t), { me, no } = h, ben = await h.add(), mine = await h.agent(me), his = await h.agent(ben)
  assert.deepEqual((await ben.ok('/api/account')).agents.map((a) => a.id), [his.id])
  for (const path of ['allow', 'remove']) assert.equal(await ben.code(`/api/account/agent/${path}`, { id: mine.id, what: 'prints', on: true }), 400)
  await ben.ok('/api/account/agent/allow', { id: his.id, what: 'prints', on: true })
  const r = await his('use_tool', { name: 'print_request', inputs: { job: 'x', printer: 'y' } })
  assert(r.isError && r.content[0].text.includes('admin'))
  assert(!(await his('design_make', { tool: 'spacer', params: {}, name: 'foot' })).isError)
  const designs = async (use) => (await use('use_tool', { name: 'designs_list', inputs: {} })).content[0].text.includes('foot')
  assert.deepEqual([await designs(his), await designs(mine)], [true, false])
  await me.ok('/api/auth/people/change', { id: ben.id, blocked: true })
  assert.deepEqual([await his('overview'), await ben.code('/api/jobs'), await no.code('/api/auth/sign-in/email', { ...BEN, password: NEW })], [401, 401, 403])
  await me.ok('/api/auth/people/change', { id: ben.id, blocked: false })
  assert.deepEqual([(await his('overview')).isError, (await mine('overview')).isError], [false, false])
})

it('removing someone takes only their things', async (t) => {
  const h = await open(t), { me, home } = h, ben = await h.add(), his = await h.agent(ben), all = join(home.tmp, 'out/_people')
  await his('design_make', { tool: 'spacer', params: {}, name: 'foot' })
  assert(statSync(join(all, ben.id)).isDirectory())
  const myself = (await h.people()).people.find((p) => p.first).id, block = { blocked: true }
  for (const [what, body] of [['remove', {}], ['change', has()], ['change', block]]) assert.equal(await me.code(`/api/auth/people/${what}`, { id: myself, ...body }), 400, what)
  await me.ok('/api/auth/people/change', { id: ben.id, ...has({ admin: true }) }) // another admin can't take over or throw out the first one
  for (const [what, body] of [['remove', {}], ['change', has()], ['change', block], ['link', {}]]) assert([400, 403].includes(await ben.code(`/api/auth/people/${what}`, { id: myself, ...body })), what)
  const cat = await h.add(CAT, {}, ben)
  await cat.ok('/api/tools/make', { tool: 'spacer', params: {} })
  await ben.ok('/api/auth/people/remove', { id: cat.id })
  assert(existsSync(join(all, ben.id)) && !existsSync(join(all, cat.id)))
  await me.ok('/api/auth/people/remove', { id: ben.id })
  assert.deepEqual([readdirSync(all), await his('overview'), await ben.code('/api/jobs'), await me.code('/api/jobs')], [[], 401, 401, 200])
  assert(existsSync(join(home.tmp, 'out/_uploads')))
})

it('an update keeps the account and makes it the admin', async (t) => {
  const old = await open(t), { home } = old
  await old.me.ok('/api/templates/save', { tool: 'spacer', name: 'Old foot', params: {} })
  const { key } = await old.me.ok('/api/account/agent', { name: 'Old' })
  await old.s.stop()
  const db = new DatabaseSync(join(home.config, 'accounts.db')) // as an app from before there were several people left it
  for (const q of ['drop index user_home', 'drop table app_settings', 'drop table app_roles', ...['home', 'prints', 'chat', 'credits', 'role', 'banned', 'banReason', 'banExpires'].map((c) => `alter table "user" drop column "${c}"`), 'alter table session drop column "impersonatedBy"']) db.exec(q)
  db.close()
  const kept = home.read('cfg/studio3d/app-auth.json')
  delete kept.agents[0].home
  home.write('cfg/studio3d/app-auth.json', kept)
  const { no, as, s } = await open(t, { home, join: false }), me = as(old.me.cookie), [who, ...others] = (await me.ok('/api/auth/people/list')).people // still signed in
  assert(who.first && who.role === 'admin' && !others.length)
  assert((await me.ok('/api/tools')).tools.some((x) => x.name === 'Old foot' && x.mine))
  assert.equal(await no.code('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/list' }, { headers: { Authorization: `Bearer ${key}` } }), 200)
  assert.equal(await no.code('/api/auth/sign-up/email', { ...BEN, password: 'long enough' }), 403)
  const r = spawnSync(programs()[1], ['app', 'password'], { env: s.env, encoding: 'utf8' }), code = JSON.parse(r.stdout).open.split('#join=')[1], password = 'a new password'
  const enter = (c) => no.code('/api/auth/people/join', { code: c, password })
  assert.deepEqual([await enter('main.wrong'), await enter(code), await enter(code)], [400, 200, 400])
  assert.deepEqual([await me.code('/api/jobs'), await no.code('/api/auth/sign-in/email', { ...ME, password })], [401, 200]) // everywhere else is signed out
})

it("the admin's address can be set", async (t) => {
  const { no } = await open(t, { join: false, more: { STUDIO3D_ADMIN: 'Boss@example.com' } })
  assert.deepEqual([await no.code('/api/auth/sign-up/email', ME), await no.code('/api/auth/sign-up/email', { ...ME, email: 'boss@example.com' })], [403, 200])
})

it('strangers cannot claim a new app', async (t) => {
  const { no } = await open(t, { join: false }), up = (h, from = {}) => h('/api/auth/sign-up/email', ME, { headers: from })
  for (const from of [{ 'X-Forwarded-For': '203.0.113.9' }, { 'X-Forwarded-For': '192.168.1.5, 203.0.113.9' }, { 'X-Real-IP': '2001:db8::1' }, { 'X-Forwarded-For': 'nonsense' }]) {
    const r = await up(no, from)
    assert(r.status === 403 && r.body.includes('from the internet'), JSON.stringify(from))
  }
  assert.equal((await up(no, { 'X-Forwarded-For': '192.168.1.5, 100.100.1.2' })).status, 200)
  const other = await open(t, { join: false, more: { STUDIO3D_ADMIN: ME.email } })
  assert.equal((await up(other.no, { 'X-Forwarded-For': '203.0.113.9' })).status, 200)
})

it("nobody becomes admin by signing up with the admin's address", async (t) => {
  const first = await open(t)
  await first.me.ok('/api/auth/people/signups', { on: true })
  await first.s.stop()
  const { no } = await open(t, { home: first.home, join: false, more: { STUDIO3D_ADMIN: 'boss@example.com' } })
  assert.deepEqual([await no.code('/api/auth/sign-up/email', { ...ME, email: 'BOSS@example.com' }), await no.code('/api/auth/sign-up/email', { ...ME, email: 'someone@example.com' })], [403, 200])
})

const OPEN = `designs/use account/agent/allow account/agent/check account/agent/remove account/agent/rename add/look add/done add/open fins/place fins/try find/add find/fetch find/link find/temp/clear find/use job/edit jobs/delete jobs/hide
  library/use prints/tune plates/start plates/paint plates/save plates/change plates/upload plates/ready plates/delete prints/sliced
  maker/* prepare report/delete report/look shelf/add shelf/copy shelf/delete shelf/edit shelf/keep shelf/mark shelf/share shelf/use print-settings print-settings/check print/refuse templates/bring templates/delete templates/edit templates/mark templates/save
  tools/make tools/piece tools/upload upload v1/tools/*`.split(/\s+/)

/** Adding a route? Put it in RULES in web/src/server/rights.ts, or above if anyone signed in may use it. */
it('every changing route is open on purpose', () => {
  const rules = [...readFileSync(join(ROOT, 'web/src/server/rights.ts'), 'utf8').matchAll(/\["(\S+)", "(\/api\/[^"]+)", (?:"|null)/g)].map((m) => m[2])
const src = join(ROOT, 'rust/app/src/features'), routes = readdirSync(src).flatMap((f) => [...readFileSync(join(src, f), 'utf8').matchAll(/"([A-Z]+ \/api\/[^"]+)"/g)].map((m) => m[1]))
  assert(routes.length > 60 && rules.length > 20)
  const fits = (p) => (x) => x === p || (x.endsWith('*') && p.startsWith(x.slice(0, -1)))
  assert.deepEqual(routes.map((r) => r.split(' ')).filter(([m, p]) => m !== 'GET' && p.startsWith('/api/') && !OPEN.some(fits(p.slice(5))) && !rules.some(fits(p))), [])
})

it('a role decides for everyone who has it', async (t) => {
  const h = await open(t), { me, no, as } = h, listed = await h.people(), roles = Object.fromEntries(listed.roles.map((r) => [r.name, r])), role = (b) => me.code('/api/auth/people/role', b)
  assert.deepEqual(Object.fromEntries(listed.roles.map((r) => [r.name, r.may])), { Maker: RIGHTS.filter((r) => r !== 'credits'), Designer: ['share', 'agents'], Guest: [] })
  assert.equal(listed.start, roles.Designer.id)
  const kid = await me.ok('/api/auth/people/role', { name: 'Kid', may: ['prints'] }), ben = await h.add(), change = (b) => me.ok('/api/auth/people/change', { id: ben.id, ...b })
  await change({ role: kid.id, extra: ['prints', 'chat'] })
  const p = await h.person(ben.id)
  assert.deepEqual([p.role, p.extra, p.may], [kid.id, ['chat'], ['prints', 'chat']]) // what the role has is no extra
  const codes = async (...paths) => { const out = []; for (const x of paths) out.push(await ben.code(`/api/${x}`, {})); return out }
  assert.deepEqual(await codes('printer/control', 'printer/filament', 'spools/add', 'print-settings/save'), [400, 403, 403, 403])
  await me.ok('/api/auth/people/role', { id: kid.id, name: 'Kid', may: ['filament'] }) // changes what they may do from the next click on
  assert.deepEqual(await codes('printer/control', 'printer/filament'), [403, 400])
  assert.deepEqual((await h.person(ben.id)).may, ['filament', 'chat'])
  for (const id of [kid.id, listed.start]) assert.equal(await me.code('/api/auth/people/role-remove', { id }), 400) // in use, or for new people
  for (const bad of [{ name: 'kid', may: [] }, { name: 'Admin', may: [] }, { name: '', may: [] }, { name: 'X', may: ['admin'] }, { id: 'nope', name: 'X', may: [] }]) assert([400, 404].includes(await role(bad)), JSON.stringify(bad))
  for (const bad of ['user', 'can:chat', 'admin,user', 'nope', 'constructor', '__proto__', `${kid.id},admin`]) assert.equal(await me.code('/api/auth/people/change', { id: ben.id, role: bad }), 400, bad)
  await change({ role: null, extra: [] })
  await me.ok('/api/auth/people/role-remove', { id: kid.id })
  assert.deepEqual((await h.person(ben.id)).may, [])
  await me.ok('/api/auth/people/start', { role: roles.Guest.id })
  await me.ok('/api/auth/people/signups', { on: true })
  const ann = as(cookies(await no('/api/auth/sign-up/email', { name: 'Ann', email: 'ann@example.com', password: 'long enough' })))
  assert.equal(await ann.code('/api/account/agent', { name: 'x' }), 403)
})

it('sharing and agents can be held back', async (t) => {
  const h = await open(t), { me } = h, ben = await h.add(), { id } = await ben.ok('/api/templates/save', { tool: 'spacer', name: 'Foot', params: {} })
  await ben.ok('/api/shelf/share', { id, on: true })
  const his = await h.agent(ben)
  assert.equal((await his('overview')).isError, false)
  await me.ok('/api/auth/people/change', { id: ben.id, extra: [] })
  assert.deepEqual([await his('overview'), await ben.code('/api/account/agent', { name: 'x' })], [401, 403])
  await ben.ok('/api/shelf/share', { id, on: false }) // taking back is always theirs
  assert([400, 403].includes(await ben.code('/api/shelf/share', { id, on: true })))
  await me.ok('/api/auth/people/change', { id: ben.id, extra: ['agents'] })
  assert.equal((await his('overview')).isError, false)
})

it('an admin sees and ends sign-ins', async (t) => {
  const h = await open(t), { me, no, as } = h, ben = await h.add(), again = as(cookies(await no('/api/auth/sign-in/email', { ...BEN, password: NEW })))
  const logins = (id) => me.ok(`/api/auth/people/logins?id=${id}`), end = (b) => me.ok('/api/auth/people/sign-out', b), got = await logins(ben.id)
  assert(got.length === 2)
  assert.deepEqual(Object.keys(got[0]).sort(), ['id', 'made', 'on', 'seen'])
  assert.equal(await ben.code(`/api/auth/people/logins?id=${ben.id}`), 403)
  await end({ id: ben.id, login: got[0].id })
  assert.deepEqual([await ben.code('/api/jobs'), await again.code('/api/jobs')].sort(), [200, 401])
  const mine = (await h.people()).people.find((p) => p.first).id
  await end({ id: ben.id, login: (await logins(mine))[0].id })
  assert.equal(await me.code('/api/jobs'), 200) // someone else's login under this name does nothing
  await end({ id: ben.id })
  assert.deepEqual(await logins(ben.id), [])
  const cat = await h.add(CAT, { admin: true })
  assert.equal(await cat.code('/api/auth/people/sign-out', { id: mine }), 403)
})

it('the update and going back keep what people may do', async (t) => {
  const first = await open(t), { home } = first, ben = await first.add(), cat = await first.add(CAT)
  const columns = (...change) => {
    const db = new DatabaseSync(join(home.config, 'accounts.db'))
    for (const q of change) db.exec(q)
    const out = Object.fromEntries(db.prepare('select name, prints, chat, credits from "user"').all().map((r) => [r.name, [r.prints, r.chat, r.credits]]))
    db.close()
    return out
  }
  const later = async () => { const h = await open(t, { home, join: false }); h.me = h.as(first.me.cookie); return h }
  await first.s.stop()
  columns('drop table app_roles', "delete from app_settings where name = 'start'", `update "user" set role = 'user', prints = 0, chat = 0, credits = 0 where role != 'admin'`, `update "user" set prints = 1, chat = 1 where name = 'Ben'`) // as the version before left them
  let h = await later()
  const listed = await h.people(), named = Object.fromEntries(listed.roles.map((r) => [r.id, r.name]))
  assert.deepEqual(listed.people.map((p) => [p.name, named[p.role] ?? p.role, p.extra]), [['Ada', 'admin', []], ['Ben', 'Maker', []], ['Cat', 'Designer', []]])
  await h.me.ok('/api/auth/people/change', { id: cat.id, role: null, extra: ['filament', 'credits'] })
  await h.s.stop()
  const now = columns()
  assert.deepEqual([now.Ben, now.Cat], [[1, 1, 0], [0, 0, 1]]) // what an older version reads
  columns(`update "user" set chat = 0 where name = 'Ben'`) // there, an admin takes Claude from Ben
  h = await later()
  assert.deepEqual([(await h.person(ben.id)).may, (await h.person(cat.id)).may], [['prints', 'filament', 'settings', 'share', 'agents'], ['filament', 'credits']])
})

it('everyone sees their own costs, and an admin the sums', async (t) => {
  const h = await open(t), { me } = h, ben = await h.add(), { id } = ben
  const db = new DatabaseSync(join(h.home.config, 'costs.db'))
  await ben.ok('/api/costs') // makes the table
  const add = db.prepare("insert into costs(at, home, service, what, chat, about, ref, usd, credits) values(?,?,?,?,?,?,?,?,?)")
  add.run(1000, id, 'claude', 'chat', 'c1', 'a secret', 'r1', 0.5, 0)
  add.run(2000, 'main', 'meshy', 'shape', 'c2', 'a dog', 'r2', 0, 20)
  db.close()
  const sums = async (who, q = '') => { const { total } = await who.ok(`/api/costs${q}`); return [total.usd, total.credits] }
  assert.deepEqual([await sums(ben), await sums(me), await sums(me, '?who=all'), await sums(me, '?who=all&from=1500')], [[0.5, 0], [0, 20], [0.5, 20], [0, 20]])
  assert.deepEqual([await ben.code('/api/costs?who=all'), await ben.code('/api/costs/entries?who=all'), await ben.code('/api/costs?from=x')], [400, 400, 400])
  const all = (await me.ok('/api/costs/entries?who=all')).entries
  assert.deepEqual(all.map((e) => [e.home, e.about]), [['main', 'a dog'], [id, null]]) // what it was about is theirs
  const agent = await h.agent(ben), got = JSON.parse((await agent('costs_get', { project: 'c1' })).content[0].text)
  assert.deepEqual([got.total.usd, got.entries[0].about], [0.5, 'a secret'])
  assert.equal((await agent('costs_get', { month: 'May' })).isError, true)
  await me.ok('/api/auth/people/remove', { id })
  assert.deepEqual([await sums(me, '?who=all'), (await me.ok('/api/costs?who=all')).people.map((p) => p.home)], [[0.5, 20], ['', 'main']])
})

it.go()
