// Uses a finished image the way a person does, and stops with an error at the first thing that doesn't work.
//
//     node docker/check.mjs ghcr.io/kryptobaseddev/bambuly:latest
//
// It starts its own container on its own port with its own empty data, locked down like compose.yaml, and removes them afterwards.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as rest } from 'node:timers/promises'

const IMAGE = process.argv[2], NAME = 'bambuly-check', VOLUME = 'bambuly-check-data', PORT = 8799, BASE = `http://127.0.0.1:${PORT}`
const ME = { name: 'Check', email: 'check@example.com', password: 'correct horse battery' }
const SHELF = mkdtempSync(join(tmpdir(), 'bambuly-check-')) // stands for the NAS's folder of models
let cookie = ''

function docker(args, ok = true) {
  const r = spawnSync('docker', args, { encoding: 'utf8', maxBuffer: 1 << 28 })
  if (ok && r.status !== 0) throw new Error(`docker ${args[0]}: ${(r.stderr ?? String(r.error)).trim()}`)
  return `${r.stdout ?? ''}${r.stderr ?? ''}`.trim()
}

async function send(path, { body, name = '', wait = 300 } = {}) {
  const bytes = body instanceof Uint8Array
  const r = await fetch(BASE + path, { method: body === undefined ? 'GET' : 'POST', body: bytes || body === undefined ? body : JSON.stringify(body), signal: AbortSignal.timeout(wait * 1000),
    headers: { Origin: BASE, 'X-App': '1', Cookie: cookie, 'X-File-Name': name, 'Content-Type': bytes ? 'application/octet-stream' : 'application/json' } })
  const got = Buffer.from(await r.arrayBuffer())
  if (!r.ok) throw new Error(`FAILED ${path}: ${r.status} ${got.subarray(0, 400)}`)
  return { got, headers: r.headers }
}
const ask = async (path, body, name) => { const { got } = await send(path, { body, name }); return got.length ? JSON.parse(got) : {} }
const fetched = async (path) => (await send(path)).got

