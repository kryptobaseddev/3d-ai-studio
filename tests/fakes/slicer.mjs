// A slicer that only writes down how it was called, and then does what the file named in FAKE_SLICER says.
import { spawn } from 'node:child_process'
import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs'
import { basename } from 'node:path'
import { unzip, zip } from './zip.mjs'

const a = process.argv.slice(2), json = (p) => JSON.parse(readFileSync(p)), get = (k) => a[a.indexOf(k) + 1], wait = () => new Promise((r) => setTimeout(r, 60_000))
const plan = json(process.env.FAKE_SLICER), n = existsSync(plan.log) ? readFileSync(plan.log, 'utf8').trimEnd().split('\n').length : 0
const [machine, process_] = get('--load-settings').split(';').map(json), filaments = get('--load-filaments').split(';').map(json), model = readFileSync(a.at(-1))
const parts = a.at(-1).endsWith('3mf') ? [...unzip(model)['Metadata/model_settings.config'].toString().matchAll(/"extruder" value="(.*?)"/g)].map((m) => m[1]) : ''
const here = process.cwd()
appendFileSync(plan.log, `${JSON.stringify([a.map((x) => (x.includes('/') && !x.includes(';') ? basename(x) : x.replaceAll(here, ''))), here, machine, process_, filaments, parts])}\n`)
console.log('said')
console.error(plan.err ?? '')
const how = plan.runs[Math.min(n, plan.runs.length - 1)]
if (how === 'hang') {
  const child = spawn('sleep', ['60'])
  writeFileSync(`${plan.log}.pid`, String(child.pid))
  await wait()
}
if (how === 'memory') { process.kill(process.pid, 'SIGKILL'); await wait() }
if (how === 'nothing') process.exit(3)
const files = { 'Metadata/plate_1.gcode.md5': 'x', 'Metadata/slice_info.config': plan.info }
if (how !== 'no gcode') files['Metadata/plate_1.gcode'] = Buffer.concat([Buffer.from(plan.text[Math.min(n, plan.text.length - 1)]), Buffer.from([255])])
if (how !== 'one color') {
  const at = ['x', 'y'].map((k) => Number((process_[`wipe_tower_${k}`] ?? ['0'])[0]))
  files['Metadata/plate_1.json'] = JSON.stringify({ bbox_objects: [{ name: 'wipe_tower', bbox: [...at, at[0] + how, at[1] + how / 2] }] })
}
writeFileSync(get('--export-3mf'), zip(files))
