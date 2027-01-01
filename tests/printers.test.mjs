// Saved printers, controls and starting a print, against a small simulated printer: real TLS, MQTT, FTPS and camera traffic.
import assert from 'node:assert/strict'
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync, rmSync } from 'node:fs'
import { createServer } from 'node:net'
import { join } from 'node:path'
import { test } from 'node:test'
import { CODE, FakePrinter, JPEG, MQTT, SERIAL, h3cReport, spool } from './fakes/printer.mjs'
import { Asker, engine, folder, rest, says, until } from './kit.mjs'
import { zip } from './fakes/zip.mjs'

const printer = (words) => says('printer', words), denied = (words) => says('denied', words)

/** A simulated printer, saved as "Small", and the app's functions. */
async function small(t) {
  const home = folder(t), fake = await FakePrinter.start(join(home.tmp, 'printer')), app = new Asker(t, home)
  t.after(() => fake.close())
  const file = join(home.config, 'bambu.json')
  const change = (how) => { const c = JSON.parse(readFileSync(file, 'utf8')); how(c.printers); writeFileSync(file, JSON.stringify(c)) }
  const it = {
    home, fake, app, file, change,
    p: (name, given = {}) => app.ask(`printer.${name}`, { name: 'Small', ...given }),
    async save(name = 'Small', { model = 'a1', code = CODE, allow = true, serial = SERIAL, ports = fake.ports } = {}) {
      await app.ask('printer.save_printer', { name, model, host: '127.0.0.1', serial, access_code: code, allow_start: allow })
      change((ps) => { ps[name].ports = ports })
    },
    read: (what = 'status', name = 'Small') => it.p('read', { name, what, save_path: null }),
    control: (action, value = null, name = 'Small') => it.p('control', { name, action, value }),
    hands: (action, value = null, name = 'Small') => it.p('hands_on', { name, action, value }),
    request: (job, more = {}) => it.p('request_start', { job_dir: job, slot: null, slots: null, ...more }),
    approve: (job, ticket) => it.p('approve', { job_dir: job, ticket_id: ticket }),
    start: (job) => it.p('start', { job_dir: job }),
    /** What the printer says, and wait until the app has heard it. */
    async push(report, heard, name = 'Small') { fake.push({ command: 'push_status', ...report }); await until(async () => heard(await it.p('summary', { name }))) },
    job(model = 'A1', material = 'PLA', plan = {}, file = Buffer.from('sliced'.repeat(50_000))) {
      home.write('jobs/thing/print.gcode.3mf', file)
      home.write('jobs/thing/plan.json', { printer: model, material, ...plan })
      return join(home.tmp, 'jobs/thing')
    },
    notes(name) {
      const path = join(home.config, name)
      if (!existsSync(path)) return {}
      assert.equal(statSync(path).mode & 0o777, 0o600)
      return JSON.parse(readFileSync(path, 'utf8'))
    },
    /** As a program that was killed left it. */
    leave: (name, value) => writeFileSync(join(home.config, name), JSON.stringify({ Small: value }), { mode: 0o600 }),
  }
  await it.save()
  return it
}
const sliced = (filaments) => zip({ 'Metadata/slice_info.config': `<config><plate><metadata key="index" value="1"/>${filaments.map(([id, g]) => `<filament id="${id}" type="PETG" used_g="${g}"/>`).join('')}</plate></config>` })

test('an address is enough to identify a printer', async (t) => {
  const { app, fake } = await small(t), find = (port, timeout = 3) => app.ask('discover.identify', { host: '127.0.0.1', port, timeout, reach: 1 })
  const p = await find(fake.ports[MQTT])
  assert.deepEqual([p.serial, p.model, fake.logins.length], [SERIAL, 'a1', 0])
  const other = createServer(() => {})
  await new Promise((done) => other.listen(0, '127.0.0.1', done))
  assert.equal(await find(other.address().port, 0.5), null)
  other.close()
  await assert.rejects(app.ask('discover.at', { host: '8.8.8.8' }), says('value', /home network/))
  await assert.rejects(app.ask('discover.at', { host: 'printer; rm' }), says('value', /looks like/))
})

