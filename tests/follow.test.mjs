// Following the printers while the app runs: the real loop on the real connection, against a simulated printer. What a single report leads to is in the recorded tests.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { CODE, FakePrinter, SERIAL, a1Report, spool } from './fakes/printer.mjs'
import { Asker, folder, rest, until } from './kit.mjs'

async function followed(t, report) {
  const home = folder(t), fake = await FakePrinter.start(join(home.tmp, 'printer')), app = new Asker(t, home), said = []
  t.after(() => fake.close())
  fake.report = { ...a1Report(), gcode_state: 'RUNNING', subtask_name: 'tag', mc_percent: 40, ...report }
  await app.ask('printer.save_printer', { name: 'Small', model: 'a1', host: '127.0.0.1', serial: SERIAL, access_code: CODE, allow_start: true })
  const file = join(home.config, 'bambu.json'), { readFileSync, writeFileSync } = await import('node:fs'), c = JSON.parse(readFileSync(file))
  c.printers.Small.ports = fake.ports
  writeFileSync(file, JSON.stringify(c))
  await app.ask('notices.begin')
  return {
    home, fake, app, said,
    /** Takes what the loop has to say until it is so. */
    async watch(ok, seconds = 30) { await until(async () => { said.push(...await app.ask('track._watch', { name: 'Small', away: 0 })); return ok() }, seconds, () => JSON.stringify(said)) },
    heard: (code) => said.some(([c]) => c === code),
    prints() {
      const db = new DatabaseSync(join(home.config, 'spools.db'), { timeout: 20_000 }), all = db.prepare('select title, state, pct from prints order by id').all()
      db.close()
      return all.map((r) => [r.title, r.state, r.pct])
    },
  }
}

test('a print is followed from start to end', { concurrency: true }, async (t) => { // reports are looked at every ten seconds, so this takes a while
  const roll = spool(0, 'PLA', '000000FF', { tray_uuid: 'AB'.repeat(16), remain: 34, remain_g: 340, tray_weight: '1000', tray_sub_brands: 'PLA Basic' })
  const s = await followed(t, { ams: { ams: [{ id: '0', tray: [roll] }] }, layer_num: 9 })
  await s.watch(() => s.said.length >= 3)
  assert.deepEqual(s.said.map(([c]) => c), ['printer.connected', 'prints.started', 'prints.report'])
  assert(s.said.every(([, f]) => f.printer === 'Small'))
  assert.deepEqual(s.prints(), [['tag', 'running', 40]])
  assert.deepEqual((await s.app.ask('store.overview', { material: null, need_g: null, archived: false })).spools.map((r) => r.left_g), [340])
  assert.equal(s.fake.logins.length, 1) // one connection, shared
  s.fake.push({ command: 'push_status', gcode_state: 'FINISH', mc_percent: 100 })
  await s.watch(() => s.heard('prints.finished'))
  assert.deepEqual(s.prints(), [['tag', 'done', 100]])
  assert.deepEqual((await s.app.ask('notices.waiting')).map((n) => [n.kind, n.title, n.printer]), [['finished', 'tag', 'Small']])
  await s.app.ask('track._unwatch', { name: 'Small' })
  s.fake.push({ command: 'push_status', gcode_state: 'RUNNING', subtask_name: 'lid', mc_percent: 1 })
  await rest(1500)
  assert.equal(s.prints().length, 1) // stopped is stopped
})

test('a printer that goes away', { concurrency: true }, async (t) => {
  const s = await followed(t)
  await s.watch(() => s.heard('prints.started'))
  s.fake.close()
  await s.app.ask('printer.close_all')
  await s.watch(() => s.heard('printer.lost'), 50)
  await s.watch(async () => (await s.app.ask('notices.waiting')).map((n) => n.kind).join() === 'lost')
  assert(!JSON.stringify(s.said).includes('127.0.0.1'))
})
