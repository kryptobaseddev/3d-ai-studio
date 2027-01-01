// What the app makes and measures: all design tools, shapes of recipes, every kind of model file, mending, support fins and the check. models.br holds
// for each sample what was asked, with its files, and the sizes that came out when the results were known to be right. MODELS_ACCEPT=1 writes down the new ones.
import { execFile } from 'node:child_process'
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { after, test } from 'node:test'
import { promisify } from 'node:util'
import { measure } from './fakes/solids.mjs'
import { Asker, ROOT, folder } from './kit.mjs'
import { load, programs, save } from './tapes.mjs'

const AT = join(ROOT, 'tests/models.br'), all = load(AT), run = promisify(execFile), accept = Boolean(process.env.MODELS_ACCEPT), DATA = join(ROOT, 'harness/studio3d')
const PARAMS = [{ name: 'w', type: 'number', min: 1, max: 99, default: 24 }, { name: 'name', type: 'text', max: 20, default: 'Ada' }, { name: 'kind', type: 'text', max: 20, default: 'star' }, { name: 'big', type: 'bool', default: true }].map((p) => ({ label: p.name, ...p }))

/** The same, give or take a little in numbers. `off`: how much, as a share. A room inside a model and an outline from a picture are found on a grid. */
function differs(was, is, off, at = '') {
  if (typeof was === 'number' && typeof is === 'number') return Math.abs(was - is) <= Math.max(0.03, off * Math.abs(was)) || Object.is(was, is) ? null : `${at}: ${was}, now ${is}`
  if (was && is && typeof was === 'object' && typeof is === 'object') {
    for (const k of new Set([...Object.keys(was), ...Object.keys(is)])) { const d = differs(was[k], is[k], off, `${at}.${k}`); if (d) return d }
    return null
  }
  return was === is ? null : `${at}: ${JSON.stringify(was)}, now ${JSON.stringify(is)}`
}
const sizes = (dir, made) => (made?.stl ? { stl: measure(readFileSync(join(dir, made.stl))) } : {})
const wrong = (e) => { if (!e.kind) throw e; return { wrong: e.message.replace(/\/tmp\/\S+/g, 'FILE').replace(/(SVG could not be read).*/, '$1') } }
const given = (v, files) => (typeof v === 'string' && v.startsWith('@') ? join(files, v.slice(1)) : Array.isArray(v) ? v.map((x) => given(x, files)) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, given(x, files)])) : v)

const DO = {
  async tool(s, a, files, out) {
    try {
      const { dir, params, name, files: made, ...r } = await a.ask('core.make', { tool_id: s.tool, params: given(s.given, files), out })
      return { ...r, made, ...(dir ? sizes(dir, made) : {}) }
    } catch (e) { return wrong(e) }
  },
  async recipe(s, a, files, out) {
    try {
      const got = await a.ask('templates.save', { name: 'Mine', blurb: '', keywords: '', source: '', recipe: s.recipe, params: PARAMS, group: 'home' }), id = got.id ?? got
      const { dir, notes, warnings, parts, files: f } = await a.ask('core.make', { tool_id: id, params: {}, out })
      await a.ask('templates.delete', { tid: id })
      return { notes, warnings, parts, step: Boolean(f.step), ...sizes(dir, f) }
    } catch (e) { return wrong(e) }
  },
  async shape(s, a, files) {
    const fins = s.shape === 'fins' ? { node: process.execPath, script: join(DATA, 'easy/vendor/support-fins.mjs'), names: join(DATA, 'data/fin_settings.json') } : {}
    const r = await a.say({ shape: s.shape, files: s.models.map((f) => join(files, f)), given: { ...s.given, ...fins } })
    return r.wrong ? wrong({ kind: 'value', message: r.wrong }) : r
  },
  async check(s, a, files) {
    const r = await run(programs()[1], ['validate', join(files, s.models[0]), ...s.args], { env: a.home.env }).catch((e) => e)
    const { path, file, mesh, stl, ...said } = JSON.parse(r.stdout)
    return said
  },
}
const kind = (s) => (s.tool ? 'tool' : s.recipe !== undefined ? 'recipe' : s.shape ? 'shape' : 'check')
const ROUGH = new Set(['hollow_model', 'make_wearable']), TITLES = { tool: 'every design tool', recipe: 'every shape a recipe can have, and what is wrong with a bad one', shape: 'model files, measuring, mending, laying and support fins', check: 'the check before printing' }

for (const k of Object.keys(TITLES)) test(TITLES[k], { concurrency: true }, async (t) => {
  const todo = all.filter((s) => kind(s) === k).map((s, n) => ({ s, n })), bad = []
  await Promise.all([0, 1, 2, 3].map(async () => {
    const home = folder(t), files = join(home.tmp, 'files'), a = new Asker(t, home)
    mkdirSync(files)
    for (let next; (next = todo.shift());) {
      const { s, n } = next, out = join(home.tmp, `out${n}`), text = JSON.stringify(s)
      for (const [name, b] of s.files) if (text.includes(name)) writeFileSync(join(files, name), b)
      const is = JSON.parse(JSON.stringify(await DO[k](s, a, files, out)))
      rmSync(out, { recursive: true, force: true })
      if (accept) { s.is = is; continue }
      const off = ROUGH.has(s.tool) ? 0.05 : /rebuilt/.test(JSON.stringify(s.is)) ? 0.06 : 2e-3, d = differs(s.is, is, off)
      if (d) bad.push(`${s.tool ?? s.shape ?? JSON.stringify(s.recipe ?? s.args)} (${n}) ${d}`)
    }
  }))
  if (bad.length) throw new Error(`${bad.length} of them:\n${bad.join('\n').slice(0, 4000)}`)
})
if (accept) after(() => save(AT, all))
