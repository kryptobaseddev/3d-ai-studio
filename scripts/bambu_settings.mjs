// Rebuild harness/studio3d/data/bambu_settings.json: every setting Bambu Studio has, with its type, unit, limits and choices.
//
// Usage: node scripts/bambu_settings.mjs PrintConfig.cpp Preset.cpp H3C-config.json A1-config.json
// The first two are from the bambulab/BambuStudio release the app slices with. The others are
// Metadata/project_settings.config from a job sliced for each printer, for the defaults stock profiles leave out.
// Only facts are read (names, numbers, choices). Bambu's help texts are not copied: the plain ones are ours, in rust/settings/src/options.rs.
import { readFileSync, writeFileSync } from 'node:fs'
import { Decimal, load, row } from './rows.mjs'

const OUT = new URL('../harness/studio3d/data/bambu_settings.json', import.meta.url)
// Never offered: they run code, name or match presets, or describe hardware rather than how to print.
const LOCK = new RegExp('gcode|post_process|compatible|inherits|_id$|_variant$|_notes|filename|^filament_(type|vendor|colour|printable|'
  + 'extruder|dev_|adhesiveness|metal|soluble|is_support|ids?$)|^default_filament|_coef_|_limit_m|^diameter_limit|HRC|'
  + '_filament$|coefficients|speed_factor_curve|impact_strength|_safe$|nozzle_diameter_mode|exclude_object|'
  + 'wrapping_detection|^filament_diameter$|temperature_vitrification|^nozzle_temperature_range|timelapse|print_sequence|_map$|ooze_prev')
const TYPES = { Float: 'number', Int: 'number', Percent: 'percent', FloatOrPercent: 'number_or_percent', Bool: 'yes_no', Enum: 'choice', FloatsOrPercent: 'number_or_percent' }
const LEVEL = { comSimple: 1, comAdvanced: 2 }
const all = (text, re) => [...text.matchAll(re)].map((m) => m[1])

function names(src, name) {
  const body = new RegExp(`static std::vector<std::string> ${name}\\s*\\{(.*?)\\};`, 's').exec(src)[1]
  return all(body.replace(/\/\/.*/g, ''), /"([^"]+)"/g)
}

