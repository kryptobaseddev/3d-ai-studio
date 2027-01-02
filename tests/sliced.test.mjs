// Printing a file that was sliced somewhere else, as it is: what is taken, what is refused, and that it only starts with a yes.
import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { open } from './fakes/people.mjs'
import { CODE, FakePrinter, SERIAL, h3cReport } from './fakes/printer.mjs'
import { corner } from './fakes/solids.mjs'
import { sliced } from './fakes/sliced.mjs'
import { zip } from './fakes/zip.mjs'
import { Asker, built, engine, folder } from './kit.mjs'
import { programs } from './tapes.mjs'

/** A simulated H3C called "Big", free, with white, navy and black PETG in slots 1, 2 and 6. */
async function big(t) {
  const home = folder(t), fake = await FakePrinter.start(join(home.tmp, 'printer')), app = new Asker(t, home), file = join(home.config, 'bambu.json')
  t.after(() => fake.close())
  fake.report = h3cReport({ gcode_state: 'IDLE' })
  for (const [i, c] of [[0, 'FFFFFFFF'], [1, '042F56FF'], [5, '000000FF']]) fake.report.ams.ams[0].tray[i].tray_color = c
  await app.ask('printer.save_printer', { name: 'Big', model: 'h3c', host: '127.0.0.1', serial: SERIAL, access_code: CODE, allow_start: true })
  const c = JSON.parse(readFileSync(file)); c.printers.Big.ports = fake.ports; writeFileSync(file, JSON.stringify(c))
  await app.stop()
  return { home, fake }
}
const files = (fake) => Object.entries(fake.files)

