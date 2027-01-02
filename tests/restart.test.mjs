// The app stops in the middle of things and comes back: killed, not asked. Needs a build of web/.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { connect } from 'node:net'
import { join } from 'node:path'
import { test } from 'node:test'
import { text, tool } from './fakes/claude.mjs'
import { ball, corner } from './fakes/solids.mjs'
import { HOOK, SLIDER, errors, read, talking, words } from './fakes/talk.mjs'
import { rest, until, group } from './kit.mjs'

const it = group('restarts', 3), said = (v) => JSON.stringify(v)
const SLOW = 'def build():\n    n = 0\n    while True:\n        n += 1\n    return box(10, 10, 10).on_bed()\n'
const processes = () => execFileSync('ps', ['-A', '-o', 'pid=,ppid=,stat=,args='], { encoding: 'utf8' }).trim().split('\n').map((l) => /^\s*(\d+)\s+(\d+)\s+(\S+)\s+(.*)$/.exec(l)).filter((m) => m && m[3][0] !== 'Z').map((m) => ({ pid: Number(m[1]), parent: Number(m[2]), what: m[4] }))
/** Everything this program started, and what those started. */
function family(pid) {
  const all = processes(), got = []
  for (let more = [pid]; more.length; got.push(...all.filter((p) => more.includes(p.pid) && !got.includes(p)))) more = all.filter((p) => more.includes(p.parent)).map((p) => p.pid)
  return got
}
const open = (port) => new Promise((done) => { const c = connect(port, '127.0.0.1'); c.on('connect', () => { c.destroy(); done(true) }).on('error', () => done(false)) })

async function home(t) {
  const h = await talking(t), { me } = h
  return Object.assign(h, {
    /** Nothing of it stays behind, at work or holding the address. */
    async kill(how = 'SIGKILL') {
      const started = family(me.p.pid)
      await me.stop(how)
      await until(() => !processes().some((p) => started.some((s) => s.pid === p.pid && s.what === p.what)), 5, () => `still running: ${said(started)}`)
      await until(async () => !(await open(me.port)))
    },
    async again(how) { await h.kill(how); await me.start() },
    /** Sends a message and leaves as soon as this is true of something that came back. */
    begin: (chat, what, leave) => me.say(chat, what, { on: (e) => !leave(e) }),
    async carryOn(chat) { const { runId } = (await me.go('/api/chat/continue', { chat })).json; return read(await me.go(`/api/chat?runId=${runId}&offset=-1`)) },
    opened: async (chat) => (await me.go(`/api/chat?threadId=${chat}`)).json,
    models: async (chat) => (await me.go(`/api/maker/made?chat=${chat}`)).json.events.filter((e) => e.type === 'model'),
    send: async (name, b) => (await me.go('/api/upload', b, { headers: { 'X-File-Name': name, 'Content-Type': 'application/octet-stream' } })).json.upload,
  })
}
const working = (e) => e.type === 'CUSTOM' && e.name === 'working', speaks = (e) => e.type === 'TEXT_MESSAGE_CONTENT'

for (const how of ['SIGKILL', 'SIGTERM']) {
  it(`an answer cut off in its words is written again (${how})`, async (t) => {
    const h = await home(t), c = await h.chat()
    h.fake.slow = 0.1
    h.fake.script = [[text('one two three four five six seven eight nine ten')], [text('one two done')], [text('Fine.')]]
    await h.begin(c, 'count', speaks)
    await h.again(how)
    let got = await h.opened(c) // still signed in, and the question is there
    assert.deepEqual([got.cutOff, got.activeRun], [{ again: true }, null])
    assert(said(got.messages).includes('count'))
    const ev = await h.carryOn(c)
    assert.deepEqual([errors(ev), words(ev)], [[], 'one two done'])
    assert.deepEqual(h.fake.seen[1][0].messages, h.fake.seen[0][0].messages) // nothing was added or said twice
    got = await h.opened(c)
    assert(got.cutOff === null && said(got.messages).includes('one two done'))
    assert.deepEqual((await h.me.go('/api/chat/continue', { chat: c })).json, { runId: null })
    h.fake.slow = 0
    assert.equal(words(await h.me.say(c, 'thanks', { run: 'r2' })), 'Fine.')
  })

  it(`a tool that may have run is not run again (${how})`, async (t) => {
    const h = await home(t), c = await h.chat()
    h.fake.script = [[text('Building.'), tool('t1', 'build_model', { name: 'Slow', script: SLOW })], [text('I looked. Shall I build it again?')]]
    await h.begin(c, 'a box', working)
    await h.again(how)
    const ev = await h.carryOn(c)
    assert(!errors(ev).length && words(ev).startsWith('I looked'))
    const [asked, answered] = h.fake.seen[1][0].messages.slice(-2)
    assert.deepEqual(asked.content.map((b) => b.type), ['thinking', 'text', 'tool_use'])
    assert.equal(asked.content[0].signature, 'sig-1')
    assert(said(answered).includes('unclear if it finished') && h.fake.seen.length === 2)
    assert.deepEqual(await h.models(c), [])
  })
}

