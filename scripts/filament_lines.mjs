// Make docs/knowledge/lines.json: what SUNLU and ELEGOO say about printing each of their filaments.
//
//     git clone --depth 1 https://github.com/OpenFilamentCollective/open-filament-database /tmp/ofd
//     node scripts/filament_lines.mjs /tmp/ofd
//
// Ranges come from that database (MIT, SimplyPrint ApS and contributors). SUNLU below holds what the maker's own page or label says, and wins.
// filament_checked.json holds numbers read from each maker's own sheet or page and opened twice (2026-12-31). It wins over both, but
// the label on the spool stays (SUNLU PETG). To put only those in: node scripts/filament_lines.mjs
// Bambu Lab's own filaments are not here: Bambu Studio has an exact profile for each.
import { existsSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { byText, load, row } from './rows.mjs'

const OUT = fileURLToPath(new URL('../docs/knowledge/lines.json', import.meta.url)), CHECKED = fileURLToPath(new URL('filament_checked.json', import.meta.url))
const WIKI = 'https://www.sunlu.com/wiki/', DATABASE = 'https://github.com/OpenFilamentCollective/open-filament-database'
const GEN = `${WIKI}general-filament`, LOOK = `${WIKI}esthetic-filament`, FAST = `${WIKI}high-speed-filament`
/** The nozzle at 50 to 100 mm/s, and at 100 to 200. */
const bySpeed = (slow, quick) => ({ steps: [{ speed: [50, 100], c: slow }, { speed: [100, 200], c: quick }] })
const SUNLU = { // nozzle range or by speed, bed, drying (C, hours or null), where it says so
  PLA: [[185, 230], [50, 60], [50, null], GEN],
  'PLA+': [[205, 245], [50, 60], [50, null], GEN],
  'PLA+ 2.0': [[205, 245], [50, 60], [50, null], GEN],
  'PLA Classic': [[200, 260], [50, 60], [50, null], GEN],
  PETG: [bySpeed([230, 240], [240, 260]), [60, 70], [65, 6], `the label on the spool; drying from ${GEN}`],
  'PETG 2.0': [bySpeed([230, 240], [240, 270]), [70, 80], [50, null], GEN],
  ABS: [[250, 290], [80, 100], [80, 4], GEN],
  'Transparent Clear PLA': [[185, 230], [50, 60], [50, null], LOOK],
  'PLA Matte': [[200, 260], [50, 60], [50, null], LOOK],
  'PLA Galaxy': [[200, 230], [50, 60], [50, null], LOOK],
  'PLA Twinkling': [[200, 240], [50, 60], [50, null], LOOK],
  'PLA Wood': [[190, 220], [40, 50], [50, null], LOOK],
  'Silk PLA+': [[210, 230], [50, 60], [50, null], LOOK],
  'Silk 2.0': [bySpeed([205, 215], [215, 235]), [50, 60], [55, null], LOOK],
  'PLA Rainbow': [bySpeed([185, 195], [195, 225]), [50, 60], [50, null], LOOK],
  'Silk PLA+ Rainbow': [bySpeed([205, 215], [215, 235]), [50, 60], [50, null], LOOK],
  'PLA Transparent Rainbow': [bySpeed([195, 205], [205, 220]), [50, 60], [50, null], LOOK],
  'High Speed PLA': [[210, 230], [50, 60], [50, null], FAST],
  'High Speed PLA+': [[205, 245], [50, 60], [50, null], FAST],
  'High Speed Matte PETG': [[240, 260], [70, 80], [65, null], FAST],
}

function gather(src) {
  const out = [], used = new Set()
  for (const [folder, brand] of [['sunlu', 'SUNLU'], ['elegoo', 'ELEGOO']]) {
    const root = join(src, 'data', folder)
    const all = readdirSync(root).flatMap((m) => (m.includes('.') ? [] : readdirSync(join(root, m)).map((n) => [m, join(root, m, n, 'filament.json')]))).filter(([, f]) => existsSync(f))
    for (const [family, file] of all.sort((a, b) => byText(a[1], b[1]))) {
      if (!['PLA', 'PETG', 'ABS', 'ASA'].includes(family)) continue
      const d = load(file), low = d.name.toLowerCase(), words = low.split(/\s+/)
      let material = family
      if (low.includes('carbon') || words.includes('cf') || low.endsWith('-cf')) material += '-CF'
      else if (low.includes('-gf') || low.includes('pc-abs')) continue // we have no settings for these materials
      const said = brand === 'SUNLU' && Object.hasOwn(SUNLU, d.name) && !used.has(d.name) ? SUNLU[d.name] : [null, null, null, DATABASE]
      if (brand === 'SUNLU') used.add(d.name)
      const [lo, hi] = [d.min_print_temperature, d.max_print_temperature], [, , dry, source] = said
      const nozzle = said[0] ?? (lo && hi ? [lo, hi] : null), bed = said[1] ?? (d.max_bed_temperature ? [d.min_bed_temperature, d.max_bed_temperature] : null)
      if (!nozzle) { console.log('no temperature:', brand, d.name); continue }
      out.push({ brand, line: d.name, material, nozzle: nozzle.steps ?? [{ speed: null, c: nozzle }], bed_c: bed, dry: dry && { temp_c: dry[0], hours: dry[1] }, source })
    }
  }
  const gone = Object.keys(SUNLU).filter((n) => !used.has(n))
  if (gone.length) throw new Error(`not in the database under these names: ${gone.join(', ')}`)
  return out
}

const out = process.argv[2] ? gather(process.argv[2]) : load(OUT)
for (const now of load(CHECKED)) {
  const old = out.find((x) => x.brand === now.brand && x.line === now.line)
  if (old) Object.assign(old, now)
  else if ('nozzle' in now) out.splice(out.findLastIndex((x) => x.brand === now.brand) + 1, 0, { bed_c: null, dry: null, ...now })
}
writeFileSync(OUT, `[\n${out.map(row).join(',\n')}\n]\n`)
console.log(out.length, 'lines')