test('a slow printer with a long serial number is found and connects', async (t) => {
  // The first real H3C has an 18-character serial number; the first real A1 took over a second to introduce itself.
  const s = await small(t), serial = '32XA9A99A9A9999999', f = await FakePrinter.start(join(s.home.tmp, 'long'), { serial })
  t.after(() => f.close())
  f.slow = 1.3
  const p = await s.app.ask('discover.identify', { host: '127.0.0.1', port: f.ports[MQTT], timeout: 5, reach: 1 })
  assert.deepEqual([p.serial, p.model], [serial, 'h3c'])
  await s.save('Long', { model: 'h3c', serial, ports: f.ports })
  assert((await s.read('status', 'Long')).state_text)
})

test('status, filament and news', async (t) => {
  const s = await small(t)
  assert.equal((await s.read()).state_text, 'Ready')
  assert((await s.read('filaments')).text.includes('Slot 2: PETG #112233'))
  await s.push({ gcode_state: 'RUNNING', mc_percent: 7 }, (x) => x.progress_percent === 7)
  const now = await s.read()
  assert(now.filaments[0].loaded && !JSON.stringify(now).includes(CODE))
  assert.equal(s.fake.logins.length, 1) // one connection for all of it
})

test('a dropped connection comes back', async (t) => {
  const s = await small(t)
  await s.read()
  s.fake.drop()
  await until(() => s.fake.logins.length === 2 && s.fake.clients.size === 1)
  await s.control('light', 'on')
  assert.equal(s.fake.got.length, 1)
})

test('a command is never sent twice', async (t) => { // a second "start printing" would be worse than none
  const s = await small(t)
  await s.read()
  s.fake.dies = true
  await assert.rejects(s.control('light', 'on'), printer(/did not confirm/))
  await rest(500)
  assert.equal(s.fake.got.length, 1)
})

test('every printer at a glance, without waiting', async (t) => {
  const s = await small(t)
  s.change((ps) => { ps.Off = { ...ps.Small, ports: { 8883: 1 } } })
  await s.read()
  await s.push({ gcode_state: 'RUNNING', mc_percent: 7, mc_remaining_time: 12 }, (x) => x.busy)
  const began = Date.now(), [one, off] = await s.app.ask('printer.now')
  assert(Date.now() - began < 1000)
  assert.deepEqual([one.progress_percent, one.minutes_left, one.online, off.online, Boolean(off.busy)], [7, 12, true, false, false])
})

test('a silent printer does not hold up another', async (t) => {
  const s = await small(t), silent = createServer((c) => t.after(() => c.destroy())) // takes the call, then says nothing
  await new Promise((done) => silent.listen(0, '127.0.0.1', done))
  t.after(() => silent.close())
  await s.save('Off', { ports: { [MQTT]: silent.address().port } })
  const go = await engine(t, s.home), status = (name) => go('/api/printer/read', { body: { name, what: 'status' } }).catch(() => null)
  let waiting = true
  const slow = status('Off').then(() => { waiting = false })
  await rest(300)
  const began = Date.now()
  assert.equal((await status('Small')).json.state_text, 'Ready')
  assert(Date.now() - began < 3000 && waiting)
  await slow
})

test('a wrong code and a wrong serial number are explained', async (t) => {
  const s = await small(t)
  await s.save('Bad', { code: 'nope' })
  await assert.rejects(s.read('status', 'Bad'), printer(/access code/))
  await s.save('Other', { serial: '039SOMEONEELSE' })
  const before = s.fake.logins.length
  await assert.rejects(s.read('status', 'Other'), printer(/serial number/))
  assert.equal(s.fake.logins.length, before)
})