it('a dropped connection never sends a message twice', async (t) => {
  // The page sends the same message again with the last thing it heard. That is the same answer, or gone, never a new one.
  const h = await home(t), c = await h.chat()
  h.fake.slow = 0.05
  h.fake.script = [[text('one two three four five six')], [text('not this')]]
  await h.begin(c, 'count', speaks)
  const heard = (await h.me.go('/api/chat?runId=r1&offset=-1')).body.toString().split('\n').find((l) => l.startsWith('id: ')).slice(4).trim()
  const resend = () => h.me.post(c, 'count', { headers: { 'Last-Event-ID': heard } })
  assert(words(read(await resend())).endsWith('six'))
  assert.equal(h.fake.seen.length, 1)
  await h.again()
  assert.equal((await resend()).status, 410)
  assert.equal(h.fake.seen.length, 1)
  assert.equal(said((await h.opened(c)).messages).split('"count"').length - 1, 1)
})

it('the installed app has what it needs to open alone', async (t) => {
  const { me } = await home(t), [line] = (await me.go('/sw.js')).body.toString().split('\n', 1)
  const shell = JSON.parse(line.slice(line.indexOf('SHELL = ') + 8, line.indexOf(', FILES = '))), files = JSON.parse(/FILES = (\[.*?\])/.exec(line)[1])
  assert(shell.csp.includes("script-src 'self' 'sha256-") && !shell.csp.split('style-src')[0].includes("unsafe-inline'"))
  for (const f of files) assert.equal((await me.go(f)).status, 200, f)
  const needs = [...shell.html.matchAll(/(?:src|href)="(\/assets\/[^"]+)"/g)].map((m) => m[1])
  assert(needs.length && needs.every((n) => files.includes(n)) && !shell.html.split('<body>')[1].split('<script')[0].includes('@'))
})

it('what a tool finished is handed over after the restart', async (t) => { // the tool was done, and the app stopped before Claude heard about it
  const h = await home(t)
  let c
  for (let n = 0; n < 12; n++) { // both are asked for at once, and either may get its turn first
    c = await h.chat()
    h.fake.script = [[tool('t1', 'build_model', { name: 'Desk hook', script: HOOK, sliders: [SLIDER] }), tool('t2', 'build_model', { name: 'Slow', script: SLOW })], [text('Your hook is ready.')]]
    let first
    await h.begin(c, 'two things', (e) => working(e) && (first = e.value.call))
    if (first === 't1') break
    await h.me.go('/api/chat/stop', { chat: c })
  }
  await until(() => existsSync(join(h.home.tmp, 'out/_maker', c, 'calls/t2.json')), 20) // t1 is done, t2 has its turn
  await h.again()
  assert.equal(words(await h.carryOn(c)), 'Your hook is ready.')
  const [one, two] = h.fake.seen.at(-1)[0].messages.at(-1).content.filter((b) => b.type === 'tool_result')
  assert.deepEqual([one.tool_use_id, one.content.map((b) => b.type), two.tool_use_id], ['t1', ['text', 'image'], 't2'])
  assert(one.content[0].text.includes('Desk hook') && said(two).includes('The app restarted'))
  assert.equal((await h.models(c)).length, 1)
})

it('a tool is not called failed when the engine goes first', async (t) => { // the engine is gone while the web server still runs: Claude must not hear anything yet
  const h = await home(t), c = await h.chat()
  h.fake.script = [[tool('t1', 'build_model', { name: 'Slow', script: SLOW })], [text('I looked.')]]
  await h.begin(c, 'a box', working)
  const web = family(h.me.p.pid).find((p) => p.what.includes('serve.mjs')).pid
  process.kill(web, 'SIGSTOP') // it can't stop along with the engine
  await h.me.stop('SIGKILL')
  process.kill(web, 'SIGCONT') // it notices both at once now: that the engine is gone and that it should stop itself
  await until(async () => !(await open(h.me.port)))
  assert.equal(h.fake.seen.length, 1)
  await h.me.start()
  assert.equal(words(await h.carryOn(c)), 'I looked.')
  assert(said(h.fake.seen[1][0].messages.at(-1)).includes('it is unclear if it finished'))
})

it('a new message after a restart works too, and it stops trying', async (t) => {
  const h = await home(t), c = await h.chat()
  h.fake.script = [[tool('t1', 'build_model', { name: 'Slow', script: SLOW })], [text('Hello.')]]
  await h.begin(c, 'a box', working)
  await h.again()
  const ev = await h.me.say(c, 'never mind', { run: 'r2' })
  assert.deepEqual([errors(ev), words(ev)], [[], 'Hello.'])
  h.fake.slow = 0.2
  h.fake.script = Array.from({ length: 4 }, () => [text('a b c d e f g h i j k')])
  await h.me.say(c, 'again', { run: 'r3', on: (e) => !speaks(e) })
  for (const again of [true, true, false]) {
    await h.again()
    assert.deepEqual((await h.opened(c)).cutOff, { again })
    assert((await h.me.go('/api/chat/continue', { chat: c })).json.runId) // a person can still ask for it
  }
})

