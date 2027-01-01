// A small simulated printer: real TLS, MQTT, FTPS and camera traffic.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { join } from 'node:path'
import { TLSSocket, createSecureContext } from 'node:tls'
import { setTimeout as rest } from 'node:timers/promises'

export const SERIAL = '039TESTSERIAL01', CODE = 's3cretcode', MQTT = 8883, FTPS = 990, CAM = 6000
export const JPEG = Buffer.concat([Buffer.from([0xff, 0xd8]), Buffer.from('picture'.repeat(900)), Buffer.from([0xff, 0xd9])])

export const spool = (i, kind = 'PLA', color = 'FFFFFFFF', more = {}) => ({ id: String(i), tray_type: kind, tray_color: color, tag_uid: '0'.repeat(16), remain: 0, ...more })
export const a1Report = (more = {}) => ({ gcode_state: 'IDLE', nozzle_temper: 25, nozzle_target_temper: 0, bed_temper: 24, bed_target_temper: 0, nozzle_diameter: '0.4', spd_lvl: 2, hms: [], print_error: 0,
  lights_report: [{ node: 'chamber_light', mode: 'off' }],
  ams: { tray_now: '255', tray_exist_bits: '3', ams: [{ id: '0', tray: [spool(0), spool(1, 'PETG', '112233FF'), { id: '2' }, { id: '3' }] }] }, ...more })
export const h3cReport = (more = {}) => ({ gcode_state: 'RUNNING', mc_percent: 40, mc_remaining_time: 95, layer_num: 3, total_layer_num: 90,
  device: { extruder: { state: 1, info: [{ id: 0, temp: (245 << 16) | 244, snow: (32 << 8) | 5 }] }, bed: { info: { temp: (70 << 16) | 69 } }, ctc: { info: { temp: 31 } } },
  ams: { tray_exist_bits: (0b011111111n << 28n).toString(16), ams: [{ id: '32', info: 'E06', tray: Array.from({ length: 9 }, (_, i) => spool(i, [0, 1, 5].includes(i) ? 'PETG' : 'PLA')), zone_info: [
    { zone_id: 0, zone_slots: [0, 1, 2, 3, 4, 6, 8], humidity_raw: '41', dry_time: 0 }, { zone_id: 1, zone_slots: [5, 7], humidity_raw: '20', dry_time: 600 }] }] }, ...more })

/** What a connection said so far, to be taken in exact pieces. */
class Reader {
  constructor(socket) {
    this.all = Buffer.alloc(0)
    this.waiting = null
    this.ended = false
    const wake = () => { this.waiting?.(); this.waiting = null }
    socket.on('data', (d) => { this.all = Buffer.concat([this.all, d]); wake() })
    for (const e of ['end', 'close', 'error']) socket.on(e, () => { this.ended = true; wake() })
  }
  async more() {
    if (this.ended) throw new Error('over')
    await new Promise((done) => { this.waiting = done })
  }
  async exact(n) {
    while (this.all.length < n) await this.more()
    const got = this.all.subarray(0, n)
    this.all = this.all.subarray(n)
    return got
  }
  async line() {
    let at
    while ((at = this.all.indexOf('\n')) < 0) await this.more()
    return (await this.exact(at + 1)).toString().trim()
  }
  async rest() { while (!this.ended) await this.more(); return this.all }
}
const words = (...n) => { const b = Buffer.alloc(n.length * 4); n.forEach((x, i) => b.writeUInt32LE(x >>> 0, i * 4)); return b }

/** Just enough of a printer. `signedOnly` acts like one without Developer Mode. */
export class FakePrinter {
  /** `answers`: command to what it answers, null for nothing, or a function that gives it. */
  constructor(tmp, { serial = SERIAL, code = CODE } = {}) {
    Object.assign(this, { serial, code, report: a1Report(), got: [], files: {}, signedOnly: false, answers: {}, logins: [], slow: 0, full: false, rude: false, dies: false, clients: new Set(), ports: {}, servers: [], open: new Set() })
    mkdirSync(tmp, { recursive: true })
    const cert = join(tmp, `${serial}.pem`), key = join(tmp, `${serial}.key`)
    execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', key, '-out', cert, '-days', '2', '-subj', `/CN=${serial}`], { stdio: 'ignore' })
    this.context = createSecureContext({ key: readFileSync(key), cert: readFileSync(cert), sessionIdContext: 'printer' })
  }

