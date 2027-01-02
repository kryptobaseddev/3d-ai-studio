// Optimizing a filament and a printer from start to end, on a simulated printer and with a slicer that only writes files. What a person would see is typed in.
import assert from 'node:assert/strict'
import { chmodSync, existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { CODE, FakePrinter, SERIAL } from './fakes/printer.mjs'
import { unzip } from './fakes/zip.mjs'
import { ROOT, engine, folder, until } from './kit.mjs'
import { BAMBU } from './tapes.mjs'

const skip = existsSync(BAMBU) ? false : 'needs the slicer\'s profiles'
const layers = Array.from({ length: 300 }, (_, i) => `; CHANGE_LAYER\n; Z_HEIGHT: ${((i + 1) * 0.2).toFixed(1)}\n; LAYER_HEIGHT: 0.2\n${i === 1 ? 'M104 S220 ; set nozzle temperature\n' : ''}G1 X${i}`).join('\n')

async function open(t, model = 'a1') {
  const home = folder(t), fake = await FakePrinter.start(join(home.tmp, 'printer'))
  t.after(() => fake.close())
  const log = join(home.tmp, 'slicer.log'), slicer = home.write('slicer', `#!/bin/sh\nexec "${process.execPath}" "${join(ROOT, 'tests/fakes/slicer.mjs')}" "$@"\n`)
  chmodSync(slicer, 0o755)
  const plan = home.write('plan.json', { log, runs: ['one color'], text: [`; total estimated time: 10m 0s\n${layers}\n`], info: '<config><plate><metadata key="index" value="1"/><filament id="1" type="PLA" used_g="5"/></plate></config>' })
  home.write('cfg/studio3d/bambu.json', { printers: { Small: { model, host: '127.0.0.1', serial: SERIAL, access_code: CODE, allow_start: true, ports: fake.ports } } })
  const go = await engine(t, home, { STUDIO3D_BAMBU: slicer, FAKE_SLICER: plan })
  const ok = async (path, body) => { const r = await go(path, body && { body }); assert.equal(r.status, 200, `${path}: ${r.body}`); return r.json }
  const no = async (path, body, words) => { const r = await go(path, { body }); assert(r.status >= 400, `${path} should fail`); assert.match(r.json.error, words) }
  const file = (id) => join(home.tmp, 'out/_optimize', `${id}.json`)
  return { home, fake, go, ok, no, file,
    gcode: (job) => unzip(readFileSync(join(home.tmp, 'out', job, 'print.gcode.3mf')))['Metadata/plate_1.gcode'].toString('latin1'),
    sliced: () => JSON.parse(readFileSync(log, 'utf8').trimEnd().split('\n').at(-1)),
    later: (id, seconds) => { const r = JSON.parse(readFileSync(file(id))); r.steps[r.at].started -= seconds; writeFileSync(file(id), JSON.stringify(r)) } }
}
const at = (run) => run.steps[run.at]
const SUNLU = { name: 'SUNLU PETG', material: 'PETG', color: '#FFFFFF' }

test('a filament is measured step by step, and later prints use what came out', { skip }, async (t) => {
  const s = await open(t)
  await s.no('/api/optimize/begin', { printer: 'Small', filament: { slot: [0, 0] } }, /which filament/)
  let r = await s.ok('/api/optimize/begin', { printer: 'Small', filament: SUNLU })
  assert.deepEqual(r.steps.map((x) => x.id), ['dry', 'heat', 'flow', 'fine', 'melt', 'strings', 'layer', 'size'])
  assert.equal(at(r).dry.temp_c > 40, true)
  const say = (step, answer) => s.ok('/api/optimize/answer', { id: r.id, step, answer })
  await s.no('/api/optimize/print', { id: r.id }, /nothing is printed/)
  r = await say('dry', {})
  await s.no('/api/optimize/answer', { id: r.id, step: 'dry', answer: {} }, /answered already/)
  await s.no('/api/optimize/answer', { id: r.id, step: 'heat', answer: { pick: 240 } }, /print the test first/)

  r = await s.ok('/api/optimize/print', { id: r.id })
  const { job, options } = at(r)
  assert.equal(at(r).state, 'made')
  const heats = [...s.gcode(job).matchAll(/^M104 S(\d+)$/gm)].map((m) => Number(m[1]))
  assert.deepEqual(heats, options.slice(1).map((o) => o.value), 'each floor after the first sets its own heat')
  assert.equal((await s.ok('/api/optimize/print', { id: r.id })).steps[1].job, job, 'asked twice, it is the same print')

  // a person starts it like any print; then it follows by itself
  const ask = await s.ok('/api/print/request', { name: 'Small', job, slot: [0, 1] })
  await s.ok('/api/print/approve', { job, ticket: ask.ticket })
  const look = () => s.ok(`/api/optimize/run?id=${r.id}`)
  assert.equal(at(await look()).state, 'printing')
  const title = at(await look()).title
  s.fake.push({ command: 'push_status', gcode_state: 'RUNNING', subtask_name: title, mc_percent: 40, mc_remaining_time: 20 })
  await until(async () => at(await look()).now?.progress_percent === 40)
  s.fake.push({ command: 'push_status', gcode_state: 'FINISH', subtask_name: title })
  await until(async () => at(await look()).now?.state === 'FINISH')
  assert.equal(at(await look()).state, 'printing', 'so soon, that is still the print before')
  s.later(r.id, 600)
  assert.equal(at(await look()).state, 'look')

  await s.no('/api/optimize/answer', { id: r.id, step: 'heat', answer: { pick: 999 } }, /one of those/)
  r = await say('heat', { pick: options[1].value })
  assert.match(r.said, new RegExp(`${options[1].value} °C`))
  const jobs = (await s.ok('/api/jobs')).jobs
  assert.equal(jobs.find((j) => j.job === job).hidden, true, 'a test that is over leaves My prints')

  // flow: the last tile asks for one more round from there, then the small steps
  r = await s.ok('/api/optimize/print', { id: r.id })
  assert(at(r).options.length >= 6)
  r = await say('flow', { pick: at(r).options.at(-1).value })
  assert.deepEqual([at(r).id, at(r).round, at(r).state], ['flow', 2, 'todo'])
  const first = (await s.ok('/api/optimize')).measured[0]
  assert.equal(first.filament, 'SUNLU PETG')
  r = await s.ok('/api/optimize/skip', { id: r.id })
  r = await s.ok('/api/optimize/print', { id: r.id })
  r = await say('fine', { pick: 0 })
  for (const step of ['melt', 'strings', 'layer', 'size']) { assert.equal(at(r).id, step); r = await s.ok('/api/optimize/skip', { id: r.id }) }
  assert.equal(r.over, true)

  // the next print in that filament has it, and another brand doesn't
  const of = (brand) => s.ok('/api/print-settings', { printer: 'a1', material: 'PETG', goal: 'everyday', brand, every: true, kind: 'filament' })
  const heat = async (brand) => Number(JSON.stringify(await of(brand)).match(/"key":"nozzle_temperature"[^}]*?"value":"?(\d+)/)?.[1])
  assert.equal(await heat('SUNLU PETG'), options[1].value)
  assert.notEqual(await heat(null), options[1].value)
  const key = (await s.ok('/api/optimize')).measured[0].key
  await s.ok('/api/optimize/measured/forget', { key })
  assert.deepEqual((await s.ok('/api/optimize')).measured, [])
})

test('a printer is measured, goes back a step when it must, and only a P1 prints the tower for corners', { skip }, async (t) => {
  const s = await open(t, 'p1s')
  let r = await s.ok('/api/optimize/begin', { printer: 'Small', with: { material: 'PLA' } })
  assert.deepEqual(r.steps.map((x) => x.id), ['setup', 'own', 'layer', 'size', 'reach', 'speed'])
  assert.equal(r.starts, false)
  assert(at(r).todo.some((x) => x.id === 'unpack') && !at(r).todo.some((x) => x.id === 'unpack-p2s'))
  const say = (step, answer) => s.ok('/api/optimize/answer', { id: r.id, step, answer })
  r = await say('setup', {})
  assert(at(r).measures.includes('vibration'))
  r = await say('own', {})
  assert((await s.ok('/api/care')).printers[0].tasks.find((x) => x.id === 'first-measure').last > 0)
  r = await s.ok('/api/optimize/print', { id: r.id })
  r = await s.ok('/api/optimize/printed', { id: r.id })
  assert.equal(at(r).state, 'look')
  r = await say('layer', { choice: 'uneven' })
  assert.equal(at(r).id, 'own')
  r = await say('own', {})
  r = await s.ok('/api/optimize/print', { id: r.id })
  r = await say('layer', { choice: 'good' })
  r = await s.ok('/api/optimize/print', { id: r.id })
  await s.no('/api/optimize/answer', { id: r.id, step: 'size', answer: { outside: 4, hole: 12, bottom: 40 } }, /far from/)
  r = await say('size', { outside: '40.1', hole: '11.8', bottom: '40.3' })
  const [m] = (await s.ok('/api/optimize')).measured
  assert.deepEqual([m.key, m.filament], ['p1s', null])
  r = await s.ok('/api/optimize/print', { id: r.id })
  await say('reach', { slope: 25, bridge: 40 })
  r = await s.ok('/api/optimize/begin', { printer: 'Small', filament: SUNLU, only: 'dynamics' })
  r = await s.ok('/api/optimize/print', { id: r.id })
  assert.equal([...s.gcode(at(r).job).matchAll(/^M900 K/gm)].length, at(r).options.length)
  await say('dynamics', { pick: 0.03 })
  // a usual print in it gets that number too, which the slicer leaves out
  s.home.write('out/uploads-none', '')
  await s.ok('/api/optimize/delete', { id: r.id })
  await s.no(`/api/optimize/skip`, { id: r.id }, /any more/)
  await s.no(`/api/optimize/skip`, { id: '../x' }, /any more/)
})

test('problems say what to try, and remember what helped; care knows what is due', { skip }, async (t) => {
  const s = await open(t)
  const { problems } = await s.ok('/api/problems?id=strings&model=a1'), [p] = problems
  assert.equal(p.steps[0].test, 'dry')
  await s.ok('/api/problems/tell', { problem: 'strings', step: p.steps[0].do, helped: true, printer: 'Small' })
  await s.no('/api/problems/tell', { problem: 'strings', step: 'pray', helped: true }, /one of its steps/)
  assert.deepEqual((await s.ok('/api/problems?id=strings')).problems[0].steps[0].helped, { yes: 1, no: 0 })
  const all = (await s.ok('/api/problems?model=a1')).problems
  assert(!all.find((x) => x.id === 'blobs').steps.some((x) => x.test === 'dynamics'), 'an A1 measures that itself')
  const before = (await s.ok('/api/care')).printers[0]
  assert(before.due === 0 && before.tasks.some((x) => x.id === 'oil-a') && !before.tasks.some((x) => x.id === 'rods'))
  await s.ok('/api/care/done', { printer: 'Small', task: 'oil-a' })
  const file = join(s.home.config, 'care.json'), c = JSON.parse(readFileSync(file))
  c.Small['oil-a'] -= 31 * 86400
  writeFileSync(file, JSON.stringify(c))
  assert.equal((await s.ok('/api/care?printer=Small')).printers[0].due, 1)
})