it('a model being made ready is finished after a restart', async (t) => {
  const h = await home(t), asked = { upload: await h.send('corner.stl', corner()), printer: 'a1', material: 'PLA', goal: 'everyday' }
  const how = async (n) => (await h.me.go(`/api/prepare?work=abcdefgh0${n}`)).json, jobs = async () => (await h.me.go('/api/jobs')).json.jobs
  assert.equal((await how(1)).state, 'unknown')
  await h.kill()
  // what the app leaves when it is killed halfway, and one that already stopped it twice
  const folder = join(h.home.tmp, 'out/_work'), left = { state: 'working', asked, at: Date.now() / 1000, tries: 1, user: '', name: '', may: ['prints'] }
  mkdirSync(folder, { recursive: true })
  for (const [n, v] of [[1, said(left)], [2, said({ ...left, tries: 2 })], [3, '{"state": "wor']]) writeFileSync(join(folder, `abcdefgh0${n}.json`), v)
  await h.me.start()
  await until(async () => (await how(1)).state === 'done', 60, () => h.me.said())
  const [one, ...more] = await jobs()
  assert.deepEqual([one.job, more], [(await how(1)).job, []])
  const gave = await how(2)
  assert(gave.state === 'failed' && gave.error.includes('gave up'))
  assert.equal((await h.me.go('/api/prepare', { ...asked, work: 'abcdefgh01' })).json.job, one.job) // the same work sent twice is done once
  assert.equal((await jobs())[0].made, one.made)
  assert.equal((await h.me.go('/api/prepare', { ...asked, work: '../../../x' })).status, 400)
})

it('an update may stop it while a model is made ready', async (t) => { // Docker asks it to stop, rather than killing it. That must not be written down as a failure.
  const h = await home(t), upload = await h.send('ball.stl', ball(30, 7)) // takes a while
  const asked = h.me.go('/api/prepare', { upload, printer: 'a1', material: 'PLA', goal: 'everyday', work: 'abcdefgh01' }).catch(() => null) // it goes away, as expected
  const kept = join(h.home.tmp, 'out/_work/abcdefgh01.json')
  await until(() => existsSync(kept))
  const began = Date.now()
  await h.me.stop()
  assert(Date.now() - began < 15_000, 'it took too long to stop')
  await asked
  assert.equal(JSON.parse(readFileSync(kept)).state, 'working')
  await h.me.start()
  await until(async () => (await h.me.go('/api/prepare?work=abcdefgh01')).json.state === 'done', 60, () => h.me.said())
  assert.equal((await h.me.go('/api/jobs')).json.jobs.length, 1)
})

it('the web server is started again without the engine', async (t) => {
  const { me } = await home(t), web = () => family(me.p.pid).find((p) => p.what.includes('serve.mjs'))?.pid, was = web()
  process.kill(was, 'SIGKILL')
  await until(async () => ![undefined, was].includes(web()) && (await me.go('/api/jobs').then((r) => r.status === 200, () => false)), 20, () => me.said())
  assert.equal(me.p.exitCode, null)
})

it('an upload the phone gives up on is not an error', async (t) => {
  const { me } = await home(t), c = connect(me.port, '127.0.0.1')
  const before = me.said().length
  c.write(`POST /api/upload HTTP/1.1\r\nHost: 127.0.0.1:${me.port}\r\nCookie: ${[...me.cookies].map((k) => k.join("=")).join("; ")}\r\nX-App: 1\r\nX-File-Name: ball.stl\r\nContent-Type: application/octet-stream\r\nContent-Length: 1000000\r\n\r\n${'x'.repeat(1000)}`)
  await rest(1000)
  c.destroy()
  await rest(1000)
  assert(!me.said().slice(before).includes('Error'), me.said())
  assert.equal((await me.go('/api/jobs')).status, 200)
})

it('a stop is over in seconds, even when the web server hangs', async (t) => {
  const { me } = await home(t), web = family(me.p.pid).find((p) => p.what.includes('serve.mjs')).pid
  process.kill(web, 'SIGSTOP')
  const began = Date.now()
  await me.stop()
  assert(Date.now() - began < 15_000, `${Date.now() - began} ms`)
  await until(() => !processes().some((p) => p.pid === web))
})

it('a script at work ends with the app', async (t) => {
  const h = await home(t), c = await h.chat()
  h.fake.script = [[tool('t1', 'build_model', { name: 'Slow', script: SLOW })]]
  await h.begin(c, 'a box', working)
  await until(() => family(h.me.p.pid).some((p) => p.what.includes('script-job')))
  await rest(100)
  await h.kill() // looks for itself that nothing is left
})

it.go()
