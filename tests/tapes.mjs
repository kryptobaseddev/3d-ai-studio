// Plays saved tests again. A tape (tests/tapes/*.json.br) holds what one test did, in order: files put in place, questions to the app's own functions, requests to its
// server, terminal commands, and what came back. They were written down on 2027-01-01, while the Python version still ran beside the Rust one and gave the same answers.
//
// Names and times that differ on every run are marked {"~": what it was}; where the app makes up a name, later steps use the new one.
import { spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs'
import { request } from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'
import { brotliDecompressSync } from 'node:zlib'

export const ROOT = fileURLToPath(new URL('..', import.meta.url)).replace(/\/$/, '')
const FILES = join(ROOT, 'tests/tapes/files')
export const BAMBU = process.env.STUDIO3D_BBL_PROFILES ?? '/opt/bambustudio/resources/profiles/BBL'

/** The newest of the two kinds that were built, as [the app's engine for tests, studio3d]. */
export function programs() {
  const made = ['release', 'debug'].map((k) => join(ROOT, 'rust/target', k)).filter((d) => existsSync(join(d, 'examples/engine')) && existsSync(join(d, 'studio3d')))
  const [best] = made.sort((a, b) => lstatSync(join(b, 'examples/engine')).mtimeMs - lstatSync(join(a, 'examples/engine')).mtimeMs)
  if (!best) throw new Error('build them first: cd rust && cargo build --release --bins --example engine')
  return [join(best, 'examples/engine'), join(best, 'studio3d')]
}

const text = (b) => { if (b.includes(0)) return null; const s = b.toString(); return s.includes('\ufffd') ? null : s }
export const blob = (sha) => brotliDecompressSync(readFileSync(join(FILES, `${sha}.br`)))
const WORD = /[A-Za-z0-9_-]+/g
const random = (a) => a.length >= 6 && /\d|[A-Z]|[a-z]{10}/.test(a)
/** The same text apart from made-up names and times of day. */
export function alike(was, is) {
  const [a, b] = [was.match(WORD) ?? [], is.match(WORD) ?? []], clock = /\d:\d\d|\d{4}-\d\d-\d\d/.test(was)
  return was.replace(WORD, '#') === is.replace(WORD, '#') && a.every((w, i) => w === b[i] || (random(w) && random(b[i])) || (clock && /^[\dTZ-]+$/.test(w) && /^[\dTZ-]+$/.test(b[i])))
}
const isMark = (v) => v && typeof v === 'object' && !Array.isArray(v) && '~' in v && Object.keys(v).length === 1

/** One test's folder, the names it was given, and the programs it started. */
class Play {
  constructor(tape) {
    this.tape = tape
    this.tmp = mkdtempSync(join(tmpdir(), 'tape-'))
    mkdirSync(join(this.tmp, '_t'))
    this.names = new Map() // what the app called it then: what it calls it now
    this.wrong = []
    this.env = {}
    this.apps = new Map()
  }

  // ---- words of then and now
  now(s) {
    s = s.replaceAll('{tmp}', this.tmp).replaceAll('{app}', ROOT).replaceAll('{bambu}', BAMBU)
    if (this.names.size) s = s.replace(WORD, (w) => this.names.get(w) ?? w)
    return s
  }
  given(v) {
    if (typeof v === 'string') return this.now(v)
    if (typeof v === 'number') return this.names.get(v) ?? v
    if (Array.isArray(v)) return v.map((x) => this.given(x))
    return v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [this.now(k), this.given(x)])) : v
  }
  then(s) { return s.replaceAll(this.tmp, '{tmp}').replaceAll(ROOT, '{app}').replaceAll(BAMBU, '{bambu}') }

  /** Two values that differ on every run: learn the new names in them. False when they differ in more than that. */
  learn(was, is) {
    if (typeof was === 'number') { if (was > 1e9) this.names.set(was, is); return typeof is === 'number' && is > 1e9 === was > 1e9 }
    if (typeof is !== 'string') return false
    const now = this.now(was).replaceAll(this.tmp, '{tmp}').replaceAll(ROOT, '{app}'), got = this.then(is)
    if (!alike(now, got)) return false
    const [a, b] = [now.match(WORD) ?? [], got.match(WORD) ?? []]
    a.forEach((w, i) => { if (w !== b[i] && random(w)) this.names.set(w, b[i]) })
    return true
  }

  /** Every place where what came back isn't what came back then. */
  compare(was, is, at = '', inside = null, key = null) {
    const no = (w = was, i = is, a = at) => { this.wrong.push({ at: a, was: w, is: i, inside, key }) }
    if (isMark(was)) return this.learn(was['~'], is) ? undefined : no()
    if (typeof was === 'string') return typeof is === 'string' && this.now(was) === is ? undefined : no()
    if (typeof was === 'number') return typeof is === 'number' && Math.abs(was - is) <= 1e-6 * Math.max(1, Math.abs(was)) ? undefined : no()
    if (Array.isArray(was)) {
      if (!Array.isArray(is) || is.length !== was.length) return no()
      return was.forEach((x, i) => this.compare(x, is[i], `${at}[${i}]`, was, i))
    }
    if (was && typeof was === 'object') {
      if (!is || typeof is !== 'object' || Array.isArray(is)) return no()
      for (const [k, x] of Object.entries(was)) {
        const now = this.now(k)
        if (!(now in is)) no(x, undefined, `${at}.${k}`)
        else this.compare(x, is[now], `${at}.${k}`, was, k)
      }
      const had = new Set(Object.keys(was).map((k) => this.now(k)))
      for (const k of Object.keys(is)) if (!had.has(k)) no(undefined, is[k], `${at}.${k}`)
      return
    }
    if (was !== is) no()
  }

  // ---- steps
  put(e) {
    for (const f of e.put) {
      const at = this.now(f.at)
      if ('link' in f) { rmSync(at, { force: true }); mkdirSync(dirname(at), { recursive: true }); symlinkSync(this.now(f.link), at) }
      else if (!('blob' in f)) { mkdirSync(at, { recursive: true }); chmodSync(at, f.mode) }
      else {
        let b = blob(f.blob)
        if (b.subarray(0, 15).toString() === 'SQLite format 3' && existsSync(at)) continue // the app's own, and open
        const t = text(b)
        if (t !== null) b = this.now(t)
        mkdirSync(dirname(at), { recursive: true })
        writeFileSync(at, b)
        chmodSync(at, f.mode)
        if (f.age) { const t = Date.now() / 1000 - f.age; utimesSync(at, t, t) }
      }
    }
    for (const g of e.gone ?? []) rmSync(this.now(g), { recursive: true, force: true })
  }

  environment(more = {}) {
    const env = { ...process.env, STUDIO3D_HOME: ROOT, STUDIO3D_BBL_PROFILES: BAMBU, TMPDIR: join(this.tmp, '_t') }
    for (const [k, v] of Object.entries({ ...this.env, ...more })) { if (v === null) delete env[k]; else env[k] = this.now(v) }
    return env
  }

  start(more) {
    const p = spawn(this.tape.programs[0], [], { env: this.environment(more), stdio: ['pipe', 'pipe', 'pipe'] })
    p.said = ''
    p.stderr.on('data', (d) => { p.said += d })
    p.lines = createInterface({ input: p.stdout })[Symbol.asyncIterator]()
    p.over = new Promise((done) => p.on('exit', done))
    return p
  }
  async line(p) {
    const { value, done } = await p.lines.next()
    if (done) throw new Error(`the app stopped: ${p.said.slice(-2000)}`)
    return value
  }
  async end(p) {
    p.stdin.end()
    const t = setTimeout(() => p.kill('SIGKILL'), 10_000)
    await p.over
    clearTimeout(t)
  }

  async question(q) {
    this.ask ??= this.start({ ENGINE_ASK: '1', ENGINE_OUT: join(this.tmp, 'nothing-here') })
    this.ask.stdin.write(`${JSON.stringify(q)}\n`)
    return JSON.parse(await this.line(this.ask))
  }

  http(e) {
    const { port } = this.apps.get(e.app), headers = this.given(e.headers)
    const body = 'json' in e ? Buffer.from(JSON.stringify(this.given(e.json))) : e.blob ? blob(e.blob) : null
    return new Promise((done, fail) => {
      const r = request({ agent: false, host: '127.0.0.1', port, method: e.ask[0], path: this.now(e.ask[1]), headers: { ...headers, ...(body ? { 'Content-Length': body.length } : {}), Connection: 'close' } }, (a) => {
        const all = []
        a.on('data', (d) => all.push(d)).on('end', () => done({ status: a.statusCode, headers: a.headers, body: Buffer.concat(all) })).on('error', fail)
      })
      r.on('error', fail)
      r.end(body ?? undefined)
    })
  }

  /** Does one step and gives back what came of it, in the shape the tape has. */
  async step(e) {
    if (e.put) return this.put(e)
    if (e.env && !e.run) {
      this.env = e.env
      if (this.ask) { await this.end(this.ask); this.ask = null }
      return
    }
    if (e.with) {
      const p = this.start(Object.fromEntries(Object.entries(e.with).map(([k, v]) => [k, String(v)])))
      p.port = Number(await this.line(p))
      this.apps.set(e.app, p)
      return
    }
    if (e.over) {
      const [[n, p]] = [...this.apps].slice(-1)
      this.apps.delete(n)
      return this.end(p)
    }
    if (e.run) {
      const r = spawnSync(this.tape.programs[1], this.given(e.run), { env: this.environment(e.env), cwd: e.cwd ? this.now(e.cwd) : ROOT, input: e.input ? this.now(e.input) : undefined, encoding: 'utf8', timeout: 120_000 })
      const data = (s) => { try { return { json: JSON.parse(s) } } catch { return s } }
      return { code: r.status, out: data(r.stdout), err: data(r.stderr) }
    }
    if (e.ask) {
      const r = await this.http(e), { 'content-type': type, date, connection, 'transfer-encoding': _, 'content-length': __, server, ...sent } = r.headers
      const out = { status: r.status, type: type ?? null, sent }
      try { out.said = JSON.parse(r.body) } catch { if (type?.startsWith('text/') || r.body.length < 400) out.text = r.body.toString(); else out.bytes = facts(r.body) }
      return out
    }
    const a = await this.question(e.call ? { call: e.call, given: this.given(e.given), places: this.given(e.places) } : { ask: e.probe, given: this.given(e.given) })
    if (e.probe && a.wrong) return { wrong: [a.kind, a.wrong] }
    return a.wrong ? { wrong: a.wrong } : { said: a.said }
  }

  /** What lies in the folders when all is done. */
  tree() {
    const out = {}
    const look = (p) => {
      const st = lstatSync(p), at = this.then(p)
      if (st.isSymbolicLink()) out[at] = { link: this.then(readlinkSync(p)) }
      else if (st.isDirectory()) { if (at !== '{tmp}/_t') for (const n of readdirSync(p)) look(join(p, n)) }
      else if (st.isFile()) out[at] = content(readFileSync(p))
    }
    look(this.tmp)
    return out
  }

  async close() {
    for (const p of [...this.apps.values(), this.ask].filter(Boolean)) await this.end(p)
    rmSync(this.tmp, { recursive: true, force: true })
  }
}