test('an impostor never sees the access code', async (t) => {
  const s = await small(t)
  await s.read()
  await s.p('close_all')
  const evil = await FakePrinter.start(join(s.home.tmp, 'evil')) // the same serial number in its certificate, another key
  t.after(() => evil.close())
  s.change((ps) => { ps.Small.ports = evil.ports })
  await assert.rejects(s.read(), printer(/not the printer you saved/))
  assert.deepEqual(evil.logins, [])
})

test('controls check the state and wait for the printer', async (t) => {
  const s = await small(t)
  await assert.rejects(s.control('pause'), printer(/nothing to pause/))
  await s.control('light', 'on')
  await s.push({ gcode_state: 'RUNNING' }, (x) => x.busy)
  await s.control('speed', 'silent')
  await s.control('pause')
  assert.deepEqual(s.fake.got.map((g) => g.command), ['ledctrl', 'print_speed', 'pause'])
  assert.equal(s.fake.got[1].param, '1')
  await assert.rejects(s.control('gcode', 'M104 S300'), says('value', /./))
  s.fake.signedOnly = true
  await assert.rejects(s.control('cancel'), printer(/Developer Mode/))
})

test('heating and moving stay inside limits', async (t) => {
  const s = await small(t)
  for (const bad of [['nozzle', 500], ['bed', 130], ['nozzle', true], ['move', { axis: 'X', mm: 50 }], ['fan', { fan: 'side', percent: 50 }], ['gcode', 'M104 S300']]) {
    await assert.rejects(s.hands(...bad), says('value', /./), bad.join(' '))
  }
  assert.deepEqual(s.fake.got, [])
  await s.hands('nozzle', 200)
  await s.hands('bed', 0)
  await s.hands('move', { axis: 'Z', mm: 10 })
  assert.deepEqual(s.fake.got.slice(0, 2).map((g) => g.param.trim()), ['M104 S200', 'M140 S0'])
  assert(s.fake.got[2].param.includes('G1 Z-10.0 F900'))
  assert.equal(await s.app.ask('printer.unfinished'), null) // an update may go ahead: heat still goes off afterwards
  await s.hands('nozzle', 0)
  await s.hands('load', [0, 1])
  assert.deepEqual([s.fake.got.at(-1).target, s.fake.got.at(-1).slot_id], [1, 1])
  await s.push({ gcode_state: 'RUNNING' }, (x) => x.busy)
  await assert.rejects(s.hands('nozzle', 200), printer(/print is over/))
})

test('nothing starts while the app is replaced', async (t) => {
  const s = await small(t), j = s.job()
  await s.app.ask('printer.hold', { on: true })
  for (const go of [() => s.start(j), () => s.request(j), () => s.hands('bed', 60)]) await assert.rejects(go(), printer(/being updated/))
  await s.app.ask('printer.hold', { on: false })
  assert.deepEqual(s.fake.got, [])
  await s.read()
  for (const [state, busy] of [['RUNNING', true], ['IDLE', false]]) {
    await s.push({ gcode_state: state }, (x) => x.busy === busy)
    assert.equal(await s.app.ask('printer.unfinished'), null) // a print that runs goes on without us
  }
  await s.approve(j, (await s.request(j)).ticket)
  await s.start(j)
  assert.equal(await s.app.ask('printer.unfinished'), 'a print that is being sent') // until the printer itself says that it prints
})

test('only the person can read the file', async (t) => {
  const s = await small(t)
  await s.p('allow', { on: false })
  assert.equal(statSync(s.file).mode & 0o777, 0o600)
  const list = await s.app.ask('printer.list_printers')
  assert.equal(list[0].allow_start, false)
  assert(!JSON.stringify(list).includes(CODE))
  await assert.rejects(s.p('allow', { name: 'Nope', on: true }), says('value', /saved printers: .*Small/))
  await s.read()
  assert.deepEqual(Object.keys(JSON.parse(readFileSync(s.file)).printers.Small.pins), ['8883'])
})

