// Plays saved tests again. A tape (tests/tapes/*.json.br) holds what one test did, in order: files put in place, questions to the app's own functions, requests to its
// server, terminal commands, and what came back. They were written down on 2027-01-01, while the Python version still ran beside the Rust one and gave the same answers.
//
// Names and times that differ on every run are marked {"~": what it was}; where the app makes up a name, later steps use the new one.
import { spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs'
import { createServer, request } from 'node:http'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'
import { brotliCompressSync, brotliDecompressSync, constants } from 'node:zlib'

export const ROOT = fileURLToPath(new URL('..', import.meta.url)).replace(/\/$/, '')
export const BAMBU = process.env.STUDIO3D_BBL_PROFILES ?? '/opt/bambustudio/resources/profiles/BBL'

/** The newest that was built, as [the app's engine for tests, studio3d]. */
export function programs() {
  const made = ['tests', 'release', 'debug'].map((k) => join(ROOT, 'rust/target', k)).filter((d) => existsSync(join(d, 'examples/engine')) && existsSync(join(d, 'studio3d')))
  const [best] = made.sort((a, b) => lstatSync(join(b, 'examples/engine')).mtimeMs - lstatSync(join(a, 'examples/engine')).mtimeMs)
  if (!best) throw new Error('build them first: cd rust && cargo build --profile tests --bins --example engine')
  return [join(best, 'examples/engine'), join(best, 'studio3d')]
}

const text = (b) => { if (b.includes(0)) return null; const s = b.toString(); return s.includes('\ufffd') ? null : s }

/** Writes them back, with only the files still in use. */
export function save(at, tapes) {
  const files = tapes[0].files, text = JSON.stringify(tapes.map(({ files: _, ...t }) => t)), used = [...files].filter(([n]) => text.includes(n)), size = Buffer.alloc(4)
  const head = Buffer.from(`{"tapes":${text},"sizes":${JSON.stringify(used.map(([n, b]) => [n, b.length]))}}`)
  size.writeUInt32LE(head.length)
  const all = Buffer.concat([size, head, ...used.map(([, b]) => b)])
  writeFileSync(at, brotliCompressSync(all, { params: { [constants.BROTLI_PARAM_QUALITY]: 10, [constants.BROTLI_PARAM_LGWIN]: 24, [constants.BROTLI_PARAM_SIZE_HINT]: all.length } }))
}

/** The tapes of one suite, each with the files it needs: a length, what happened as JSON, then those files one after another, all packed together. */
export function load(at) {
  const b = brotliDecompressSync(readFileSync(at)), n = b.readUInt32LE(0), { tapes, sizes } = JSON.parse(b.subarray(4, 4 + n)), files = new Map()
  let from = 4 + n
  for (const [name, size] of sizes) { files.set(name, b.subarray(from, from + size)); from += size }
  return tapes.map((t) => ({ ...t, files }))
}
const SECONDS = /(?<![\w.-])1[789]\d{8}(?:\d{3})?(?![\w])/g // a time of day as a number, in seconds or thousandths
const TIME = /\b1[789]\d{8}\b/, TIMES = /\b1[789]\d{8}(\.\d+)?\b/g
const WORD = /[A-Za-z0-9_-]+/g
const random = (a) => a.length >= 6 && /\d|[A-Z]|[a-z]{10}|(^|[_-])[a-f]{6,}$/.test(a)
/** The same text apart from made-up names and times of day. */
export function alike(was, is) {
  if (TIME.test(was)) [was, is] = [was, is].map((s) => s.replace(TIMES, 'Time000000'))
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
    this.scripts = new Set()
    this.apps = new Map()
    this.calls = new Map() // a chat's tool at work: its number then and now
    this.sites = []
    this.day = [tape.at * 1000, Date.now()].map((t) => new Date(t).toISOString().slice(0, 10))
    this.later = Math.round(Date.now() / 1000 - tape.at) // times in a tape move along to today
  }

  // ---- words of then and now
  now(s) {
    s = s.replaceAll(this.day[0], this.day[1])
    if (SECONDS.test(s)) s = s.replace(SECONDS, (t) => String(Number(t) + this.later * (t.length > 10 ? 1000 : 1)))
    if (this.sites.length) s = s.replace(/\{site(\d+)\}/g, (_, n) => this.sites[n].address().port)
    s = s.replaceAll('{tmp}', this.tmp).replaceAll('{app}', ROOT).replaceAll('{bambu}', BAMBU)
    if (this.names.size) s = s.replace(WORD, (w) => this.names.get(w) ?? w)
    return s
  }
  time(v) { return v > 1.7e9 && v < 2e9 ? v + this.later : v > 1.7e12 && v < 2e12 ? v + this.later * 1000 : v }
  given(v) {
    if (typeof v === 'string') return this.now(v)
    if (typeof v === 'number') return this.names.get(v) ?? this.time(v)
    if (Array.isArray(v)) return v.map((x) => this.given(x))
    return v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [this.now(k), this.given(x)])) : v
  }
  then(s) { return this.sites.reduce((x, site, n) => x.replaceAll(`:${site.address().port}`, `:{site${n}}`), s).replaceAll(this.tmp, '{tmp}').replaceAll(ROOT, '{app}').replaceAll(BAMBU, '{bambu}') }

  /** Something that came back now, in the words the tape would have. */
  before(v) {
    if (typeof v === 'string') {
      this.back ??= new Map()
      for (const [was, is] of this.names) this.back.set(is, was)
      return this.then(v).replaceAll(this.day[1], this.day[0]).replace(SECONDS, (t) => String(Number(t) - this.later * (t.length > 10 ? 1000 : 1))).replace(WORD, (w) => this.back.get(w) ?? w)
    }
    if (typeof v === 'number') return v > 1.7e9 && v < 2e9 ? v - this.later : v
    if (Array.isArray(v)) return v.map((x) => this.before(x))
    return v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [this.before(k), this.before(x)])) : v
  }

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

  differ(was, is) {
    const kept = [this.wrong, new Map(this.names)]
    this.wrong = []
    this.compare(was, is)
    const n = this.wrong.length;
    [this.wrong, this.names] = kept
    return n
  }
  fits(was, is) { return !this.differ(was, is) }

  /** Every place where what came back isn't what came back then. */
  compare(was, is, at = '', inside = null, key = null) {
    const no = (...d) => { const [w, i, a, o, k] = d.length ? d : [was, is, at, inside, key]; this.wrong.push({ at: a, was: w, is: i, inside: o, key: k }) }
    if (isMark(was)) return this.learn(was['~'], is) ? undefined : no()
    if (typeof was === 'string') return typeof is === 'string' && this.now(was) === is ? undefined : no()
    if (typeof was === 'number') return typeof is === 'number' && Math.abs(this.time(was) - is) <= 1e-6 * Math.max(1, Math.abs(was)) ? undefined : no()
    if (Array.isArray(was)) {
      if (!Array.isArray(is) || is.length !== was.length) return no()
      return was.forEach((x, i) => this.compare(x, is[i], `${at}[${i}]`, was, i))
    }
    if (was && typeof was === 'object') {
      if (!is || typeof is !== 'object' || Array.isArray(is)) return no()
      for (const [k, x] of Object.entries(was)) {
        const now = this.now(k)
        if (!(now in is)) no(x, undefined, `${at}.${k}`, was, k)
        else this.compare(x, is[now], `${at}.${k}`, was, k)
      }
      const had = new Set(Object.keys(was).map((k) => this.now(k)))
      for (const k of Object.keys(is)) if (!had.has(k)) no(undefined, is[k], `${at}.${k}`, was, this.before(k))
      return
    }
    if (was !== is) no()
  }

  // ---- stand-ins for other websites, which answer what they answered then
  async open() {
    this.asked = (this.tape.sites ?? []).map((e) => ({ e, times: 0 }))
    for (let n = 0; n < (this.tape.ports ?? 0); n++) {
      const site = createServer(async (q, r) => {
        const all = []
        for await (const d of q) all.push(d)
        const got = Buffer.concat(all).toString()
        let json
        try { json = JSON.parse(got) } catch { /* words */ }
        const fits = this.asked.filter(({ e }) => e.site === n && e.ask[0] === q.method && this.now(e.ask[1]) === q.url), fresh = fits.filter((f) => !f.times)
        const same = (f) => { const g = f.e.got; return g === null ? !got : typeof g === 'string' ? this.now(g) === got : g.json === undefined || this.fits(g.json, json) }
        const soon = [...fresh.filter((f) => f.e.during === this.at), ...fresh.filter((f) => f.e.during !== this.at)]
        const a = soon.find(same) ?? soon[0] ?? fits.at(-1)
        if (!a) { this.wrong.push({ at: `website ${q.method} ${q.url}`, was: 'not asked', is: got.slice(0, 200) }); return q.socket.destroy() }
        a.times++
        if (q.method !== 'GET' && (a.times > 1 || !same(a))) this.wrong.push({ at: `website ${q.method} ${q.url}`, was: a.times > 1 ? 'asked fewer times' : a.e.got, is: got.slice(0, 300) })
        if ((q.headers.authorization ?? null) !== a.e.auth) this.wrong.push({ at: `website ${q.url} key`, was: a.e.auth, is: q.headers.authorization ?? null })
        if (a.e.cut) return q.socket.destroy()
        const was = a.e.blob ? this.tape.files.get(a.e.blob) : Buffer.from(a.e.body), body = a.e.blob ? was : Buffer.from(this.now(a.e.body))
        const size = (length) => { const full = Number(length); return full === was.length ? body.length : full }
        r.socket.write(`${this.now(a.e.head).replace(/(content-length: *)(\d+)/i, (_, k, v) => k + size(a.e.head.match(/content-length: *(\d+)/i)?.[1] ?? v)).replace(/\r\nconnection:[^\r]*/i, '')}\r\nConnection: close\r\n\r\n`)
        if (q.method === 'HEAD') return r.socket.end()
        r.socket.end(body)
      })
      site.listen(0, '127.0.0.1')
      await once(site, 'listening')
      this.sites.push(site)
    }
  }

  // ---- steps
  async put(e) {
    const now = Date.now() / 1000 // one for all, or files of the same age change places
    for (const f of e.put) {
      if (/\.db-(shm|wal|journal)$/.test(f.at)) continue // one that was open
      const at = this.now(f.at)
      if ('link' in f) { rmSync(at, { force: true }); mkdirSync(dirname(at), { recursive: true }); symlinkSync(this.now(f.link), at) }
      else if (!('blob' in f)) { if (existsSync(at) && !lstatSync(at).isDirectory()) rmSync(at); mkdirSync(at, { recursive: true }); chmodSync(at, f.mode) }
      else {
        let b = this.tape.files.get(f.blob)
        if (b.subarray(0, 15).toString() === 'SQLite format 3' && existsSync(at)) {
          if (this.apps.size) continue // the app's own, and open
          if (!at.endsWith('/log.db') || this.calls.size || b.equals(readFileSync(at))) continue
          if (this.ask) { await this.end(this.ask); this.ask = null }
          for (const k of ['-wal', '-shm', '-journal']) rmSync(at + k, { force: true })
        }
        if (existsSync(at) && lstatSync(at).isDirectory()) rmSync(at, { recursive: true })
        const t = text(b)
        if (t !== null) b = this.now(t)
        if (t?.startsWith('#!')) this.scripts.add(at) // a stand-in program
        mkdirSync(dirname(at), { recursive: true })
        writeFileSync(at, b)
        chmodSync(at, f.mode)
        for (const [k, v] of Object.entries(f.from ?? {})) await this.question({ note: `user.xdg.${k}.url`, at, is: [...Buffer.from(v, 'latin1')] })
        if ('age' in f) { const t = now - f.age; utimesSync(at, t, t) }
      }
    }
    for (const g of e.gone ?? []) rmSync(this.now(g), { recursive: true, force: true })
  }

  /** A Blender that does nothing, because there was one on the computer the tapes were made on. */
  helpers() {
    const d = join(this.tmp, '_t', 'bin'), p = join(d, 'blender')
    if (!existsSync(p)) { mkdirSync(d, { recursive: true }); writeFileSync(p, '#!/bin/sh\n'); chmodSync(p, 0o755) }
    return d
  }

  environment(more = {}) {
    const none = 'http://127.0.0.1:9' // nothing may be fetched from the internet
    const env = { ...process.env, HTTPS_PROXY: none, https_proxy: none, ALL_PROXY: none, NO_PROXY: '127.0.0.1,localhost', no_proxy: '127.0.0.1,localhost', HOME: join(this.tmp, '_t'), STUDIO3D_HOME: ROOT, STUDIO3D_BBL_PROFILES: BAMBU, TMPDIR: join(this.tmp, '_t'), PATH: `${process.env.PATH}:${this.helpers()}` }
    delete env.STUDIO3D_BAMBU // the tapes bring their own slicer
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
    const body = 'json' in e ? Buffer.from(JSON.stringify(this.given(e.json))) : e.blob ? this.tape.files.get(e.blob) : null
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
      try { out.said = JSON.parse(r.body) } catch { if (type?.startsWith('text/')) out.text = r.body.toString(); else out.bytes = content(r.body) }
      return out
    }
    const given = this.given(e.given), work = e.call?.startsWith('chat.') && e.given && typeof e.given.id === 'number' // WORKID
    if (work) given.id = this.calls.get(e.given.id) ?? e.given.id
    const a = await this.question(e.call ? { call: e.call, given, places: this.given(e.places) } : { ask: e.probe, given: this.given(e.given) })
    if (e.probe && a.wrong) return { wrong: [a.kind, a.wrong] }
    if (e.call === 'chat.start' && typeof e.said === 'number' && typeof a.said === 'number') { this.calls.set(e.said, a.said); return { said: e.said } }
    if (a.said?.type === 'result' && e.call === 'chat.next') this.calls.delete(e.given.id)
    return a.wrong ? { wrong: a.wrong } : { said: a.said }
  }

  /** What lies in the folders when all is done. */
  tree() {
    const out = {}
    const look = (p) => {
      const st = lstatSync(p), at = this.then(p)
      if (st.isSymbolicLink()) out[at] = { link: this.then(readlinkSync(p)) }
      else if (st.isDirectory()) { if (at !== '{tmp}/_t') for (const n of readdirSync(p)) look(join(p, n)) }
      else if (st.isFile() && !this.scripts.has(p) && !/\.db-(shm|wal|journal)$|this-computer\.json$|\.pid$/.test(at)) out[at] = content(readFileSync(p))
    }
    look(this.tmp)
    return out
  }

  async close() {
    for (const p of [...this.apps.values(), this.ask].filter(Boolean)) await this.end(p)
    for (const s of this.sites) { s.closeAllConnections(); s.close() }
    rmSync(this.tmp, { recursive: true, force: true })
  }
}

