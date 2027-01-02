// The build plate: settings and layers for one model, painted supports and seams, several plates, and fins. What else it does is in the recorded tests.
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { box, stl } from './fakes/solids.mjs'
import { unzip, zip } from './fakes/zip.mjs'
import { Asker, ROOT, folder, says } from './kit.mjs'
import { BAMBU } from './tapes.mjs'

const it = (name, go) => test(name, { concurrency: true, skip: existsSync(BAMBU) ? false : "needs Bambu Studio's settings" }, go)
const no = (did, words) => assert.rejects(did, says('value', words))

async function plate(t, { file = 'tower.stl', body = stl(box(20, 20, 40, [-10, -10, -20])) } = {}) {
  const home = folder(t), a = new Asker(t, home), out = home.tmp, ask = (what, more) => a.ask(`plate.${what}`, { out, ...more })
  mkdirSync(join(out, '_uploads'), { recursive: true })
  const put = (name, b) => writeFileSync(join(out, '_uploads', name), b)
  put(file, body)
  const start = (f) => ask('start', { source: `file:${f}`, printer: 'h3c' }), first = await start(file), id = first.id
  return { a, out, id, first, put, start, on: (p, ...ops) => ask('change', { id: p, ops }), shown: (p = id) => ask('shown', { id: p }), change: (...ops) => ask('change', { id, ops }), slice: () => ask('_to_slice', { id, changes: null }) }
}

it('settings for one model', async (t) => {
  const { change } = await plate(t), [a, b] = (await change({ do: 'copy' })).objects.map((o) => o.id)
  const one = (await change({ do: 'settings', object: a, process: { wall_loops: 5, sparse_infill_density: '80%' } })).objects
  assert.deepEqual(one[0].settings, { wall_loops: '5', sparse_infill_density: '80%' })
  assert(b && !Object.keys(one[1].settings ?? {}).length)
  await no(change({ do: 'settings', object: a, process: { travel_speed: 300 } }), /whole print/)
  await no(change({ do: 'settings', object: a, process: { wall_loops: 900 } }), /from 0 to/)
  assert.equal((await change({ do: 'copy', object: a })).objects.at(-1).settings.wall_loops, '5') // a copy takes them along
  assert.deepEqual((await change({ do: 'settings', object: a, process: { wall_loops: null } })).objects[0].settings, { sparse_infill_density: '80%' })
})

it('supports and seams are painted like colors', async (t) => {
  const { change } = await plate(t), part = (o) => o.parts[0]
  const p = part((await change({ do: 'supports', mark: 'here', where: { side: 'front' } }, { do: 'seam', mark: 'avoid', where: { side: 'back' } })).objects[0])
  assert(p.supports && p.seam && !p.paint)
  const halves = (await change({ do: 'cut', axis: 'z', at: 20, keep: 'both' })).objects
  assert(halves.length === 2 && halves.every((h) => part(h).supports && part(h).seam))
  const gone = part((await change({ do: 'supports', object: halves[0].id, mark: 'none', where: { all: true } })).objects[0])
  assert(!gone.supports && gone.seam)
  await no(change({ do: 'seam', object: halves[0].id, mark: 'sideways', where: { all: true } }), /mark/)
})