test('heat goes off even when the app restarts in between', async (t) => {
  const s = await small(t), now = () => Date.now() / 1000
  await s.hands('nozzle', 200)
  await s.hands('bed', 60)
  const kept = s.notes('cooling.json').Small
  for (const x of ['nozzle', 'bed']) assert(kept[x] - now() > 300 && kept[x] - now() < 24 * 3600, `${x} ${kept[x] - now()}`)
  await s.app.again()
  s.leave('cooling.json', { nozzle: now() - 500, bed: kept.bed }) // it was away for a while
  s.fake.got.length = 0
  await s.app.ask('printer.recover')
  await until(() => s.fake.got.length)
  assert.equal(s.fake.got[0].param.trim(), 'M104 S0')
  await until(() => !('nozzle' in (s.notes('cooling.json').Small ?? {})))
  assert('bed' in s.notes('cooling.json').Small && s.fake.got.length === 1) // the bed's turn comes later
  await s.hands('bed', 0)
  assert(!('Small' in s.notes('cooling.json')))
})

test('switching heat off is tried again when the printer is out of reach', async (t) => {
  const s = await small(t)
  s.leave('cooling.json', { nozzle: 5 })
  s.change((ps) => { ps.Small.ports = { [MQTT]: 1 } })
  await s.app.ask('printer.recover')
  await until(() => s.notes('cooling.json').Small.nozzle > Date.now() / 1000 + 50)
  await s.p('remove_printer')
  await s.app.again()
  s.leave('cooling.json', { nozzle: 5 })
  await s.app.ask('printer.recover') // nobody can switch it off any more
  await until(() => Object.keys(s.notes('cooling.json')).length === 0)
})

test('heat is left alone when a print runs after the restart', async (t) => {
  const s = await small(t)
  await s.hands('nozzle', 200)
  await s.app.again()
  s.leave('cooling.json', { nozzle: Date.now() / 1000 })
  s.fake.report.gcode_state = 'RUNNING'
  s.fake.got.length = 0
  await s.app.ask('printer.recover')
  await until(() => !('Small' in s.notes('cooling.json')))
  assert.deepEqual(s.fake.got, [])
})

for (const [step, started] of [['file', 'no'], ['start', 'unclear']]) {
  test(`a print cut off at "${step}" is told and never sent again`, async (t) => {
    const s = await small(t), cut = () => s.app.ask('printer.cut_off')
    s.leave('sending.json', { printer: 'Small', job: 'thing', title: 'thing', at: 5, step })
    assert.deepEqual(await cut(), []) // only the app itself looks, when it starts
    await s.app.ask('printer.recover')
    assert.deepEqual((await cut()).map((x) => [x.printer, x.title, x.started]), [['Small', 'thing', started]])
    assert.deepEqual([s.fake.got, s.fake.files], [[], {}])
    await s.p('seen_cut_off')
    await s.app.ask('printer.recover')
    assert.deepEqual(await cut(), [])
  })
}

test('a cut off print that did start needs no word', async (t) => {
  const s = await small(t)
  s.leave('sending.json', { printer: 'Small', job: 'thing', title: 'thing', at: 5, step: 'start' })
  await s.app.ask('printer.recover')
  Object.assign(s.fake.report, { gcode_state: 'RUNNING', subtask_name: 'thing' })
  await s.read()
  await until(async () => (await s.app.ask('printer.cut_off')).length === 0)
  assert.deepEqual(s.notes('sending.json'), {})
})

