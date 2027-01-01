// The version number of every commit on main: year.month.count, where the count starts again each month. docs/UPDATES.md.
//
// It is worked out from git alone. So nobody picks it, two merges never get the same one, and the image and the website agree.
// `node bin/version.mjs` prints what the image carries as version.json; with --labels, the same as labels on the image.
import { execFileSync } from 'node:child_process'
import { dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)))
const NOTES = 'bambuly.notes' // the label. rust/app/src/features/updates.rs reads it
// These were written down afterwards, all in one merge. Every later entry belongs to the merge that brought it.
const BEFORE = {
  '2026-12-30T21:53:00Z': '71187959934ae3b0189eed5156164ceb588b84a1', '2026-12-30T20:37:00Z': '0ad82b9c1a19e523787084b1ed06d740a6f415a4',
  '2026-12-30T18:21:00Z': 'fb0673db3d6552396e59c69f2ec77cf8a232c93a', '2026-12-30T17:25:00Z': '1883c4e48d33539e755ee6ee5ffd33517309dab2',
  '2026-12-30T11:13:00Z': 'bb9547cd458992ba4d5e6c39bff8b868f115314b', '2026-12-30T09:19:00Z': '8f0c2a38cff1d9cfa629263069985682004002da',
  '2026-12-30T08:11:00Z': '0ad6bd867e270fd129734949580f94177e00b919',
}

const git = (...a) => execFileSync('git', ['-C', ROOT, '-c', 'log.showSignature=false', ...a], { encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'pipe'] })
export const second = (t) => t.toISOString().replace(/\.\d+Z$/, 'Z')

/** Oldest first: [commit, time] to its version. A commit with an earlier clock than the one before stays in that one's month. */
export function number(commits) {
  const out = {}
  let month = 0, n = 0
  for (const [sha, at] of commits) {
    const t = new Date(at), its = t.getUTCFullYear() * 12 + t.getUTCMonth()
    if (its > month) [month, n] = [its, 0]
    out[sha] = { version: `${Math.floor(month / 12)}.${(month % 12) + 1}.${++n}`, at: second(t) }
  }
  return out
}

/** This commit, the version of every one before it, and the version that brought each entry of CHANGELOG.md, newest first. */
export function versions() {
  if (git('rev-parse', '--is-shallow-repository').trim() !== 'false') throw new Error('The version number needs the whole history: fetch-depth: 0')
  const all = number(git('log', '--first-parent', '--reverse', '--format=%H %cI').split('\n').filter(Boolean).map((l) => l.split(' ')))
  const notes = {}
  let sha = ''
  for (const line of git('log', '--first-parent', '--diff-merges=first-parent', '-p', '--reverse', '--no-color', '--no-ext-diff', '--format=commit %H', '--', 'CHANGELOG.md').split('\n')) {
    const commit = /^commit ([0-9a-f]{40})$/.exec(line), entry = /^\+## (\d{4}-\d\d-\d\d) (\d\d:\d\d) /.exec(line)
    if (commit) sha = commit[1]
    else if (entry) {
      const at = `${entry[1]}T${entry[2]}:00Z`
      notes[at] ??= all[BEFORE[at] ?? sha] ?? all[sha]
    }
  }
  return { head: git('rev-parse', 'HEAD').trim(), all, notes: Object.fromEntries(Object.entries(notes).sort(([a], [b]) => (a < b ? 1 : -1))) }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const { head, all, notes } = versions()
  if (process.argv.includes('--labels')) { // no quotes or commas: the build takes those apart
    console.log(`org.opencontainers.image.version=${all[head].version}`)
    console.log(`${NOTES}=${Object.entries(notes).slice(0, 100).map(([k, v]) => `${k}=${v.version}/${v.at}`).join(' ')}`)
  } else console.log(JSON.stringify({ revision: head, at: second(new Date()), version: all[head].version, notes }))
}