  static async start(tmp, more) {
    const p = new FakePrinter(tmp, more)
    for (const [port, talk] of [[MQTT, 'mqtt'], [FTPS, 'ftp'], [CAM, 'cam']]) {
      p.ports[port] = await p.listen(async (raw) => {
        await rest(p.slow * 1000)
        const s = p.secure(raw)
        await p[talk](s, new Reader(s)).catch(() => {})
        s.end()
      })
    }
    return p
  }
  secure(raw) {
    const s = new TLSSocket(raw, { isServer: true, secureContext: this.context })
    s.on('error', () => {})
    return s
  }
  async listen(each) {
    const s = createServer((raw) => { this.open.add(raw); raw.on('close', () => this.open.delete(raw)); raw.on('error', () => {}); each(raw) })
    this.servers.push(s)
    await new Promise((done) => s.listen(0, '127.0.0.1', done))
    return s.address().port
  }

  push(body, kind = 'print') {
    const topic = Buffer.from(`device/${this.serial}/report`), head = [0x30], size = Buffer.alloc(2)
    size.writeUInt16BE(topic.length)
    const data = Buffer.concat([size, topic, Buffer.from(JSON.stringify({ [kind]: body }))])
    for (let n = data.length; ; ) { const d = n & 127; n >>= 7; head.push(d | (n ? 128 : 0)); if (!n) break }
    for (const c of this.clients) c.write(Buffer.concat([Buffer.from(head), data]))
  }

  async mqtt(s, r) {
    s.on('close', () => this.clients.delete(s))
    for (;;) {
      const t = (await r.exact(1))[0]
      let n = 0
      for (let shift = 0; ; shift += 7) { const b = (await r.exact(1))[0]; n |= (b & 127) << shift; if (b < 128) break }
      const d = Buffer.from(await r.exact(n))
      if (t >> 4 === 1) {
        this.logins.push(d)
        const ok = d.includes(this.code)
        s.write(Buffer.from([0x20, 2, 0, ok ? 0 : 5]))
        if (!ok) return
      } else if (t >> 4 === 8) { this.clients.add(s); s.write(Buffer.from([0x90, 3, d[0], d[1], 0])) }
      else if (t >> 4 === 12) s.write(Buffer.from([0xd0, 0]))
      else if (t >> 4 === 14) return
      else if (t >> 4 === 3) {
        let said = d.subarray(2 + d.readUInt16BE(0))
        if (this.dies && !said.includes('pushall')) { this.got.push(said); return }
        if (t & 6) { s.write(Buffer.from([0x40, 2, said[0], said[1]])); said = said.subarray(2) }
        const [[kind, body]] = Object.entries(JSON.parse(said))
        if (body.command === 'pushall') { this.push({ command: 'push_status', ...this.report }); continue }
        this.got.push(body)
        let a = body.command in this.answers ? this.answers[body.command] : this.signedOnly ? { result: 'failed', reason: 'mqtt message verify failed' } : { result: 'success' }
        if (typeof a === 'function') a = await a(body)
        if (a) this.push({ ...body, ...a }, kind)
      }
    }
  }