test('a file that does not fit or can not be trusted is refused, and nothing is kept', async (t) => {
  const home = folder(t), app = new Asker(t, home), out = join(home.tmp, 'out'), whole = sliced(), moves = 'Metadata/plate_1.gcode'
  const no = async (data, words, more = {}) => {
    const r = await app.ask('pipeline.sliced', { path: home.write('x.gcode.3mf', data), out, ...more }).then((p) => p, (e) => ({ why: e.message }))
    assert.match(r.why ?? JSON.stringify(r), words)
  }
  await no(sliced({ printer: 'P1S' }), /sliced for the P1S/)
  await no(sliced({ code: 'N2S' }), /two different printers/)
  await no(sliced({ more: { 'Metadata/project_settings.config': '{"printer_model": "Bambu Lab A1"}' } }), /two different printers/)
  await no(sliced({ nozzle: '0.6' }), /0\.6 mm nozzle/)
  await no(sliced({ kinds: ['PETG', 'ABS'] }), /two different filaments/)
  await no(sliced({ used: [] }), /which filament/)
  await no(sliced({ more: { [`${moves}.md5`]: '0'.repeat(32) } }), /changed or damaged/)
  await no(sliced({ more: { [moves]: '', [`${moves}.md5`]: null } }), /no instructions/)
  await no(sliced({ more: { [moves]: 'G28\n', [`${moves}.md5`]: null } }), /which printer/)
  await no(sliced({ more: { [moves]: null } }), /not sliced yet/)
  await no(sliced({ more: { '../../up.txt': 'x' } }), /no slicer does/)
  await no(sliced({ more: { 'Metadata/slice_info.config': '<!DOCTYPE a [<!ENTITY b "c">]><config>&b;</config>' } }), /can't be read/)
  await no(zip({ 'a.txt': 'x' }), /not sliced yet/)
  await no(Buffer.from('not a zip'), /can't be opened/)
  await no(whole.subarray(0, whole.length >> 1), /can't be opened/)
  const hurt = Buffer.from(whole); hurt.fill(0x55, whole.indexOf(moves) + moves.length + 20, whole.indexOf(moves) + moves.length + 60)
  await no(hurt, /damaged/)
  await no(whole, /no sliced plate 4/, { plate: 4 })
  assert(!existsSync(out) || !readdirSync(out).length)
})

test('the page prints one plate of it, with a slot for each color, once', async (t) => {
  const { home, fake } = await big(t), go = await engine(t, home), data = sliced({ plates: [1, 2] })
  const ask = (path, body) => go(path, { body }), ok = async (...a) => { const r = await ask(...a); assert.equal(r.status, 200, `${a[0]}: ${r.body}`); return r.json }
  const up = (name, body) => go('/api/upload', { body, headers: { 'X-File-Name': name } })
  assert.equal((await up('corner.stl', corner())).json.sliced, false)
  const { upload, sliced: is } = (await up('tag.3mf', data)).json // a phone may drop the .gcode
  assert.equal(is, true)
  assert.match((await ask('/api/prepare', { upload, printer: 'h3c', material: 'PETG', goal: 'everyday' })).body.toString(), /sliced already/)
  assert.deepEqual(await ok('/api/prints/sliced', { upload }), { job: null, plates: [1, 2] })
  const { job } = await ok('/api/prints/sliced', { upload, plate: 2 }), dir = join(home.tmp, 'out', job)
  const j = (await go('/api/jobs')).json.jobs.find((x) => x.job === job)
  assert.deepEqual([j.name, j.printer, j.material, j.size_mm, j.ready_sliced], ['tag plate 2', 'H3C', 'PETG', [40, 20, 3.6], true])
  assert.deepEqual([j.slice.print_time, j.slice.filament_g, j.slice.slicer], ['21m 6s', 3.41, 'OrcaSlicer 2.6.0-dev'])
  assert(readFileSync(join(dir, 'print.gcode.3mf')).equals(data) && existsSync(join(dir, 'preview.png')))
  const again = (await ok('/api/prints/sliced', { upload, plate: 1 })).job
  assert.notEqual(again, job)

  await ok('/api/print/request', { name: 'Big', job })
  const waits = async () => (await go('/api/jobs')).json.jobs.find((x) => x.job === job).waiting
  let w = await waits()
  assert.deepEqual(w.filaments.map((f) => f.slot), [[32, 0], [32, 1]])
  assert.match(w.warning, /can't check its settings/)
  await ok('/api/print/request', { name: 'Big', job, slots: { 1: [32, 0], 2: [32, 5] } })
  w = await waits()
  assert.match(w.warning, /not the color this file was sliced for/)
  assert.match((await ask('/api/print/request', { name: 'Big', job, slots: { 1: [32, 2] } })).body.toString(), /does not hold PETG/)
  assert.deepEqual([fake.got, files(fake)], [[], []]) // nothing so far
  await ok('/api/print/approve', { job, ticket: w.ticket })
  const [g] = fake.got, [[, sent]] = files(fake)
  assert(sent.equals(data))
  assert.deepEqual([g.param, g.ams_mapping, g.ams_mapping2], ['Metadata/plate_2.gcode', [28, 33], [{ ams_id: 32, slot_id: 0 }, { ams_id: 32, slot_id: 5 }]])
  assert.notEqual((await ask('/api/print/approve', { job, ticket: w.ticket })).status, 200)
  assert.equal(fake.got.length, 1)
  const { DatabaseSync } = await import('node:sqlite'), db = new DatabaseSync(home.places.db), rows = db.prepare("SELECT usage FROM prints WHERE state='expected'").all()
  db.close()
  assert.deepEqual(rows.flatMap((r) => JSON.parse(r.usage)), [{ slot: '32:0', grams: 2.97 }, { slot: '32:5', grams: 0.44 }])
  for (const [path, body] of [['/api/prepare', { job, printer: 'h3c', material: 'PETG', goal: 'everyday' }], ['/api/plates/start', { source: `print:${job}`, printer: 'h3c' }], ['/api/shelf/keep', { from: `print:${job}` }]])
    assert.match((await ask(path, body)).body.toString(), /printed as it is/, path)
})

test('one filament, another plate, and a file for the A1', async (t) => {
  const home = folder(t), app = new Asker(t, home), out = join(home.tmp, 'out')
  const keep = (o, name = 'x.gcode.3mf') => app.ask('pipeline.sliced', { path: home.write(name, sliced(o)), out }).then((r) => r.plan ?? r)
  const p = await keep({ printer: 'A1', used: [[3, 'PLA', '#FF0000FF', 5]], kinds: ['PETG', 'PETG', 'PLA'], bed: 'Cool Plate' })
  assert.deepEqual([p.printer, p.material, p.colors.length, p.colors[0].filament, p.filaments_in_file, p.name], ['A1', 'PLA', 1, 3, 3, 'x'])
  assert.match(p.warnings[0], /Cool Plate/)
  const q = await keep({ used: [[1, 'PLA', '#FFFFFF', 3], [2, 'PETG', '#101A50', 1]] })
  assert.deepEqual([q.material, q.job], ['PLA and PETG', 'x-2']) // the other x stays as it is
})

test('an agent and the terminal can ask, and only ask', { skip: built }, async (t) => {
  const { home, fake } = await big(t), h = await open(t, { home }), use = await h.agent(h.me), path = home.write('out/_uploads/tag.gcode.3mf', sliced())
  const said = async (name, args) => { const r = await use(name, args); return r.isError ? r.content[0].text : JSON.parse(r.content[0].text) }
  const plan = await said('print_sliced', { file: 'tag.gcode.3mf' })
  assert(plan.job === 'tag' && plan.colors.length === 2 && plan.links, JSON.stringify(plan))
  const r = await said('print_request', { job: plan.job, printer: 'Big', slots: { 1: [32, 5], 2: [32, 1] }, plate_is_ready: true })
  assert.match(r.status, /Waiting/)
  for (const { id } of (await h.me.ok('/api/account')).agents) await h.me.ok('/api/account/agent/allow', { id, what: 'prints', on: true })
  assert.match((await said('print_request', { job: plan.job, printer: 'Big', slots: { 1: [32, 5], 2: [32, 1] }, plate_is_ready: true })).status, /Waiting/) // also when it may start others by itself
  assert.deepEqual(fake.got, [])
  await h.s.stop()
  const run = (...a) => new Promise((done) => execFile(programs()[1], ['easy', ...a], { env: home.env }, (e, out, err) => done({ code: e?.code ?? 0, out: out && JSON.parse(out), err })))
  const made = await run('sliced', path, '--name', 'from here', '--out', join(home.tmp, 'cli'))
  assert.equal(made.code, 0, made.err)
  const asked = await run('request-print', join(home.tmp, 'cli', made.out.job), '--printer', 'Big', '--filament', '1=32,1', '--filament', '2=32,0')
  assert.equal(asked.code, 0, JSON.stringify(asked))
  assert.deepEqual(asked.out.filaments.map((f) => f.slot), [[32, 1], [32, 0]])
  assert.notEqual((await run('request-print', join(home.tmp, 'cli', made.out.job), '--printer', 'Big', '--filament', 'white')).code, 0)
  assert.deepEqual([fake.got, files(fake)], [[], []])
})
