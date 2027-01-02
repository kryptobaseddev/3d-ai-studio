// What the tests share: a private folder each, the app's own functions by name, its engine, and the whole app as people meet it.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHmac } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { request } from 'node:http'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { describe, test } from 'node:test'
import { setTimeout as rest } from 'node:timers/promises'
import { BAMBU, ROOT, programs } from './tapes.mjs'

export { ROOT, rest }
export const ME = { name: 'Ada', email: 'ada@example.com', password: 'correct horse' }
/** What the web server says about the first account. */
export const HOME = { 'X-Home': 'main', 'X-May': 'admin,prints,filament,settings,share,agents,chat,credits' }
export const built = existsSync(join(ROOT, 'web/dist/server/server.js')) ? false : 'build web/ first: npm run build'

export async function until(f, seconds = 10, said = () => '') {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await rest(40)) { const r = await f(); if (r) return r }
  throw new Error(`that never happened\n${said()}`)
}
/** No test may touch the real saved printers, keys or profiles, or reach the real Claude or Meshy. */
export function folder(t) {
  const tmp = mkdtempSync(join(tmpdir(), 'bambuly-test-'))
  const home = { tmp, stop: null }
  t.after(async () => { await home.stop?.(); rmSync(tmp, { recursive: true, force: true }) }) // not while the app may still write in it
  const config = join(tmp, 'cfg', 'studio3d'), env = { ...process.env, STUDIO3D_HOME: ROOT, STUDIO3D_CONFIG: join(tmp, 'cfg'), STUDIO3D_MESHY_URL: 'http://127.0.0.1:9', STUDIO3D_BBL_PROFILES: BAMBU }
  for (const k of ['ANTHROPIC_API_KEY', 'ANTHROPIC_AUTH_TOKEN', 'MESHY_API_KEY', 'STUDIO3D_BAMBU']) delete env[k]
  mkdirSync(config, { recursive: true })
  const write = (name, v) => { const p = join(tmp, name); mkdirSync(join(p, '..'), { recursive: true }); writeFileSync(p, typeof v === 'string' || v instanceof Uint8Array ? v : JSON.stringify(v)); return p }
  const read = (name) => JSON.parse(readFileSync(join(tmp, name), 'utf8'))
  return Object.assign(home, { config, env, write, read, places: { db: join(config, 'spools.db'), config, data: join(ROOT, 'harness/studio3d'), bambu: BAMBU } })
}

/** The app's own functions by name, one question at a time. */
export class Asker {
  constructor(t, home) { this.home = home; t.after(() => this.stop()); this.begin() }
  begin() {
    this.p = spawn(programs()[0], [], { env: { ...this.home.env, ENGINE_ASK: '1', ENGINE_OUT: join(this.home.tmp, 'nothing-here') }, stdio: ['pipe', 'pipe', 'inherit'] })
    this.lines = createInterface({ input: this.p.stdout })[Symbol.asyncIterator]()
  }
  async say(what) {
    this.p.stdin.write(`${JSON.stringify(what)}\n`)
    const { value, done } = await this.lines.next()
    if (done) throw new Error('it stopped')
    return JSON.parse(value)
  }
  async ask(call, given = {}) {
    const a = await this.say({ call, given, places: this.home.places })
    if (a.wrong) throw Object.assign(new Error(a.wrong[1]), { kind: a.wrong[0] })
    return a.said
  }
  /** Killed, not asked: as when the power goes. */
  async stop() { if (this.p.exitCode === null && this.p.signalCode === null) { const over = new Promise((d) => this.p.on('exit', d)); this.p.kill('SIGKILL'); await over } }
  async again() { await this.stop(); this.begin() }
}
export const says = (kind, words) => (e) => { assert.equal(e.kind, kind, e.message); assert.match(e.message, words); return true }

/** One request. Gives back {status, headers, body, json}. */
export function http(url, { method, body, headers = {}, wait = 60, on } = {}) {
  const sent = body === undefined ? null : body instanceof Uint8Array ? body : Buffer.from(typeof body === 'string' ? body : JSON.stringify(body))
  return new Promise((done, fail) => {
    const r = request(url, { agent: false, method: method ?? (sent ? 'POST' : 'GET'), headers: { ...(sent ? { 'Content-Type': 'application/json', 'Content-Length': sent.length } : {}), Connection: 'close', ...Object.fromEntries(Object.entries(headers).filter(([, v]) => v !== undefined)) }, timeout: wait * 1000 }, (a) => {
      const all = []
      a.on('data', (d) => { all.push(d); if (on?.(d, a) === false) { r.destroy(); end() } })
      const end = () => { const b = Buffer.concat(all); done({ status: a.statusCode, headers: a.headers, body: b, get json() { return JSON.parse(b) } }) }
      a.on('end', end).on('error', fail)
    })
    r.on('timeout', () => r.destroy(new Error(`no answer from ${url}`))).on('error', fail)
    r.end(sent ?? undefined)
  })
}