/** A file's text or data when it is short, else the facts that stay the same. */
export function content(b) {
  const t = b.length < 400_000 ? text(b) : null
  if (t === null) return facts(b)
  try { return { json: JSON.parse(t) } } catch { return { text: t } }
}
function facts(b) {
  const head = b.subarray(0, 16).toString('latin1')
  if (head.startsWith('SQLite format 3')) return { kind: 'sqlite' }
  if (head.startsWith('PK')) return { kind: 'zip', names: zipped(b) }
  if (head.startsWith('\x89PNG')) return { kind: 'png', size: [b.readUInt32BE(16), b.readUInt32BE(20)] }
  if (b.length > 84 && b.length === 84 + 50 * b.readUInt32LE(80)) return { kind: 'stl', ...shape(b) }
  return { kind: 'bytes', sha: createHash('sha256').update(b).digest('hex').slice(0, 24) }
}
function zipped(b) {
  const end = b.lastIndexOf(Buffer.from('PK\x05\x06', 'latin1')), names = []
  let at = b.readUInt32LE(end + 16)
  for (let n = b.readUInt16LE(end + 10); n > 0; n--) {
    const [l, x, c] = [28, 30, 32].map((o) => b.readUInt16LE(at + o))
    names.push(b.toString('utf8', at + 46, at + 46 + l))
    at += 46 + l + x + c
  }
  return names.sort()
}
/** The box around it and its volume, to a hundredth of a millimeter: neither changes when faces are split another way. */
function shape(b) {
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity]
  let volume = 0
  for (let at = 84; at < b.length; at += 50) {
    const p = [0, 1, 2].map((v) => [0, 1, 2].map((k) => b.readFloatLE(at + 12 + v * 12 + k * 4)))
    for (const q of p) q.forEach((x, k) => { lo[k] = Math.min(lo[k], x); hi[k] = Math.max(hi[k], x) })
    const [a, c, d] = p
    volume += (a[0] * (c[1] * d[2] - c[2] * d[1]) - a[1] * (c[0] * d[2] - c[2] * d[0]) + a[2] * (c[0] * d[1] - c[1] * d[0])) / 6
  }
  const round = (x) => Math.round(x * 100) / 100
  return { box: [...lo, ...hi].map(round), volume: Number(volume.toPrecision(4)) }
}

const RESULT = ['said', 'wrong', 'status', 'type', 'sent', 'text', 'bytes', 'code', 'out', 'err']
/** Plays one tape. `each` is told what came back at every step, and `done` what was left in the folders. */
export async function play(tape, each = () => {}, done = () => {}) {
  const p = new Play(tape)
  try {
    for (const [i, e] of tape.events.entries()) {
      const is = await p.step(e)
      if (is === undefined) continue
      const was = Object.fromEntries(RESULT.filter((k) => k in e).map((k) => [k, e[k]])), n = p.wrong.length
      p.compare(was, is, `${i} ${e.call ?? e.probe ?? (e.ask ?? e.run).join(' ')} `)
      each(e, is, p.wrong.slice(n), p)
    }
    for (const a of p.apps.values()) await p.end(a)
    if (p.ask) await p.end(p.ask)
    p.apps.clear()
    p.ask = null
    const is = p.tree(), n = p.wrong.length
    p.compare(tape.last, Object.fromEntries(Object.entries(is).map(([k, v]) => [p.now(k), v])), 'left ')
    done(is, p.wrong.slice(n), p)
    return p.wrong
  } finally { await p.close() }
}