for (const [words, no, want] of [['a no takes it back', { result: 'failed', reason: 'no' }, /refused: no/], ['no answer does not', null, /did not confirm/]]) {
  test(`filament is expected before the start: ${words}`, async (t) => {
    const s = await small(t), j = s.job('A1', 'PLA', {}, sliced([[1, 7]])), seen = []
    s.fake.answers.project_file = () => { const n = s.notes('sending.json').Small; seen.push([n.printer, n.job, n.title, n.step, Object.keys(s.fake.files).length]); return no }
    await s.approve(j, (await s.request(j)).ticket)
    await assert.rejects(s.start(j), printer(want))
    assert.deepEqual(seen, [['Small', 'thing', 'thing', 'start', 1]])
    assert.deepEqual(s.notes('sending.json'), {})
    const { DatabaseSync } = await import('node:sqlite')
    await s.app.stop()
    const db = new DatabaseSync(s.home.places.db), rows = db.prepare("SELECT title, usage FROM prints WHERE state='expected'").all().map((r) => [r.title, JSON.parse(r.usage)])
    db.close()
    assert.deepEqual(rows, [no ? ['', []] : ['thing', [{ slot: '0:0', grams: 7 }]]]) // without an answer it may well be printing, so it still counts
    s.app.begin()
    await assert.rejects(s.start(j), (e) => ['denied', 'printer'].includes(e.kind)) // one yes, one attempt
    assert.equal(seen.length, 1)
    assert(!readdirSync(j).some((f) => f.endsWith('.new')))
  })
}

test('a print that fails while its file goes over', async (t) => {
  const s = await small(t), j = s.job(), { ticket } = await s.request(j)
  s.fake.full = true
  await s.approve(j, ticket)
  await assert.rejects(s.start(j), printer(/could not save the file/))
  assert.deepEqual([s.notes('sending.json'), s.fake.got], [{}, []]) // the person got an answer, so there is nothing to tell later
  s.fake.full = false
  await assert.rejects(s.start(j), denied(/not approved/))
  await s.approve(j, ticket)
  await s.start(j)
  assert.equal(s.fake.got.length, 1)
})

test('newer printers get the newer commands', async (t) => {
  const s = await small(t)
  await s.save('Big', { model: 'h3c' })
  Object.assign(s.fake.report, { fun: ((1n << 32n) | (1n << 38n) | (1n << 39n)).toString(16), device: { extruder: { state: 0x11, info: [] }, airduct: { modeCur: 0 } } })
  for (const a of [['nozzle', 220], ['bed', 60], ['fan', { fan: 'side', percent: 50 }], ['home', null], ['move', { axis: 'Y', mm: -1 }]]) await s.hands(...a, 'Big')
  assert.deepEqual(s.fake.got.map((g) => g.command), ['set_nozzle_temp', 'set_bed_temp', 'set_fan', 'back_to_center', 'xyz_ctrl'])
  assert.deepEqual([s.fake.got[0].extruder_index, s.fake.got[2].speed, s.fake.got[4].dir], [1, 50, -1])
})

test('naming what is in a slot', async (t) => {
  const s = await small(t), set = (slot, material) => s.p('set_filament', { unit: 0, slot, material, color: '#aabbcc' })
  await set(0, 'petg')
  assert.deepEqual([s.fake.got[0].tray_color, s.fake.got[0].tray_info_idx], ['AABBCCFF', 'GFG99'])
  await assert.rejects(set(3, 'PLA'), printer(/empty/))
})

test('a picture from the camera', async (t) => {
  const s = await small(t), { path } = await s.p('read', { what: 'camera', save_path: join(s.home.tmp, 'c.jpg') })
  assert(readFileSync(path).equals(JPEG))
  await s.save('Big', { model: 'h3c' })
  await assert.rejects(s.read('camera', 'Big'), printer(/LAN Only Liveview/))
})

test('a print needs permission and a yes, and happens once', async (t) => {
  const s = await small(t), j = s.job()
  await s.save('Small', { allow: false })
  await assert.rejects(s.request(j), denied(/off for this printer/))
  await s.save()
  const a = await s.request(j)
  assert.equal(a.filament.label, 'Slot 1')
  await assert.rejects(s.start(j), denied(/not approved/))
  await assert.rejects(s.approve(j, 'wrong'), denied(/./))
  assert.deepEqual([s.fake.got, s.fake.files], [[], {}])
  await s.approve(j, a.ticket)
  await s.start(j)
  const [[path, data]] = Object.entries(s.fake.files), [g] = s.fake.got
  assert(data.equals(Buffer.from('sliced'.repeat(50_000))) && s.fake.got.length === 1)
  assert.deepEqual([g.command, g.url, g.ams_mapping, g.use_ams], ['project_file', `file:///sdcard${path}`, [0], true])
  await assert.rejects(s.start(j), denied(/./))
})