/** Only the engine behind the web server. */
export async function engine(t, home, more = {}) {
  const secret = 'test-secret-of-the-engine', p = spawn(programs()[0], [], { env: { ...home.env, ENGINE_OUT: join(home.tmp, 'out'), ENGINE_DOWNLOADS: home.tmp, ENGINE_SECRET: secret, ...more }, stdio: ['pipe', 'pipe', 'inherit'] })
  const over = new Promise((done) => p.on('exit', done))
  const stop = async () => { p.stdin.end(); await over }
  t.after(stop)
  const { value } = await createInterface({ input: p.stdout })[Symbol.asyncIterator]().next(), base = `http://127.0.0.1:${value}`
  const go = (path, { headers, ...o } = {}) => http(base + path, { ...o, headers: { ...HOME, 'X-Engine-Secret': secret, 'X-Person': 'test', ...headers } })
  return Object.assign(go, { base, stop, secret, p })
}

export async function freePort() {
  const s = createServer()
  await new Promise((done) => s.listen(0, '127.0.0.1', done))
  const { port } = s.address()
  await new Promise((done) => s.close(done))
  return port
}

/** The whole app as `studio3d app serve` starts it, and one person's cookies. */
export class Site {
  static async open(t, home, more = {}) {
    const s = new Site()
    Object.assign(s, { home, port: await freePort(), log: join(home.tmp, 'log'), env: { ...home.env, ...more }, cookies: new Map() })
    s.base = `http://127.0.0.1:${s.port}`
    home.stop = () => s.stop()
    t.after(home.stop)
    await s.start()
    return s
  }
  async start() {
    const log = openSync(this.log, 'a')
    this.p = spawn(programs()[1], ['app', 'serve', '--port', String(this.port), '--out', join(this.home.tmp, 'out')], { env: this.env, stdio: ['ignore', log, log] })
    this.over = new Promise((done) => this.p.on('exit', (code, signal) => done(code ?? signal)))
    await until(() => http(`${this.base}/health`, { wait: 3 }).then((r) => r.status === 200 && r.json.engine !== false, () => false), 30, () => this.said())
  }
  said() { return readFileSync(this.log, 'utf8') }
  async stop(how = 'SIGTERM') { if (this.p.exitCode === null && this.p.signalCode === null) this.p.kill(how); return this.over }
  /** Asks as this person, and keeps the cookies that come back. `cookie`: others instead, or null for none. */
  async go(path, body, { cookie, headers, ...o } = {}) {
    const mine = cookie === undefined, has = mine ? [...this.cookies].map(([k, v]) => `${k}=${v}`).join('; ') : cookie
    const r = await http(this.base + path, { ...o, body, headers: { Origin: this.base, 'X-App': '1', ...(has ? { Cookie: has } : {}), ...headers } })
    if (mine) for (const c of r.headers['set-cookie'] ?? []) { const [pair] = c.split(';'), at = pair.indexOf('='); this.cookies.set(pair.slice(0, at), pair.slice(at + 1)) }
    return r
  }
  async join(me = ME) { assert.equal((await this.go('/api/auth/sign-up/email', me)).status, 200); return this }
}
export const cookies = (r) => (r.headers['set-cookie'] ?? []).map((c) => c.split(';')[0]).join('; ')

/** What an authenticator app shows. */
export function code(uri, ahead = 0) {
  const letters = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567', bits = [...new URL(uri).searchParams.get('secret')].map((c) => letters.indexOf(c).toString(2).padStart(5, '0')).join('')
  const key = Buffer.from(bits.match(/.{8}/g).map((b) => parseInt(b, 2))), at = Buffer.alloc(8)
  at.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30_000) + ahead))
  const d = createHmac('sha1', key).update(at).digest()
  return String((d.readUInt32BE(d.at(-1) & 15) & 0x7fffffff) % 1e6).padStart(6, '0')
}

/** Tests that need a build of web/ and mostly wait, several at a time. Call `it.go()` at the end of the file. */
export function group(name, n = 4) {
  const all = [], it = (what, f) => { all.push([what, f]) }
  it.go = () => describe(name, { concurrency: n, skip: built }, () => { for (const [what, f] of all) test(what, f) })
  return it
}
