// Rebuild harness/studio3d/spools/catalog/{sunlu,elegoo,bambu-lab}.json from two open databases (both MIT).
//
//     git clone --depth 1 https://github.com/SimplyPrint/open-filament-database /tmp/ofd
//     git clone --depth 1 https://github.com/Donkie/SpoolmanDB /tmp/sdb
//     node scripts/build_filament_catalog.mjs /tmp/ofd /tmp/sdb
//
// The first has the barcodes; the second fills in colors it lacks. Corrections never go in the built files:
// put them in catalog/fixes.json, which has the same shape, wins, and is left alone here.
// --facts FILE also writes each line's temperatures and drying, as the makers give them.
import { readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { byText, load, row } from './rows.mjs'

const OUT = fileURLToPath(new URL('../harness/studio3d/spools/catalog', import.meta.url))
const BRANDS = { // file: name, folder, SpoolmanDB file, usual empty spool
  sunlu: ['SUNLU', 'sunlu', 'sunlu', 189], elegoo: ['ELEGOO', 'elegoo', 'elegoo', 153], 'bambu-lab': ['Bambu Lab', 'bambu_lab', 'bambulab', 250],
}
const SKIP = ['PEEK', 'PCL'] // not for these printers
const EXTRA = { // SpoolmanDB's "pattern|material": our line, where it adds colors or a whole line
  sunlu: { 'Lite {color_name}|PLA': 'PLA Lite', 'Anti-string {color_name}|PLA': 'Anti-string PLA', 'Lightweight {color_name}|PLA': 'Lightweight PLA', '{color_name}|ABS-GF': 'ABS-GF',
    'Silk 2.0 {color_name}|PLA+': 'Silk 2.0', 'High Speed Matte - {color_name}|PETG': 'High Speed Matte PETG' },
  elegoo: { 'Translucent {color_name}|PLA': 'PLA Translucent', 'PRO {color_name}|PETG': 'PETG PRO' },
  'bambu-lab': { 'Palette {color_name}|PLA': 'PLA Palette', 'Lite {color_name}|PLA': 'PLA Lite', 'Aero {color_name}|PLA': 'PLA Aero' },
}
const WORDS = { black: '#1C1C1C', white: '#F5F5F5', red: '#D32F2F', blue: '#1E63C8', green: '#2E9E4F', purple: '#7B3FA0',
  gold: '#C9A227', orange: '#F07C1B', yellow: '#F2D21B', pink: '#F08CB4', silver: '#B8BCC2', copper: '#B4693A' }
const LOOKS = [['glow', /glow/, ['glow']], ['marble', /marble/, ['imitates_marble']], ['sparkle', /sparkle|galaxy|twinkling/, ['glitter']], ['metallic', /metal/, ['contains_bronze']],
  ['wood', /wood/, ['contains_wood', 'imitates_wood']], ['silk', /silk/, ['silk']], ['matte', /matte/, ['matte']], ['clear', /translucent|transparent/, ['translucent', 'transparent']]]

const key = (s) => s.toLowerCase().replaceAll('grey', 'gray').replace(/[^a-z0-9]/g, '')
const folders = (p) => readdirSync(p, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort(byText)

function finish(line, traits) {
  const n = line.toLowerCase(), has = (...w) => w.some((x) => traits[x])
  if (has('gradual_color_change') || /rainbow|gradient/.test(n)) return 'gradient'
  if (has('coextruded') || /(dual|tri|four)[- ]color/.test(n)) return 'split'
  return LOOKS.find(([, words, marks]) => words.test(n) || has(...marks))?.[0] ?? 'standard'
}

/** As the printer names it. */
function material(family, line, traits) {
  const support = /^Support for (PLA|ABS|PA)/.exec(line)
  if (support) return support[1]
  const base = family === 'PA12' || line.startsWith('PAHT') ? 'PA' : family
  const fiber = traits.contains_carbon_fiber || line.includes('CF') ? 'CF' : traits.contains_glass_fiber || line.endsWith('GF') ? 'GF' : ''
  return fiber ? `${base}-${fiber}` : base
}

function hexes(v, name, look) {
  let all = [v].flat().map((h) => `#${String(h).replace(/^#+/, '').toUpperCase().slice(0, 6)}`).filter((h) => /^#[0-9A-F]{6}$/.test(h))
  if (!all.length) all = ['#808080']
  if (look === 'split' && all.length === 1) { // the database gives one average color; the name says which ones
    const said = (name.toLowerCase().match(/[a-z]+/g) ?? []).filter((w) => Object.hasOwn(WORDS, w)).map((w) => WORDS[w])
    if (said.length > 1) all = said
  }
  return all.slice(0, 6)
}

function build(brand, ofd, sdb) {
  const [name, folder, file, empty] = BRANDS[brand], root = join(ofd, 'data', folder), lines = new Map(), facts = []
  for (const family of folders(root)) {
    if (SKIP.includes(family)) continue
    for (const d of folders(join(root, family))) {
      const p = join(root, family, d), f = load(join(p, 'filament.json')), colors = [], weights = new Map(), seen = {}
      for (const v of folders(p)) {
        const c = load(join(p, v, 'variant.json')), codes = new Map(), t = { ...f.traits, ...c.traits }
        const sizes = load(join(p, v, 'sizes.json')).filter((s) => Math.abs(s.diameter - 1.75) < 0.01)
        if (!sizes.length) continue // only sold as 2.85 mm
        for (const s of sizes) {
          for (const k of ['gtin', 'ean', 'barcode_identifier', 'article_number']) {
            const code = s[k] && String(s[k]).trim()
            if (code && !codes.has(code)) codes.set(code, Math.trunc(s.filament_weight))
          }
          if (s.empty_spool_weight && s.filament_weight === 1000 && !s.spool_refill) weights.set(s.empty_spool_weight, (weights.get(s.empty_spool_weight) ?? 0) + 1)
        }
        const look = finish(f.name, t)
        for (const k of Object.keys(t)) if (t[k]) seen[k] = (seen[k] ?? 0) + 1
        colors.push({ name: c.name, hex: hexes(c.color_hex, c.name, look), finish: look, codes: codes.size ? codes : undefined,
          old: c.discontinued || f.discontinued || sizes.every((s) => s.discontinued) ? true : undefined })
      }
      const t = Object.fromEntries(Object.entries(seen).filter(([, n]) => n === colors.length)), said = [...weights].sort((a, b) => b[1] - a[1])
      const kind = material(family, f.name, t), span = (a, b) => (f[a] && f[b] ? [f[a], f[b]] : null)
      lines.set(f.name, { line: f.name, material: kind, finish: finish(f.name, t), empty_g: said.reduce((a, [, n]) => a + n, 0) > 2 ? said[0][0] : empty, colors })
      facts.push({ brand: name, line: f.name, material: kind, nozzle_c: span('min_print_temperature', 'max_print_temperature'),
        bed_c: span('min_bed_temperature', 'max_bed_temperature'), speed_mm_s: span('min_print_speed', 'max_print_speed'),
        max_flow_mm3_s: f.max_volumetric_speed ?? null, density: f.density ?? null, fan: span('min_fan_speed', 'max_fan_speed'),
        dry: f.dry_temperature ? { temp_c: f.dry_temperature, hours: f.dry_time ?? null } : null, source: f.data_sheet_url || 'Open Filament Database' })
    }
  }
  for (const x of load(join(sdb, 'filaments', `${file}.json`)).filaments) {
    const line = EXTRA[brand][`${x.name}|${x.material}`]
    if (!line) continue
    const t = { translucent: x.translucent, matte: x.finish === 'matte' }
    const spool = (x.weights ?? []).find((w) => w.weight === 1000)?.spool_weight
    if (!lines.has(line)) lines.set(line, { line, material: x.material.replace(/\++$/, ''), finish: finish(line, t), empty_g: spool || empty, colors: [] })
    const L = lines.get(line), have = new Set(L.colors.map((c) => key(c.name)))
    for (const c of x.colors) {
      if (have.has(key(c.name))) continue
      const look = finish(line, { ...t, translucent: c.translucent ?? x.translucent })
      L.colors.push({ name: c.name, hex: hexes(c.hexes?.length ? c.hexes : c.hex, c.name, look), finish: look })
    }
    if (!facts.some((q) => q.line === line)) {
      const two = (range, one) => range ?? [one ?? null, one ?? null]
      facts.push({ brand: name, line, material: L.material, nozzle_c: two(x.extruder_temp_range, x.extruder_temp), bed_c: two(x.bed_temp_range, x.bed_temp), density: x.density ?? null, source: 'SpoolmanDB' })
    }
  }
  const out = [...lines.values()].filter((L) => L.colors.length)
  for (const L of out) {
    for (const c of L.colors) {
      c.name = c.name.replace(/\bGrey\b/g, 'Gray') // American spelling; searching finds both
      if (c.finish === L.finish) delete c.finish
    }
    L.colors.sort((a, b) => Number(!!a.old) - Number(!!b.old) || byText(a.name.toLowerCase(), b.name.toLowerCase()))
  }
  const kept = new Set(out.map((L) => L.line))
  return { name, lines: out.sort((a, b) => byText(a.material, b.material) || byText(a.line.toLowerCase(), b.line.toLowerCase())), facts: facts.filter((f) => kept.has(f.line)) }
}

const { values, positionals: [ofd, sdb] } = parseArgs({ allowPositionals: true, options: { facts: { type: 'string' } } })
if (!sdb) throw new Error('give the folders of the two databases')
const every = []
for (const b of Object.keys(BRANDS)) {
  const { name, lines, facts } = build(b, ofd, sdb)
  const one = ({ colors, ...L }) => `${row(L).slice(0, -1)}, "colors": [\n  ${colors.map(row).join(',\n  ')}]}`
  writeFileSync(join(OUT, `${b}.json`), `{"brand": ${row(name)}, "lines": [\n${lines.map(one).join(',\n')}\n]}\n`)
  every.push(...facts)
  const all = lines.flatMap((L) => L.colors)
  console.log(`${name}: ${lines.length} lines, ${all.length} colors, ${all.filter((c) => c.codes).length} with codes`)
}
if (values.facts) writeFileSync(values.facts, `[\n${every.map(row).join(',\n')}\n]\n`)
