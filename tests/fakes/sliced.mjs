// A 3MF that was sliced somewhere else, as Bambu Studio and OrcaSlicer write it.
import { createHash } from 'node:crypto'
import { zip } from './zip.mjs'

const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64')
const CODES = { H3C: 'N10', A1: 'N2S' }

/** `more` goes on top of the files in it; null leaves one out. */
export function sliced({ printer = 'H3C', code = CODES[printer] ?? 'N7', nozzle = '0.4', bed = 'Textured PEI Plate', plates = [1], used = [[1, 'PETG', '#FFFFFF', 2.97], [2, 'PETG', '#042F56', 0.44]], kinds = used.map((u) => u[1]), more = {} } = {}) {
  const settings = { printer_model: `Bambu Lab ${printer}`, curr_bed_type: bed, filament_colour: used.map((u) => u[2]), filament_settings_id: used.map(() => 'A filament'), print_settings_id: '0.20mm Standard' }
  const files = { '3D/3dmodel.model': '<model unit="millimeter"><resources/><build/></model>', 'Metadata/project_settings.config': JSON.stringify(settings) }
  const about = (n) => `<plate><metadata key="index" value="${n}"/><metadata key="printer_model_id" value="${code}"/><metadata key="nozzle_diameters" value="${nozzle}"/><metadata key="prediction" value="1266"/>`
    + used.map(([id, type, color, g]) => `<filament id="${id}" type="${type}" color="${color}" used_g="${g}"/>`).join('') + '</plate>'
  files['Metadata/slice_info.config'] = `<?xml version="1.0"?><config><header><header_item key="X-BBL-Client-Version" value="02.08.01.55"/><header_item key="OrcaSlicer-Version" value="2.6.0-dev"/></header>${plates.map(about).join('')}</config>`
  for (const n of plates) {
    const moves = `; HEADER_BLOCK_START\n; total estimated time: 21m 6s\n; max_z_height: 3.60\n; HEADER_BLOCK_END\n; filament_type = ${kinds.join(';')}\n; nozzle_diameter = ${nozzle}\n; printer_model = Bambu Lab ${printer}\n; curr_bed_type = ${bed}\nG28\nG1 X${n}\n`
    files[`Metadata/plate_${n}.gcode`] = moves
    files[`Metadata/plate_${n}.gcode.md5`] = createHash('md5').update(moves).digest('hex').toUpperCase()
    files[`Metadata/plate_${n}.png`] = PNG
    files[`Metadata/plate_${n}.json`] = JSON.stringify({ bbox_objects: [{ name: 'tag', id: n, bbox: [10, 10, 50, 30] }, { name: 'wipe_tower', id: 1000, bbox: [200, 200, 230, 230] }] })
  }
  return zip(Object.fromEntries(Object.entries({ ...files, ...more }).filter(([, v]) => v !== null)))
}
