// JSON with a space after commas and colons, one row to a line in the files we build, so a change shows as one changed row.
import { readFileSync } from 'node:fs'

export const load = (p) => JSON.parse(readFileSync(p, 'utf8'))
/** A number that keeps its decimal point: 5.0 stays apart from 5. */
export class Decimal { constructor(n) { this.n = Number(n) } }
export function row(v) {
  if (v instanceof Decimal) return Number.isInteger(v.n) ? `${v.n}.0` : String(v.n)
  if (Array.isArray(v)) return `[${v.map(row).join(', ')}]`
  // A Map keeps the order of keys that look like numbers, which an object would sort.
  if (v && typeof v === 'object') return `{${(v instanceof Map ? [...v] : Object.entries(v)).filter(([, x]) => x !== undefined).map(([k, x]) => `${JSON.stringify(k)}: ${row(x)}`).join(', ')}}`
  return JSON.stringify(v ?? null)
}
export const byText = (a, b) => (a < b ? -1 : a > b ? 1 : 0)