test('changes after the yes stop the print', async (t) => {
  const s = await small(t), j = s.job()
  await s.approve(j, (await s.request(j)).ticket)
  writeFileSync(join(j, 'print.gcode.3mf'), 'swapped')
  await assert.rejects(s.start(j), denied(/changed/))
  await s.approve(j, (await s.request(j)).ticket)
  await s.push({ gcode_state: 'RUNNING' }, (x) => x.busy)
  await assert.rejects(s.start(j), printer(/busy/))
  assert.deepEqual([s.fake.got, s.fake.files], [[], {}])
})

test('the filament must match and be the only one', async (t) => {
  const s = await small(t), j = s.job('A1', 'PETG')
  s.fake.report.ams.tray_exist_bits = '7'
  s.fake.report.ams.ams[0].tray[2] = spool(2, 'PETG')
  await assert.rejects(s.request(j), printer(/choose a slot/))
  assert.equal((await s.request(j, { slot: [0, 2] })).filament.label, 'Slot 3')
  await assert.rejects(s.request(j, { slot: [0, 0] }), printer(/does not hold/))
})

/** The same with an H3C called "Big" that is free. */
async function big(t, report = {}) {
  const s = await small(t)
  await s.save('Big', { model: 'h3c' })
  s.fake.report = { ...h3cReport({ gcode_state: 'IDLE' }), ...report }
  return Object.assign(s, { ask: (job, more) => s.request(job, { name: 'Big', ...more }) })
}

test('the H3C uses its own slot numbers, and its hotend is checked', async (t) => {
  const s = await big(t), j = s.job('H3C', 'PETG')
  s.fake.report.device.nozzle = { info: Array.from({ length: 9 }, (_, i) => ({ id: 16 + i, diameter: i ? '0.4' : '0.6' })) }
  await assert.rejects(s.ask(j, { slot: [32, 0] }), printer(/0\.6 mm/))
  await s.approve(j, (await s.ask(j, { slot: [32, 5] })).ticket)
  await s.start(j)
  const [g] = s.fake.got
  assert.deepEqual([g.ams_mapping, g.ams_mapping2], [[33], [{ ams_id: 32, slot_id: 5 }]])
  assert(g.url.startsWith('ftp:///thing-'))
})

test('each color gets its own slot', async (t) => {
  const s = await big(t), trays = s.fake.report.ams.ams[0].tray
  for (const [i, c] of [[0, 'FFFFFFFF'], [1, '042F56FF'], [5, '000000FF']]) trays[i].tray_color = c
  const colors = [[1, '#042f56'], [3, '#fafafa']].map(([filament, color]) => ({ filament, color, material: 'PETG', slot: null, tuned_for: null }))
  const j = s.job('H3C', 'PETG', { colors, filaments_in_file: 3 }, sliced([[1, 2], [3, 5]]))
  let a = await s.ask(j)
  assert.deepEqual(a.filaments.map((m) => m.slot), [[32, 1], [32, 0]]) // by color, in any order
  assert(!('warning' in a))
  assert.deepEqual((await s.p('waiting', { job_dir: j })).filaments.map((m) => m.label), ['Slot 2', 'Slot 1'])
  await assert.rejects(s.ask(j, { slots: { 1: [32, 0], 3: [32, 0] } }), printer(/one slot/))
  await assert.rejects(s.ask(j, { slots: { 1: [32, 3] } }), printer(/does not hold/))
  a = await s.ask(j, { slots: { 1: [32, 5] } })
  assert.deepEqual(a.filaments.map((m) => m.slot), [[32, 5], [32, 0]])
  assert.match(a.warning, /not the color/) // black for navy
  await s.approve(j, (await s.ask(j)).ticket)
  await s.start(j)
  const [g] = s.fake.got
  assert.deepEqual([g.ams_mapping, g.use_ams], [[29, -1, 28], true])
  assert.deepEqual(g.ams_mapping2, [[32, 1], [255, 255], [32, 0]].map(([ams_id, slot_id]) => ({ ams_id, slot_id })))
  trays[0].tray_type = 'PLA'
  await s.push(s.fake.report, (x) => x.filaments[0].material === 'PLA', 'Big')
  await assert.rejects(s.ask(j, { slots: { 1: [32, 5], 3: [32, 0] } }), printer(/does not hold/))
})

