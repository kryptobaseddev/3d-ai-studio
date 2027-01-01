// Plays every tape again (see tapes.mjs) and compares what comes back.
//
//   cd rust && cargo build --profile tests --bins --example engine && cd .. && node --test tests/tapes.test.mjs
//   TAPES=notices,log     only these files of tests/tapes
//   TAPES_ACCEPT=1        what differs now is meant to: write it into the tape. Look at the change first.
//
// Some tapes slice with Bambu Studio's own settings. They need its profiles: STUDIO3D_BBL_PROFILES=…/resources/profiles/BBL
import assert from 'node:assert/strict'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, test } from 'node:test'
import { accept, BAMBU, load, play, programs, ROOT, save } from './tapes.mjs'

const AT = join(ROOT, 'tests/tapes'), only = process.env.TAPES?.split(','), take = process.env.TAPES_ACCEPT === '1'
const needs = new Set(JSON.parse(readFileSync(join(AT, 'need-bambu.json')))), run = programs(), short = (v) => JSON.stringify(v)?.slice(0, 300)

for (const file of readdirSync(AT).filter((f) => f.endsWith('.br'))) {
  const suite = file.slice(0, -3)
  if (only && !only.includes(suite)) continue
  describe(suite, { concurrency: 4 }, () => {
    const tapes = load(join(AT, file))
    let changed = 0
    for (const tape of tapes) {
      const name = tape.test.split('::')[1]
      test(name, { skip: needs.has(tape.test) && !existsSync(BAMBU) && "Bambu Studio's profiles are not here" }, async () => {
        const wrong = await play({ ...tape, programs: run })
        if (take && wrong.length) { accept(wrong); changed++ }
        else assert(!wrong.length, `\n${wrong.slice(0, 5).map((w) => `${w.at}\n  was ${short(w.was)}\n  is  ${short(w.now)}`).join('\n')}\n(${wrong.length} in all)`)
      })
    }
    if (take) test('kept', () => { if (changed) save(join(AT, file), tapes) })
  })
}
