// What is really sent to a phone, to whom, and when it is left alone. What counts as news is in the tapes. Needs a build of web/.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from 'node:test'
import { text } from './fakes/claude.mjs'
import { BEN, CAT, has, open } from './fakes/people.mjs'
import { talking } from './fakes/talk.mjs'
import { Asker, ME, ROOT, code, cookies, folder, rest, until, group } from './kit.mjs'

const it = group('phones'), ANN = { name: 'Ann', email: 'ann@example.com' }, plain = (v) => JSON.parse(JSON.stringify(v))
// the example in RFC 8291, appendix A
const PHONE = { p256dh: 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4', private: 'q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94', auth: 'BTBZMqHH6r4Tts7J_aSIgg' }
const EXAMPLE = 'DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN'
const device = (name) => ({ endpoint: `https://web.push.apple.com/${name}`, p256dh: PHONE.p256dh, auth: PHONE.auth }), at = (name) => ({ endpoint: device(name).endpoint })
const now = () => Date.now() / 1000

/** What the phones read. */
function read(messages) {
  const r = spawnSync('node', [join(ROOT, 'tests/fakes/push.mjs')], { input: messages.map((m) => JSON.stringify(m)).join('\n'), encoding: 'utf8' })
  assert.equal(r.status, 0, r.stderr)
  return r.stdout.trim().split('\n').filter(Boolean).map((l) => JSON.parse(l))
}
/** Apple's side: `got` is every message that arrived, `answer` what it says to them. */
async function service(t) {
  const s = { got: [], answer: 201 }
  const http = createServer(async (q, r) => {
    const all = []
    for await (const d of q) all.push(d)
    s.got.push({ ...PHONE, to: q.url, body: Buffer.concat(all).toString('base64url'), authorization: q.headers.authorization, ttl: q.headers.ttl, encoding: q.headers['content-encoding'] })
    r.writeHead(s.answer, { 'Content-Length': 0 }).end()
  })
  await new Promise((d) => http.listen(0, '127.0.0.1', d))
  t.after(() => { http.closeAllConnections(); http.close() })
  s.url = `http://127.0.0.1:${http.address().port}`
  s.wait = async (n, most = 15) => {
    await until(() => s.got.length >= n, most, () => `${s.got.length} of ${n}`)
    assert.equal(s.got.length, n)
    return read(s.got).map((x) => JSON.parse(x.text).notification)
  }
  /** Device: titles. */
  s.to = (since = 0) => {
    const out = {}, got = s.got.slice(since)
    read(got).forEach((m, i) => (out[got[i].to.split('%2F').at(-1)] ??= []).push(JSON.parse(m.text).notification.title))
    for (const k of Object.keys(out)) out[k].sort()
    return out
  }
  return s
}
/** The app with a phone service, and the engine's own list of what there is to tell. */
async function phones(t, o = {}) {
  const push = o.push ?? await service(t), h = await open(t, { ...o, more: { STUDIO3D_PUSH_TEST: push.url } }), app = o.app ?? new Asker(t, h.home)
  const waiting = () => { const n = h.home.read('cfg/studio3d/notices.json'); return [...(n.waiting ?? []), ...(n.waiting_more ?? [])] }
  const notify = (who, body) => who('/api/notify', body)
  return Object.assign(h, {
    push, app, waiting, notify,
    on: (who, name) => who.ok('/api/notify', { do: 'on', ...device(name) }),
    put: (kind, n = {}) => app.ask('notices.put', { notice: { kind, ...n } }),
    kind: (who, kind, on, more = {}) => who.ok('/api/notify', { do: 'kind', kind, on, ...more }),
    choose: (who, said) => who.ok('/api/notify', { do: 'choose', said }),
    mine: (who, name) => who.ok('/api/notify', { do: 'read', ...(name ? at(name) : {}) }),
    sent: async (who) => (await who.ok('/api/notify?history')).sent,
    /** Everything the engine had is dealt with, and exactly n went out. */
    async drained(n, most = 20) { await until(() => !waiting().length, most, () => JSON.stringify(waiting())); return push.wait(n) },
    db(f) { const d = new DatabaseSync(join(h.home.config, 'accounts.db'), { timeout: 20_000 }); try { return f(d) } finally { d.close() } },
  })
}
const says = (state, job, problems = []) => ({ state, job, problems: problems.map(([c, level]) => ({ code: c, level, help: 'The nozzle is blocked.' })) })
/** A print on the printer ends, as the app would see it. */
async function ends({ app }, title, { home, job, state = 'FINISH' } = {}) {
  if (home) await app.ask('notices.started', { printer: 'H3C', title, home, job })
  const bad = [['0300-8000', 'print error']], look = (s, ago) => app.ask('notices.look', { printer: 'H3C', s, now: now() - ago })
  await look(says('RUNNING', title), 20)
  if (state === 'FAILED') await look(says(state, title, bad), 10)
  await look(says(state, title, state === 'FAILED' ? bad : []), 0)
}
const EVERY = ['finished', 'stopped', 'paused', 'started', 'layer', 'percent', 'minutes', 'lost', 'problem', 'low', 'humidity', 'dried', 'ready', 'yes', 'backup', 'update']
const MORE = { percent: { passed: [25, 50], value: 52 }, minutes: { passed: [30], value: 29 }, humidity: { passed: [40], value: 44 } }, app_ = ['ready', 'yes', 'backup', 'update']
async function all(h) { for (const k of EVERY) await h.put(k, { title: 'tag', printer: app_.includes(k) ? null : 'H3C', home: ['ready', 'yes'].includes(k) ? 'main' : null, ...MORE[k] }) }
const THREE = ['Print finished', 'Print paused, needs you', 'Print stopped early'], USUAL = ['finished', 'stopped', 'paused']

it("the phone side reads the standard's own example", () => assert.equal(read([{ ...PHONE, body: EXAMPLE }])[0].text, 'When I grow up, I want to be a watermelon'))

it('a phone is told, and only the right ones', async (t) => {
  const h = await phones(t), { me, no, push, put } = h, ann = await h.add(ANN, { prints: true }), ben = await h.add(BEN)
  assert.equal(await no.code('/api/notify', { do: 'on', ...device('x') }), 401)
  assert.equal((await me('/api/notify', { do: 'on', ...device('x') }, { headers: { 'X-App': '' } })).status, 403)
  await h.on(ben, 'ben') // no right to the printers: hears nothing of them
  for (const endpoint of ['http://web.push.apple.com/x', 'https://127.0.0.1/x', 'https://web.push.apple.com.evil.example/x', 'https://web.push.apple.com:8443/x', 'https://evilpush.apple.com/x']) assert.equal(await me.code('/api/notify', { do: 'on', ...device('x'), endpoint }), 400, endpoint)
  assert.equal(await me.code('/api/notify', { do: 'on', ...device('x'), p256dh: `B${'A'.repeat(86)}` }), 400)
  await h.on(me, 'mine')
  await h.on(ann, 'anns')
  const { key } = await me.ok('/api/notify')
  await put('finished', { title: 'tag', printer: 'H3C', home: 'main', job: 'tag-1' }) // mine: Ann hears nothing
  const [n] = await push.wait(1), [x] = push.got, { said } = read([x])[0]
  assert.deepEqual([n.title, n.body, n.navigate], ['Print finished', 'tag on H3C', `${h.s.base}/prints/tag-1`])
  assert(x.to.includes('mine') && x.encoding === 'aes128gcm' && Number(x.ttl) > 0)
  assert(said.k === key && said.aud === 'https://web.push.apple.com' && said.sub.startsWith('https://') && said.exp > now() && said.exp < now() + 86_400)
  await put('stopped', { title: 'bracket', printer: 'H3C', why: 'The nozzle is blocked.' }) // started elsewhere: everyone with the printers
  const got = (await push.wait(3)).slice(1)
  assert.deepEqual(new Set(got.map((g) => `${g.title}|${g.body}|${g.navigate.split('/').at(-1)}`)), new Set(['Print stopped early|bracket on H3C. The nozzle is blocked.|printing']))
  assert.deepEqual(Object.keys(push.to(1)).sort(), ['anns', 'mine'])
  assert.equal(await ann.code('/api/auth/sign-out', {}), 200) // a login that ended hears nothing
  await put('finished', { title: 'hook', printer: 'H3C' })
  await push.wait(4)
  assert.deepEqual(await me.ok('/api/notify', { do: 'test', ...at('mine') }), { ok: true })
  assert.equal((await push.wait(5))[4].title, 'Notifications work')
  await rest(6000)
  assert.deepEqual([push.got.length, h.waiting()], [5, []])
  push.answer = 410 // the phone removed the app
  await put('finished', { title: 'clip', printer: 'H3C' })
  await push.wait(6)
  assert.equal(await me.code('/api/notify', { do: 'test', ...at('mine') }), 400)
  assert(push.got.length === 6 && !h.s.said().includes('mine'))
})

it('one that could not be sent is tried again', async (t) => {
  const h = await phones(t), { me, push, put } = h
  push.answer = 503
  await h.on(me, 'mine')
  await put('finished', { title: 'tag', printer: 'H3C' })
  await push.wait(1)
  assert.equal(h.waiting().length, 1)
  push.answer = 201
  const [a, b] = await push.wait(2, 30)
  assert.equal(a.tag, b.tag)
  await until(() => !h.waiting().length)
  assert.equal(await me.code('/api/notify', { do: 'off', ...at('mine') }), 200)
  await put('finished', { title: 'hook', printer: 'H3C' })
  await rest(7000)
  assert.deepEqual([push.got.length, h.waiting()], [2, []])
})

it('who had them before keeps exactly those three', async (t) => {
  let h = await phones(t), ann = await h.add(ANN, { prints: true })
  const { cookie } = h.me, { home, push } = h
  await h.s.stop()
  h.db((db) => { // the table is the old version's, word for word
    for (const x of ['devices', 'notify_choices', 'notify_own', 'notify_sent']) db.exec(`drop table ${x}`)
    db.exec('create table if not exists devices(endpoint text primary key, p256dh text not null, auth text not null, user text not null, session text not null, site text not null, at integer not null)')
    const { u, s } = db.prepare('select s."userId" u, s.id s from session s join "user" u on u.id=s."userId" where u.email=?').get(ME.email), d = device('old')
    db.prepare('insert into devices(endpoint, p256dh, auth, user, session, site, at) values(?,?,?,?,?,?,?)').run(d.endpoint, d.p256dh, d.auth, u, s, 'http://127.0.0.1', 1)
  })
  for (let n = 0; n < 2; n++) { // and the second start changes nothing
    h = await phones(t, { home, push, join: false })
    const me = h.as(cookie), before = push.got.length
    ann = h.as(ann.cookie)
    assert.deepEqual((await h.mine(me)).choices.on, USUAL)
    await all(h)
    await h.drained(before + 3)
    assert.deepEqual(push.to(before), { old: THREE })
    assert.deepEqual((await h.mine(ann)).choices.on, [...USUAL, 'lost', 'signin']) // she had none, so she starts like anyone new
    await h.on(me, 'old') // also on a device they add later
    assert.deepEqual((await h.mine(me)).choices.on, USUAL)
    await h.s.stop()
  }
})

it('what someone starts with stays theirs', async (t) => {
  let h = await phones(t)
  const { me, home, push } = h, ann = await h.add(ANN, { prints: true }), cat = await h.add(CAT, { prints: true })
  await h.on(ann, 'anns')
  const was = (await h.mine(ann)).choices.on
  await me.ok('/api/auth/people/change', { id: ann.id, ...has({ admin: true }) })
  assert.deepEqual((await h.mine(ann)).choices.on, was) // an admin only now, and chose nothing new
  assert(!was.includes('backup') && (await h.mine(me)).choices.on.includes('backup'))
  await h.s.stop()
  h.db((db) => { // back to the version before for a while: Cat turns them on there, which knows nothing of choices
    const { id } = db.prepare('select id from session where "userId"=?').get(cat.id), d = device('cats')
    db.prepare('insert into devices(endpoint, p256dh, auth, user, session, site, at) values(?,?,?,?,?,?,?)').run(d.endpoint, d.p256dh, d.auth, cat.id, id, 'http://127.0.0.1', 1)
  })
  h = await phones(t, { home, push, join: false })
  const her = h.as(cat.cookie)
  assert.deepEqual([(await h.mine(her)).choices.on, (await h.mine(h.as(ann.cookie))).choices.on], [USUAL, was])
  assert.equal(await her.code('/api/notify', { do: 'kind', kind: 'finished', on: false, one: true }), 400) // one device, but which? Never all of them
  assert((await h.mine(her)).choices.on.includes('finished'))
})

it('what a first device starts with, and each kind by right', async (t) => {
  const h = await phones(t), { me, push } = h, ann = await h.add(ANN, { prints: true }), ben = await h.add(BEN)
  for (const [who, name] of [[me, 'mine'], [ann, 'anns'], [ben, 'bens']]) await h.on(who, name)
  await all(h)
  await h.drained(9)
  const lost = ["Can't reach H3C", ...THREE]
  assert.deepEqual(push.to(), { mine: [...lost, 'The backup failed'].sort(), anns: lost })
  assert.deepEqual((await h.mine(ben)).kinds, ['ready', 'yes', 'signin'])
  assert(!(await h.mine(ann)).kinds.includes('backup'))
  assert.deepEqual([await ann.code('/api/notify', { do: 'kind', kind: 'backup', on: true }), await ben.code('/api/notify', { do: 'kind', kind: 'finished', on: true })], [403, 403])
  // everything on, for everyone who may. A right is looked at when it is sent, whatever is saved
  for (const who of [me, ann]) {
    for (const k of (await h.mine(who)).kinds) if (!MORE[k]) await h.kind(who, k, true)
    await h.choose(who, { percent: 50, minutes: 30, humidity: 40 })
  }
  await all(h)
  const got = (await h.drained(9 + 16 + 12)).slice(9)
  assert.deepEqual(new Set(got.map((g) => g.title)), new Set([...THREE, 'Print started', 'First layer done', 'Print 52% done', 'About 29 minutes left', "Can't reach H3C", 'H3C reports a problem', 'Filament is low', 'Filament is getting damp', 'Drying has ended', 'Ready to print', 'A question waits for you', 'The backup failed', 'An update is ready']))
  await me.ok('/api/auth/people/change', { id: ann.id, ...has() })
  await all(h)
  await h.drained(37 + 16)
  assert(!('anns' in push.to(37)))
  await me.ok('/api/auth/people/change', { id: ann.id, ...has({ admin: true }) })
  await h.kind(ann, 'backup', true)
  await h.put('backup')
  await h.drained(55)
})

it('limits, printers and what one device leaves out', async (t) => {
  const h = await phones(t), { me, push, put } = h
  await h.on(me, 'phone')
  await h.on(me, 'desk')
  for (const said of [{ percent: 33 }, { zone: 'Mars/Base' }, { quiet: { on: true, from: '25:00', to: '07:00', urgent: true } }, { without: 'H3C' }]) assert.equal(await me.code('/api/notify', { do: 'choose', said }), 400)
  assert.equal(await me.code('/api/notify', { do: 'kind', kind: 'nonsense', on: true }), 400)
  await h.choose(me, { percent: 75, without: ['A1'] })
  assert.deepEqual((await h.kind(me, 'finished', false, at('desk'))).off, ['finished'])
  assert.equal(await me.code('/api/notify', { do: 'kind', kind: 'finished', on: false, ...at('not-mine') }), 400)
  await put('percent', { title: 'tag', printer: 'H3C', passed: [25, 50], value: 60 }) // not the one they chose
  await put('percent', { title: 'tag', printer: 'A1', passed: [75], value: 75 }) // a printer they left out
  await put('finished', { title: 'tag', printer: 'A1' })
  await put('percent', { title: 'tag', printer: 'H3C', passed: [75], value: 76 })
  await put('finished', { title: 'tag', printer: 'H3C' })
  await h.drained(3)
  assert.deepEqual(push.to(), { phone: ['Print 76% done', 'Print finished'], desk: ['Print 76% done'] })
  await h.on(me, 'desk') // the app tells at each start that the device is still the one: that changes nothing
  assert.deepEqual([(await h.mine(me, 'desk')).off, (await h.mine(me, 'phone')).off], [['finished'], []])
})

it('quiet hours', async (t) => {
  const zone = 'Asia/Kathmandu' // 5:45 ahead, so a mix-up with any other zone shows
  const clock = (hours) => new Intl.DateTimeFormat('en-GB', { timeZone: zone, hour: '2-digit', minute: '2-digit' }).format(Date.now() + hours * 3_600_000)
  const h = await phones(t), { me, push, put } = h, print = (kind, title) => put(kind, { title, printer: 'H3C' })
  await h.on(me, 'mine')
  const hours = (a, b, { on = true, urgent = true } = {}) => h.choose(me, { quiet: { on, from: clock(a), to: clock(b), urgent }, zone })
  const sent = async () => (await h.sent(me)).map((n) => `${n.kind} ${n.how}`)
  await hours(-1, 1)
  await print('finished', 'a')
  for (const k of ['paused', 'stopped', 'lost']) await print(k, 'b')
  await h.drained(3)
  assert.deepEqual((await sent()).sort(), ['finished quiet', 'lost sent', 'paused sent', 'stopped sent'])
  await hours(-1, -2, { urgent: false }) // 23 hours, over midnight
  await print('stopped', 'c')
  await h.drained(3)
  await hours(-1, 1, { on: false }) // over: nothing comes afterwards
  await rest(6000)
  assert.equal(push.got.length, 3)
  await hours(1, -1) // 22 hours, but not now
  await print('finished', 'd')
  assert.equal((await h.drained(4))[3].body, 'd on H3C')
  push.answer = 503 // not sent before it got quiet: then not in the night either
  await print('finished', 'e')
  await push.wait(5)
  await hours(-1, 1)
  push.answer = 201
  await h.drained(5, 40)
  assert.equal((await sent())[0], 'finished quiet')
})

it("what was sent is one's own and goes with the account", async (t) => {
  const h = await phones(t), { me, no, push, put } = h, ann = await h.add(ANN, { prints: true })
  await h.on(me, 'mine')
  await h.on(ann, 'anns')
  await h.choose(ann, { percent: 50 })
  await put('finished', { title: 'mine', printer: 'H3C', home: 'main', job: 'mine-1' })
  await put('finished', { title: 'any', printer: 'H3C' })
  await h.drained(3)
  assert.deepEqual((await h.sent(me)).map((n) => [n.body, n.path]), [['any on H3C', '/printing'], ['mine on H3C', '/prints/mine-1']])
  assert.deepEqual([(await h.sent(ann)).map((n) => n.body), await no.code('/api/notify?history')], [['any on H3C'], 401])
  push.answer = 400
  await put('finished', { title: 'no', printer: 'H3C' })
  await h.drained(5)
  assert.equal((await h.sent(me))[0].how, 'unsent')
  h.db((db) => {
    const { id } = db.prepare('select id from "user" where email=?').get(ME.email), add = db.prepare("insert into notify_sent values(?,?,?,'finished','t','b','/','sent')")
    add.run('old', id, Date.now() - 31 * 86_400_000)
    for (let i = 0; i < 150; i++) add.run(`n${i}`, id, Date.now() - 9e6 - i)
  })
  assert(!(await h.sent(me)).some((n) => n.id === 'old'))
  push.answer = 201
  await put('finished', { title: 'new', printer: 'H3C' })
  await h.drained(7)
  assert.equal((await h.sent(me)).length, 100)
  const count = (q, ...a) => h.db((db) => db.prepare(`select count(*) n from ${q}`).get(...a).n)
  assert.equal(count("notify_sent where id='old'"), 0)
  await put('ready', { title: 'hers', home: h.db((db) => db.prepare('select home from "user" where id=?').get(ann.id).home), job: 'hers-1', after: now() + 999 })
  await me.ok('/api/auth/people/remove', { id: ann.id })
  for (const x of ['devices', 'notify_choices', 'notify_own', 'notify_sent']) assert.equal(count(`${x} where user=?`, ann.id), 0, x)
  assert.deepEqual(h.waiting(), [])
})

it('how far it is, is no news after half an hour', async (t) => {
  const h = await phones(t), { me, push, put } = h, half = { title: 'tag', printer: 'H3C', passed: [50], value: 50 }
  await h.on(me, 'mine')
  await h.choose(me, { percent: 50 })
  await put('percent', { ...half, at: now() - 2000 })
  await put('finished', { title: 'tag', printer: 'H3C', at: now() - 2000 })
  assert.deepEqual((await h.drained(1)).map((n) => n.title), ['Print finished'])
  await put('percent', half)
  await h.drained(2)
  assert.deepEqual(push.got.map((x) => Number(x.ttl)), [43_200, 1800])
})

it('a new sign-in is told on the other devices', async (t) => {
  const phone = { 'User-Agent': 'Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 Version/26.0 Safari/604.1' }, into = '/api/auth/sign-in/email'
  const h = await phones(t), { no, as, push } = h, set = (r) => cookies(r).split('; ').filter((c) => !c.endsWith('=')).join('; ')
  let { me } = h
  await h.on(me, 'mine')
  assert.equal(await no.code(into, { ...ME, password: 'wrong horse' }), 401)
  await h.on(as(cookies(await no(into, ME, { headers: phone }))), 'phone')
  const [n] = await push.wait(1)
  assert(n.title === 'New sign-in to your account' && n.body.startsWith('iPhone, Safari.') && !n.body.includes('127'), n.body)
  assert.deepEqual(Object.keys(push.to()), ['mine'])
  // turning two-step on gives this device a fresh login, and the password alone opens nothing: neither is a sign-in
  const setup = await me.ok('/api/auth/two-factor/enable', { password: ME.password }), fresh = cookies(await me('/api/auth/two-factor/verify-totp', { code: code(setup.totpURI) }))
  if (fresh) me = as(fresh)
  await h.on(me, 'mine')
  const half = as(set(await no(into, ME)))
  await rest(7000)
  assert.equal(push.got.length, 1)
  const r = await half('/api/auth/two-factor/verify-backup-code', { code: setup.backupCodes[0], trustDevice: true })
  assert.equal(r.status, 200)
  await push.wait(3)
  assert.deepEqual(Object.keys(push.to(1)).sort(), ['mine', 'phone'])
  const trusted = cookies(r).split('; ').filter((c) => c.includes('trust')).join('; ') // on a device it trusts, the password is enough: that is a sign-in too
  assert(trusted && !('twoFactorRedirect' in (await as(trusted)(into, ME)).json))
  await push.wait(5)
  assert.deepEqual(Object.keys(push.to(3)).sort(), ['mine', 'phone'])
})

it('a chat answer is told unless it is on screen', async (t) => {
  const h = await talking(t), { me, fake, app, home } = h
  assert.equal((await me.go('/api/notify', { do: 'on', ...device('mine') })).status, 200)
  const waiting = async () => {
    await rest(500)
    const db = new DatabaseSync(join(home.config, 'accounts.db'), { timeout: 20_000 }), got = db.prepare('select said, at, after from notify_own order by at').all()
    db.close()
    return got.map((r) => ({ ...JSON.parse(r.said), after: r.after - r.at }))
  }
  fake.script = Array.from({ length: 3 }, () => [text('My secret answer.')])
  const chat = await h.chat(), other = await h.chat()
  await me.say(chat, 'my secret question')
  assert.deepEqual(await waiting(), [{ kind: 'ready', chat, failed: false, asking: false, after: 25_000 }]) // and nothing of what was said
  await me.say(other, 'another', { run: 'r2' })
  assert.equal((await me.go('/api/notify', { do: 'seen', what: `chat:${chat}` })).status, 200)
  assert.deepEqual((await waiting()).map((s) => s.chat), [other])
  const root = join(home.tmp, 'out/_maker')
  const { ask } = await app.ask('asks._claim', { root, chat, text: 'Spend 5 credits?', what: 'x', cost: '5 credits', once: false })
  await app.ask('notices.asks', { still: { root, ask }, printer: '', home: 'main', job: null, chat, ask, paid: true, looking: 25 })
  await me.say(chat, 'print it', { run: 'r3' })
  assert.deepEqual(plain((await waiting()).at(-1)), { kind: 'ready', chat, failed: false, asking: true, after: 25_000 })
})

it('a chat that ends with a question sends only the question', async (t) => {
  const h = await phones(t), { me, push } = h
  await h.on(me, 'mine')
  await h.on(me, 'desk')
  for (const k of ['ready', 'yes']) await h.kind(me, k, true)
  await h.kind(me, 'yes', false, { one: true, ...at('desk') })
  const chat = (said) => h.db((db) => db.prepare('insert into notify_own values(?,?,?,?,?)').run(said.chat, db.prepare('select id from "user"').get().id, Date.now(), 0, JSON.stringify({ kind: 'ready', ...said })))
  await h.put('yes', { title: 'tag', printer: 'H3C', home: 'main', job: 'tag-1' })
  chat({ chat: 'c1', asking: true })
  await push.wait(2)
  await rest(6000)
  assert.deepEqual(push.to(), { mine: ['A print waits for your yes'], desk: ['Claude has answered'] }) // desk doesn't hear of questions
  chat({ chat: 'c2', asking: false })
  await push.wait(4)
})

it.go()