function definitions(src) {
  const maps = Object.fromEntries([...src.matchAll(/t_config_enum_values\s+s_keys_map_(\w+)\s*=?\s*\{(.*?)\};/gs)].map((m) => [m[1], all(m[2], /\{\s*"([^"]+)"/g)]))
  const out = {}
  for (const p of src.split(/(?:def|auto def|ConfigOptionDef\* def)\s*=\s*this->add(?:_nullable)?\(/).slice(1)) {
    const m = /^\s*"([^"]+)"\s*,\s*co(\w+)/.exec(p)
    if (!m || m[1] in out) continue
    const one = (field, pat) => new RegExp(`def->${field}\\s*=\\s*${pat}`).exec(p)?.[1] ?? null
    const kind = /ConfigOptionEnum(?:s\w*)?<(\w+)>/.exec(p)
    const said = all(p, /enum_values\.(?:push_back|emplace_back)\("([^"]*)"\)/g)
    const t = m[2].replaceAll('Percents', 'Percent').replaceAll('Nullable', '').replace(/s$/, ''), mode = one('mode', '(\\w+)')
    out[m[1]] = { type: TYPES[t], whole: t === 'Int', label: one('label', '(?:L\\()?"([^"]*)"'), unit: one('sidetext', '(?:L\\()?(?:u8)?"([^"]*)"'),
      min: one('min', '(-?[\\d.]+)'), max: one('max', '(-?[\\d.]+)'), choices: said.length ? said : (kind && maps[kind[1]]) || [], level: mode === null ? 1 : LEVEL[mode] ?? 3 }
  }
  return out
}

function group(kind, k) {
  const has = (...w) => w.some((x) => k.includes(x))
  if (kind === 'filament') {
    return has('temp') ? 'Temperature' : has('fan', 'cooling', 'slow_down', 'slowdown') ? 'Cooling'
      : has('change', 'tower', 'flush', 'ramming', 'prime', '_ec', 'when_cut', 'purge', '_nc') ? 'Filament changes'
      : has('retract', 'wipe', 'z_hop') ? 'Pulling back (retraction)' : has('scarf') ? 'Seam' : has('overhang', 'bridge') ? 'Overhangs and bridges'
      : has('flow', 'volumetric', 'pressure', 'shrink', 'diameter') ? 'Flow' : 'Other'
  }
  return has('speed', 'acceleration', 'accel', 'jerk', 'slowdown') && !has('tower', 'ironing', 'wipe', 'fuzzy') ? 'Speed'
    : has('tower', 'flush', 'mmu', 'mixed_color', 'color_pen', 'interlocking', 'standby') ? 'Color changes' : has('ironing', 'fuzzy', 'spiral') ? 'Special looks'
    : has('support', 'raft') ? 'Supports' : has('brim', 'skirt', 'initial_layer', 'first_layer', 'elefant', 'draft') ? 'First layer and brim' : has('seam', 'scarf') ? 'Seam'
    : has('wall_loops', 'infill', 'shell', 'surface_pattern', 'surface_density', 'conformal', 'alternate_extra') ? 'Strength' : 'Quality'
}

const TAIL = { _speed: 'speed', _acceleration: 'acceleration', _jerk: 'jerk', _line_width: 'line width' }
const VAGUE = ['', 'enable', 'type', 'style', 'default', 'width', 'extruder change', 'hotend change', '10%', '25%', '50%', '75%', '100%']
const PLAIN = [[' nc', ' (hotend change)'], [' when ec', ' (extruder change)'], ['eng plate', 'engineering plate'], ['hot plate', 'smooth PEI plate'],
  ['effect plate', 'effects plate'], [' temp ', ' temperature '], ['first x layers', 'first layers'], ['first x layer ', 'first layers '], ['accel_to_decel', 'acceleration to braking']]
function label(kind, k, d) {
  let s = k === 'filament_retraction_length' ? '' : d.label || ''
  const words = k.replaceAll('_', ' ')
  for (const [t, word] of Object.entries(TAIL)) if (k.endsWith(t) && !s.toLowerCase().includes(word)) s = words
  if (['Cooling', 'Filament changes', 'Color changes', 'Temperature'].includes(group(kind, k)) || VAGUE.includes(s.toLowerCase())) s = words
  s = s.replaceAll('overhang 1 4', 'overhang 10%').replaceAll('overhang 2 4', 'overhang 25%').replaceAll('overhang 3 4', 'overhang 50%')
    .replaceAll('overhang 4 4', 'overhang 75%').replaceAll('overhang totally', 'overhang 100%').replaceAll('elefant', 'elephant')
  if (k.startsWith('filament_')) s = s.replace(/^filament /, '')
  for (const [a, b] of PLAIN) { const end = a[0] === ' ' ? ' ' : ''; s = `${s} `.replaceAll(a + end, b + end).trim() }
  return s.slice(0, 1).toUpperCase() + s.slice(1)
}

const [config, preset, ...effective] = process.argv.slice(2)
if (effective.length !== 2) throw new Error('give PrintConfig.cpp Preset.cpp H3C-config.json A1-config.json')
const defs = definitions(readFileSync(config, 'utf8')), pre = readFileSync(preset, 'utf8'), stock = effective.map(load), out = {}
for (const [kind, list] of [['process', 's_Preset_print_options'], ['filament', 's_Preset_filament_options']]) {
  out[kind] = {}
  for (const k of names(pre, list)) {
    const base = !(k in defs) && k.startsWith('filament_') ? k.slice(9) : k // a filament's own answer to a printer setting
    const d = defs[base]
    if (!d?.type || LOCK.test(k)) continue
    const e = { label: label(kind, k, d), group: group(kind, k), type: d.type, level: d.level, unit: d.unit, min: d.min && new Decimal(d.min), max: d.max && new Decimal(d.max),
      whole: d.whole || null, choices: d.choices.length && d.type === 'choice' ? d.choices : null, printer_key: base === k ? null : base, stock: { h3c: stock[0][k] ?? null, a1: stock[1][k] ?? null } }
    out[kind][k] = Object.fromEntries(Object.entries(e).filter(([, v]) => v !== null && v !== undefined))
  }
}
writeFileSync(OUT, `{\n${Object.entries(out).map(([kind, d]) => ` "${kind}": {\n${Object.entries(d).map(([k, v]) => `  ${JSON.stringify(k)}: ${row(v)}`).join(',\n')}\n }`).join(',\n')}\n}\n`)
console.log(Object.fromEntries(Object.entries(out).map(([k, v]) => [k, Object.keys(v).length])))