it('the slicer gets all of it', async (t) => {
  const { change, slice } = await plate(t), a = (await change({ do: 'copy' })).objects[0].id
  await change({ do: 'settings', object: a, process: { wall_loops: 5 } }, { do: 'supports', object: a, mark: 'here', where: { side: 'front' } })
  const made = await slice()
  assert.deepEqual(made.objects, [{ process: { wall_loops: '5' }, supports: true }, { process: {}, supports: false }])
  const text = Object.entries(unzip(readFileSync(made.path))).filter(([n]) => n.endsWith('.model')).map(([, b]) => b).join('')
  assert(/paint_supports="4/.test(text) && !text.includes('paint_seam'))
})

it('small gaps in the paint', async (t) => {
  const { change } = await plate(t), paint = async (...ops) => (await change(...ops)).objects[0].parts[0].paint ?? null
  const [x, y] = (await change({ do: 'rename', name: 'tower' })).objects[0].at, spot = (radius, color) => ({ do: 'paint', color, where: { at: [x, y, 40], radius } })
  const whole = await paint(spot(5, '#0000ff')), holed = await paint(spot(1, 'none'))
  assert.notDeepEqual(holed, whole)
  assert.deepEqual(await paint({ do: 'gaps', mm2: 0.5 }), holed)
  const filled = await paint({ do: 'gaps', mm2: 6 })
  assert(filled)
  assert.notDeepEqual(filled, holed)
  assert(!(await paint({ do: 'gaps', mm2: 500 })))
})

it('layers that follow the shape', async (t) => {
  const { change, slice } = await plate(t), a = (await change({ do: 'copy' })).objects[0].id
  const made = (await change({ do: 'layers', object: a, how: 'both' })).objects
  assert(made[0].layers === 'both' && !made[1].layers)
  await no(change({ do: 'layers', object: a, how: 'odd' }), /even, smooth/)
  assert.equal((await change({ do: 'copy', object: a })).objects.at(-1).layers, 'both')
  assert.deepEqual((await slice()).objects.map((o) => o.layers ?? null), ['both', null, 'both'])
  assert(!(await change({ do: 'layers', object: a, how: 'even' })).objects[0].layers)
})

it('several plates for one thing', async (t) => {
  const { change, on, shown } = await plate(t), [a, b] = (await change({ do: 'copy' }, { do: 'color', object: 'tower', color: '#ff0000' })).objects.map((o) => o.id)
  const first = await change({ do: 'paint', object: b, color: '#0000ff', where: { side: 'top' } }, { do: 'send', object: b, to: 'new' })
  assert.deepEqual(first.plates.map((p) => [p.number, p.models]), [[1, 1], [2, 1]])
  assert.equal(first.objects.length, 1)
  const two = await shown(first.plates[1].id)
  assert(two.objects[0].id === b && two.name.endsWith(', plate 2'))
  // colors keep what they look like where the numbers differ
  await on(two.id, { do: 'color', object: b, color: '#00ff00' }, { do: 'send', object: b, to: 1 })
  const now = await shown()
  assert.deepEqual(Object.fromEntries(now.objects.map((o) => [o.id, now.colors[o.parts[0].color - 1].color])), { [a]: '#ff0000', [b]: '#00ff00' })
  await no(change({ do: 'send', object: a, to: 9 }), /number of another plate/)
  await no(change({ do: 'send', object: a, to: 2 }, { do: 'explode' }), /./) // all or nothing, also on the other plate
  assert.deepEqual((await shown()).plates.map((p) => p.models), [2, 0])
})

it('what finds no place goes to more plates', async (t) => {
  const { change } = await plate(t), big = (await change({ do: 'add', source: 'file:tower.stl' })).objects.map((o) => ({ do: 'size', object: o.id, mm: [200, 200, null] }))
  await no(change(...big, { do: 'arrange' }), /not everything fits/)
  assert.deepEqual((await change(...big, { do: 'arrange', more_plates: true })).plates.map((p) => p.models), [1, 1])
  await no(change({ do: 'size', mm: [400, 400, null] }, { do: 'arrange', more_plates: true }), /too big/)
})

it('a file with several plates', async (t) => {
  const { change, slice, put, start } = await plate(t)
  await change({ do: 'copy' })
  const all = unzip(readFileSync((await slice()).path)), ids = [...String(all['3D/3dmodel.model']).matchAll(/<item objectid="(\d+)"/g)].map((m) => m[1]), name = 'Metadata/model_settings.config'
  const each = ids.map((o, i) => `<plate><metadata key="plater_id" value="${i + 1}"/><model_instance><metadata key="object_id" value="${o}"/></model_instance></plate>`).join('')
  put('two.3mf', zip({ ...all, [name]: String(all[name]).replace('</config>', `${each}</config>`) }))
  const p = await start('two.3mf')
  assert.deepEqual(p.plates.map((x) => x.models), [1, 1])
  assert.equal(p.objects.length, 1)
})

it('fins stand under each model, wherever it stands and however it is turned', async (t) => {
  const { a, out, id, change, slice } = await plate(t, { file: 'arm.stl', body: stl([...box(10, 20, 30, [-5, -10, -15]), ...box(50, 20, 5, [-25, -10, 14.9])]) }), data = join(ROOT, 'harness/studio3d')
  await change({ do: 'turn', axis: 'z', degrees: 30 })
  const made = await slice()
  const { plan } = await a.ask('pipeline.prepare_plate', { path: made.path, filaments: made.filaments, printer: 'h3c', goal: 'everyday', name: 'arm', out, fins: true, do_slice: false,
    node: process.execPath, script: join(data, 'easy/vendor/support-fins.mjs'), names: join(data, 'data/fin_settings.json') })
  assert(plan.fins.fins > 0 && plan.notes.some((n) => n.includes('snap-off')), String(plan.notes))
  const file = join(out, plan.job, 'plate.3mf')
  assert.equal(String(unzip(readFileSync(file))['Metadata/model_settings.config']).split('Snap-off fins').length, 2)
  const size = (f) => a.say({ shape: 'open', files: [f], given: {} }), [both, alone] = [await size(file), await size(made.path)]
  assert(both.volume > alone.volume, `${JSON.stringify(both)} ${JSON.stringify(alone)}`)
  const near = (x, y, off) => assert(Math.abs(x - y) < off, `${x} ${y}`)
  near(both.low[2], 0, 0.01)
  near(both.high[2], alone.high[2], 0.01)
  for (const i of [0, 1]) { near(both.low[i], alone.low[i], 4); near(both.high[i], alone.high[i], 4) }
})

it('a snap joint gets fins under its pin, and none in the hole', async (t) => {
  const { a, out, change, slice } = await plate(t, { file: 'bar.stl', body: stl(box(32, 16, 14)) }), data = join(ROOT, 'harness/studio3d')
  await change({ do: 'cut', axis: 'x', at: 16, keep: 'both', joint: 'snap' })
  const made = await slice()
  const { plan } = await a.ask('pipeline.prepare_plate', { path: made.path, filaments: made.filaments, printer: 'h3c', goal: 'everyday', name: 'bar', out, fins: true, do_slice: false,
    node: process.execPath, script: join(data, 'easy/vendor/support-fins.mjs'), names: join(data, 'data/fin_settings.json') })
  const config = String(unzip(readFileSync(join(out, plan.job, 'plate.3mf')))['Metadata/model_settings.config'])
  assert.equal(config.split('Snap-off fins').length, 2, 'only the half with the pin has fins')
  assert(!config.includes('enable_support'), 'and no supports either')
})

it('a brim touches at points only, and short bridges get nothing below them', async (t) => {
  const { a, out, put, change, slice } = await plate(t, { file: 'post.stl', body: stl(box(8, 8, 60)) }), data = join(ROOT, 'harness/studio3d')
  put('low.stl', stl(box(30, 30, 10)))
  const [post, low] = (await change({ do: 'add', source: 'file:low.stl' })).objects.map((o) => o.id)
  const ready = async (more = {}) => {
    const made = await slice()
    const { plan } = await a.ask('pipeline.prepare_plate', { path: made.path, filaments: made.filaments, objects: made.objects, printer: 'h3c', goal: 'everyday', name: 'post', out, fins: true, do_slice: false,
      node: process.execPath, script: join(data, 'easy/vendor/support-fins.mjs'), names: join(data, 'data/fin_settings.json'), ...more })
    return { plan, each: String(unzip(readFileSync(join(out, plan.job, 'plate.3mf')))['Metadata/model_settings.config']).split('<object').slice(1) }
  }
  const first = await ready()
  assert(first.each[0].includes('Peel-off brim') && first.each[0].includes('key="brim_type" value="no_brim"'), 'the tall one has ours, and not the solid one')
  assert(!first.each[1].includes('brim'), 'the low one needs none')
  assert(first.plan.notes.some((n) => /Peel it off/.test(n)))
  await change({ do: 'settings', object: low, process: { brim_type: 'outer_only' } }, { do: 'settings', object: post, process: { brim_type: 'no_brim' } })
  const second = await ready()
  assert(!second.each[0].includes('Peel-off') && second.each[1].includes('Peel-off'), 'what a person chose goes first')
  const solid = await ready({ changes: { fins: { brim_points: '0' } } })
  assert(!solid.each.join().includes('Peel-off') && solid.each[1].includes('outer_only'), 'and it can be solid')
})

it('a print in one color gets that brim by itself too', async (t) => {
  const { a, out, put } = await plate(t), data = join(ROOT, 'harness/studio3d')
  put('post.stl', stl(box(8, 8, 60))), put('low.stl', stl(box(30, 30, 10)))
  const brim = async (name) => {
    const { plan } = await a.ask('pipeline.prepare', { path: join(out, '_uploads', `${name}.stl`), material: 'PETG', printer: 'h3c', goal: 'everyday', name, out, orient: false, do_slice: false,
      node: process.execPath, script: join(data, 'easy/vendor/support-fins.mjs'), names: join(data, 'data/fin_settings.json') })
    const made = existsSync(join(out, plan.job, 'print-brim.3mf'))
    assert.equal(plan.notes.some((n) => /Peel it off/.test(n)), made)
    return made
  }
  assert(await brim('post'), 'the tall one')
  assert(!(await brim('low')), 'the low one needs none')
})