async function start() {
  docker(['run', '-d', '--name', NAME, '-p', `127.0.0.1:${PORT}:8765`, '-v', `${VOLUME}:/data`, '-v', `${SHELF}:/library/models:ro`, '-e', 'STUDIO3D_MODELS_NAME=/nas/models',
    '-e', 'STUDIO3D_TEMPLATES_NAME=', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges:true', IMAGE])
  for (const began = Date.now(); Date.now() - began < 90_000; await rest(500)) {
    try { return JSON.parse((await send('/health', { wait: 3 })).got) } catch { /* not up yet */ }
  }
  throw new Error(`the app did not start:\n${docker(['logs', NAME], false).slice(-3000)}`)
}

function box(x, y, z) {
  const p = Array.from({ length: 8 }, (_, i) => [x * (i & 1), y * ((i >> 1) & 1), z * (i >> 2)])
  return [[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]].map((f) => f.map((i) => p[i]))
}
function stl(faces) {
  const out = Buffer.alloc(84 + faces.length * 50)
  out.writeUInt32LE(faces.length, 80)
  faces.forEach((f, i) => f.flat().forEach((v, k) => out.writeFloatLE(v, 84 + i * 50 + 12 + k * 4)))
  return out
}
const step = (what) => console.log(`ok  ${what}`)

async function main() {
  step(`starts, build ${(await start()).build}`)
  const { headers } = await send('/api/auth/sign-up/email', { body: ME })
  cookie = headers.getSetCookie().map((c) => c.split(';')[0]).join('; ')
  assert(cookie, 'no sign-in cookie')
  step('makes an account and signs in')

  for (const page of ['/', '/prints', '/tools', '/printers', '/spools', '/find', '/settings', '/tools/name_sign']) assert((await fetched(page)).includes('<html'), page)
  step('shows every screen')

  const made = await ask('/api/tools/make', { tool: 'name_sign', params: { text: 'Ada' } })
  assert(made.upload && made.files)
  const rack = await ask('/api/tools/make', { tool: 'key-rack', params: {} })
  assert((await fetched(`/api/tools/file?name=${rack.name}&file=${rack.files.step}`)).toString().startsWith('ISO-10303-21'))
  const plate = await ask('/api/plates/start', { source: `design:${made.name}`, printer: 'h3c' })
  const painted = await ask('/api/plates/ready', { id: plate.id })
  step('makes a template, saves one as STEP, and slices one in its two colors from the build plate')

  const up = await ask('/api/upload', stl(box(30, 20, 10)), 'block.stl')
  chmodSync(SHELF, 0o755)
  writeFileSync(join(SHELF, 'shelf block.stl'), stl(box(12, 12, 12)))
  const { files } = await ask('/api/library?q=shelf')
  assert.equal(files.length, 1)
  assert((await ask('/api/library/use', { path: files[0].path })).upload)
  const places = Object.fromEntries((await ask('/api/storage')).places.map((p) => [p.id, p]))
  assert(places.data.ready && places.models.ready && places.models.name === '/nas/models' && !places.templates.set, JSON.stringify(places))
  step('uses a model from a folder of the NAS')

  const goal = Object.keys((await ask('/api/home')).goals)[0], jobs = [painted.job]
  for (const [printer, material] of [['H3C', 'PETG'], ['A1', 'PLA']]) {
    for (const upload of [up.upload, made.upload]) {
      const j = await ask('/api/prepare', { upload, printer, material, goal, fins: true, brand: null })
      assert(j.slice.sliced, `${printer}: ${j.slice.reason}`)
      assert((await fetched(`/files/${j.job}/print.gcode.3mf`)).length > 10_000)
      jobs.push(j.job)
      step(`slices for the ${printer} in ${material}, takes ${j.slice.print_time}, uses ${j.slice.filament_g} g`)
    }
  }
  await ask('/api/spools')
  const { settings } = await ask('/api/print-settings', { printer: 'h3c', material: 'PETG', goal: 'everyday', every: true })
  assert(settings.length > 300)
  step('lists filament and print settings')

  const inside = docker(['exec', NAME, 'sh', '-c', 'cat /proc/[0-9]*/comm; id -u; command -v ffmpeg; command -v node; command -v python3 uv; find /usr/bin /usr/local /opt -name "python*"; find /app -name "*.py"; true']).split('\n')
  assert(inside.includes('studio3d'), "the app's server should be the Rust one")
  assert(inside.includes('1000'), 'it runs as the wrong user')
  assert(['ffmpeg', 'node'].every((p) => inside.some((l) => l.endsWith(`/${p}`))), 'ffmpeg or node is missing')
  // Blender runs these itself, in the Python it brings along. They, the example scripts and the words scripts may use are text to us.
  const stray = inside.filter((l) => /python|\/uv$|\.py$/.test(l) && !/^\/app\/(harness\/studio3d\/maker\/engines|examples|rust\/script\/src)\//.test(l))
  assert.deepEqual(stray, [], 'there should be no Python in the image')
  const code = 'import numpy as np\nresult = box(*np.array([20, 10, 5])) - cylinder(9, d=4)'
  assert(JSON.parse(docker(['exec', '-w', '/tmp', NAME, 'studio3d', 'run-script', '--code', code])).ok)
  step('runs the Rust server as an ordinary user, with its helpers and no Python, and runs a model script')

  docker(['rm', '-f', NAME])
  await start()
  assert.deepEqual((await ask('/api/jobs')).jobs.map((j) => j.job).sort(), [...new Set(jobs)].sort())
  await ask('/api/auth/sign-in/email', ME)
  step('keeps the account, sign-in and prints when the container is replaced, as in an update')

  const health = () => docker(['inspect', '-f', '{{.State.Health.Status}}', NAME])
  for (let n = 0; health() !== 'healthy'; n++) {
    assert(n < 40, 'Docker does not see it as healthy')
    await rest(1000)
  }
  const began = Date.now()
  docker(['stop', '-t', '20', NAME])
  assert(Date.now() - began < 15_000, 'it had to be killed')
  assert.deepEqual(docker(['logs', NAME]).split('\n').filter((l) => /Traceback|Error:|panicked/.test(l)), [])
  step('reports healthy, stops cleanly, and logs no errors')
}

const clear = () => { docker(['rm', '-f', NAME], false); docker(['volume', 'rm', VOLUME], false) }
try {
  assert(IMAGE, 'say which image')
  clear()
  await main()
  console.log('everything works')
} catch (e) {
  console.error(docker(['logs', '--tail', '40', NAME], false))
  console.error(e)
  process.exitCode = 1
} finally {
  rmSync(SHELF, { recursive: true, force: true })
  clear()
}