test('a missing USB drive is said before printing', async (t) => { // the first real print failed with "553 Could not create file"
  const s = await big(t, { sdcard: false, home_flag: -1066965872 })
  assert.match((await s.p('summary', { name: 'Big' })).storage_help, /USB drive/)
  await assert.rejects(s.ask(s.job('H3C', 'PETG'), { slot: [32, 5] }), printer(/USB drive/))
})

test("without a USB drive the printer's own storage is used", async (t) => {
  const s = await big(t, { sdcard: false, fun2: '19F833B7F' })
  assert(!('storage_help' in (await s.p('summary', { name: 'Big' }))))
  const j = s.job('H3C', 'PETG'), { ticket } = await s.ask(j, { slot: [32, 5] })
  s.fake.full = true
  await s.approve(j, ticket)
  await assert.rejects(s.start(j), printer(/full/))
  assert.deepEqual(s.fake.got, [])
  s.fake.full = false
  await s.approve(j, ticket)
  await s.start(j)
  const [[name, data]] = Object.entries(s.fake.files)
  assert.deepEqual([data.length, s.fake.got[0].url], [300_000, `brtc://emmc/${name}`])
})

test('a printer that never says goodbye still gets the file', async (t) => {
  const s = await small(t), j = s.job()
  s.fake.rude = true
  await s.approve(j, (await s.request(j)).ticket)
  await s.start(j)
  assert.equal(Object.values(s.fake.files)[0].length, 300_000)
})

test('a damaged filament list does not hide the printer', async (t) => {
  const s = await small(t)
  await s.p('summary')
  await s.app.stop()
  for (const end of ['-wal', '-shm']) rmSync(s.home.places.db + end, { force: true })
  writeFileSync(s.home.places.db, 'this is no database'.repeat(500))
  s.app.begin()
  assert((await s.p('summary')).filaments.length)
})

test('without Developer Mode nothing is sent', async (t) => {
  const s = await small(t)
  s.fake.report.fun = '3EC1AFFF9CFF' // a printer in normal cloud mode
  assert.equal((await s.read()).developer_mode, false)
  await assert.rejects(s.control('light', 'on'), printer(/Developer Mode/))
  await assert.rejects(s.request(s.job()), printer(/Developer Mode/))
  assert.deepEqual(s.fake.got, [])
})

test('drying protects other filament', async (t) => {
  const s = await big(t) // slot 6 PETG, slot 8 PLA
  await assert.rejects(s.control('dry', 'PETG', 'Big'), printer(/Slot 8 holds PLA/))
  await s.p('close_all')
  s.fake.report.ams.ams[0].tray[7] = spool(7, 'PETG')
  await s.control('dry', 'PETG', 'Big')
  await s.control('dry', 'stop', 'Big')
  const [on, off] = s.fake.got
  assert.deepEqual([on.ams_id, on.zone_id, on.temp, on.duration, on.mode], [32, 1, 65, 12, 1])
  assert(off.mode === 0 && !('zone_id' in off))
})