  async ftp(s, r) {
    const say = (x) => s.write(`${x}\r\n`)
    let data, here = '/'
    say('220 hi')
    for (;;) {
      const line = await r.line(), cmd = line.split(' ')[0], arg = line.slice(cmd.length + 1)
      if (cmd === 'PASS') say(arg === this.code ? '230 ok' : '530 no')
      else if (cmd === 'PASV') {
        let came
        data = new Promise((done) => { came = done })
        const p = await this.listen(came)
        say(`227 ok (127,0,0,1,${p >> 8},${p & 255})`)
      } else if (cmd === 'STOR' && this.full) { (await data).destroy(); say('553 Could not create file.') }
      else if (cmd === 'STOR') {
        const raw = await data
        say('150 go')
        let goodbye = false
        const d = this.secure(raw), body = new Reader(d)
        d.on('end', () => { goodbye = true }) // comes only after a TLS goodbye when nothing is torn off
        raw.on('close', () => { body.ended = true; body.waiting?.() })
        await new Promise((done) => { d.on('secure', done); raw.on('close', done) })
        if (!d.isSessionReused()) { say('522 SSL connection failed: session reuse required'); d.destroy(); continue } // as strict as a real one
        const got = Buffer.from(await body.rest())
        if (!goodbye) { say('426 Failure reading network stream.'); continue } // a real H3C refuses a file that ends without a goodbye
        if (this.rude) raw.destroy(); else d.end()
        this.files[arg] = got
        say('226 done')
      } else if (cmd === 'SIZE') say(this.files[arg] ? `213 ${this.files[arg].length}` : '550 no such file')
      else if (cmd === 'CWD') {
        here = `${arg.replace(/\/$/, '')}/`
        say(here === '/' || Object.keys(this.files).some((f) => f.startsWith(here)) ? '250 ok' : '550 no such folder')
      } else if (cmd === 'LIST' || cmd === 'RETR') {
        const inside = Object.entries(this.files).filter(([f]) => f.startsWith(here)).map(([f, b]) => [f.slice(here.length), b]).filter(([f]) => !f.includes('/'))
        const raw = await data
        say('150 go')
        const d = this.secure(raw), over = new Promise((done) => raw.on('close', done))
        d.resume()
        d.end(cmd === 'RETR' ? this.files[arg] : inside.map(([f, b]) => `-rw-r--r--    1 0        0        ${String(b.length).padStart(9)} Dec 30 12:00 ${f}\r\n`).join(''))
        await over
        say('226 done')
      } else if (cmd === 'DELE') { say(this.files[arg] ? '250 gone' : '550 no such file'); delete this.files[arg] }
      else say({ USER: '331 pw' }[cmd] ?? '200 ok')
    }
  }

  async cam(s, r) {
    let h = Buffer.from(await r.exact(16))
    if (h.subarray(0, 8).equals(words(16, 0x0101013f))) return this.storage(s, r)
    h = Buffer.concat([h, await r.exact(64)])
    if (!h.subarray(0, 16).equals(words(0x40, 0x3000, 0, 0)) || h.subarray(48).toString().replace(/\0+$/, '') !== this.code) return
    while (!r.ended) { s.write(Buffer.concat([words(JPEG.length, 0, 1, 0), JPEG])); await rest(20) }
  }

  /** The file service: a login, a setup, then an upload in parts with one answer at the end. */
  async storage(s, r) {
    const say = (d) => { const b = Buffer.from(JSON.stringify(d)); s.write(Buffer.concat([words(b.length, 0x0002013f, 0, 0), b])) }
    const hear = async () => {
      const head = await r.exact(16), b = Buffer.from(await r.exact(head.readUInt32LE(0))), at = b.indexOf('\n\n')
      return [JSON.parse(at < 0 ? b : b.subarray(0, at)), at < 0 ? Buffer.alloc(0) : b.subarray(at + 2)]
    }
    const login = Buffer.alloc(16)
    login.write('bblp')
    login.write(this.code.slice(0, 8), 8)
    if (!(await r.exact(16)).equals(login)) return
    s.write(Buffer.concat([words(4, 0x0001013f, 0, 0), Buffer.alloc(4)]))
    if ((await hear())[0].mtype !== 12291) return
    say({ mtype: 12291, sequence: 0, result: 0, reply: {} })
    for (;;) {
      const [{ sequence, req, cmdtype }] = await hear()
      say({ cmdtype: 256, notify: {} }) // a notice in between is normal
      if (cmdtype === 7) say({ sequence, result: 0, reply: { storage: ['emmc', 'udisk'] } })
      else if (cmdtype === 1) say({ sequence, result: 0, reply: { file_lists: Object.entries(this.files).map(([name, b]) => ({ name, path: `/userdata/${name}`, size: b.length, time: 1 })) } })
      else if (this.full) say({ sequence, result: 20 })
      else {
        say({ sequence, result: 1, reply: { chunk_size: 255, offset: 0 } })
        let got = Buffer.alloc(0), last
        while (got.length < req.total) {
          const [p, data] = await hear()
          if (p.sequence !== sequence || p.req.offset !== got.length || p.req.size !== data.length) return
          got = Buffer.concat([got, data])
          last = p
        }
        if (last.req.file_md5 !== createHash('md5').update(got).digest('hex')) return
        this.files[req.path] = got
        say({ sequence, result: 0 })
      }
    }
  }

  drop() { for (const c of this.clients) c.destroy(); this.clients.clear() }
  close() { for (const s of this.servers) s.close(); for (const c of this.open) c.destroy() }
}