/** A file's text or data when it is short, else the facts that stay the same. */
export function content(b) {
  const t = b.length < 400_000 ? text(b) : null
  if (t === null) return facts(b)
  if (/^[\da-f]{6,}\s*$/.test(t)) return { text: t } // a made-up name, which may happen to be a number
  try { return { json: JSON.parse(t) } } catch { /* not one value */ }
  try { return { lines: t.trimEnd().split('\n').map((l) => JSON.parse(l)).filter((l) => l?.type !== 'waiting') } } catch { return { text: t } }
}
function facts(b) {
  const head = b.subarray(0, 16).toString('latin1')
  if (head.startsWith('SQLite format 3')) return { kind: 'sqlite' }
  if (head.startsWith('PK')) return { kind: 'zip', names: zipped(b) ?? 'broken' }
  if (head.startsWith('\x89PNG')) return { kind: 'png', size: [b.readUInt32BE(16), b.readUInt32BE(20)] }
  if (b.length > 84 && b.length === 84 + 50 * b.readUInt32LE(80)) return { kind: 'stl', ...shape(b) }
  return { kind: 'bytes', sha: createHash('sha256').update(b).digest('hex').slice(0, 24) }
}
function zipped(b) { try { return listed(b) } catch { return null } }
function listed(b) {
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
/** Makes a tape say what came back this time. */
export function accept(wrong) {
  for (const { inside, key, is } of wrong) {
    if (!inside) throw new Error('this one has to be written again by hand')
    if (is === undefined) delete inside[key]
    else inside[key] = is
  }
}
/** Plays one tape. `each` is told what came back at every step, and `done` what was left in the folders. */
export async function play(tape, each = () => {}, done = () => {}) {
  const p = new Play(tape)
  try {
    await p.open()
    for (const [i, e] of tape.events.entries()) {
      p.at = i
      if (e.call === 'chat.next' && e.said === null) continue // it was still at work, which takes longer or shorter every time
      let is = await p.step(e)
      for (const end = Date.now() + 20_000; e.call === 'chat.next' && is.said === null && Date.now() < end;) is = await p.step(e)
      if (is === undefined) continue
      const n = p.wrong.length, at = `${i} ${e.call ?? e.probe ?? (e.ask ?? e.run).join(' ')} `
      for (const k of RESULT) if (k in e || is[k] !== undefined) p.compare(e[k], is[k], `${at}.${k}`, e, k)
      each(e, is, p.wrong.slice(n), p)
    }
    if (tape.events.some((e) => e.call?.startsWith('chat.'))) { // it writes down the last result beside its work
      const ended = (tree) => Object.entries(tree).filter(([k, v]) => k.includes('/calls/') && v.json?.result).length, all = ended(tape.last)
      const written = () => ended(p.tree()) >= all // counted, because a chat's made-up name may not be known yet
      for (const end = Date.now() + 10_000; ;) { await new Promise((d) => setTimeout(d, 400)); if (Date.now() > end || written()) break }
    }
    for (const a of p.apps.values()) await p.end(a)
    if (p.ask) await p.end(p.ask)
    p.apps.clear()
    p.ask = null
    const is = p.tree(), n = p.wrong.length
    const left = new Map(Object.entries(is).map(([k, v]) => [p.now(k), v])), extra = () => [...left.keys()].filter((k) => !Object.keys(tape.last).some((w) => p.now(w) === k))
    for (const was of Object.keys(tape.last)) { // a file with a made-up name that nothing told us: the one whose whole folder fits best
      if (left.has(p.now(was))) continue
      const fit = (k) => {
        const kept = new Map(p.names)
        let n = 0
        p.learn(was, k)
        for (const [w, v] of Object.entries(tape.last)) if (dirname(dirname(w)) === dirname(dirname(was))) n += left.has(p.now(w)) ? p.differ(v, left.get(p.now(w))) : 20
        p.names = kept
        return n
      }
      const [k] = extra().filter((k) => alike(p.now(was), k)).map((k) => [k, fit(k)]).sort((a, b) => a[1] - b[1])[0] ?? []
      if (k) p.learn(was, k)
    }
    p.compare(tape.last, Object.fromEntries(left), 'left ')
    done(is, p.wrong.slice(n), p)
    return p.wrong.map((w) => ({ ...w, now: w.is, is: p.before(w.is) }))
  } finally { await p.close() }
}