test('the page gets status, camera and a report without private things', async (t) => {
  const s = await small(t), go = await engine(t, s.home), first = (words) => (_, a) => { a.seen = (a.seen ?? '') + _.toString('latin1'); return !a.seen.includes(words) }
  const live = await go('/api/printer/live?name=Small', { on: first('\n') })
  assert.equal(JSON.parse(live.body.toString().split('\n')[0].slice(6)).state_text, 'Ready')
  const camera = await go('/api/printer/camera.mjpg?name=Small', { on: first('\xff\xd8') })
  assert(camera.headers['content-type'].startsWith('multipart/'))
  s.fake.push({ command: 'push_status', subtask_name: 'Birthday gift', net: { info: [{ ip: 33663168 }] }, upgrade_state: { sn: SERIAL } })
  await rest(300)
  const said = await go('/api/printer/report?name=Small')
  assert.equal(said.json.gcode_state, 'IDLE')
  for (const x of ['Birthday', '33663168', SERIAL, CODE, '127.0.0.1']) assert(!said.body.includes(x), x)
  assert.equal((await go('/api/printer/remove', { body: { name: 'Small' } })).status, 200)
  assert.deepEqual(await s.app.ask('printer.list_printers'), [])
})

test('one model is left out of a print', async (t) => {
  const s = await small(t)
  assert.equal((await s.p('models')).can, false)
  s.leave('models.json', { title: 'three', task: '1', objects: [8, 12, 16].map((id) => ({ id, name: String(id), box: null })) })
  const now = async (report) => { s.fake.push({ command: 'push_status', ...Object.assign(s.fake.report, report) }); await rest(300); return s.p('models') }
  const first = await now({ gcode_state: 'RUNNING', subtask_name: 'three', layer_num: 1, total_layer_num: 50 })
  assert(!first.can && first.why.includes('first layer'))
  assert((await now({ layer_num: 4 })).can)
  for (const wrong of ['99', '', '8,12,16', [8, 8, 12, 16]]) await assert.rejects(s.control('skip', wrong), (e) => ['value', 'printer'].includes(e.kind))
  await s.control('skip', '12')
  assert.deepEqual(s.fake.got.filter((g) => g.command === 'skip_objects').map((g) => g.obj_list), [[12]])
  assert.deepEqual((await now({ s_obj: [12] })).objects.map((o) => o.skipped), [false, true, false])
  await assert.rejects(s.control('skip', '12'), says('value', /./))
  assert.deepEqual((await now({ subtask_name: 'another' })).objects, [])
})

test('the files on a printer', async (t) => {
  const s = await small(t), { fake } = s, gone = (...paths) => s.p('delete_files', { paths })
  fake.files = { '/tag (2).gcode.3mf': Buffer.alloc(70_000), '/notes.txt': Buffer.from('n'), '/timelapse/video_1.mp4': Buffer.alloc(10), '/timelapse/a.jpg': Buffer.from('j') }
  const got = (await s.p('files')).files
  assert.deepEqual(got.map((f) => [f.path, f.kind, f.size]), [['/tag (2).gcode.3mf', 'print', 70_000], ['/timelapse/video_1.mp4', 'timelapse', 10]])
  assert.equal(got[0].time, 'Dec 30 12:00')
  for (const wrong of ['/notes.txt', '/../x.3mf', '/timelapse/../tag (2).gcode.3mf', '/etc/a.3mf', '/a.3mf\r\nDELE /b', '']) await assert.rejects(gone(wrong), says('value', /./))
  await assert.rejects(gone(), says('value', /./))
  fake.push({ command: 'push_status', ...Object.assign(fake.report, { gcode_state: 'RUNNING' }) })
  await rest(300)
  await assert.rejects(gone(got[0].path), printer(/./)) // not while it prints from there
  assert.deepEqual(await gone(got[1].path), { deleted: 1 })
  assert(!('/timelapse/video_1.mp4' in fake.files) && got[0].path in fake.files)
})
