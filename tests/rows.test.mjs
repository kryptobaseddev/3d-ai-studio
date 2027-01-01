// People's rows in the web server's databases are kept apart by the connection itself (web/src/server/rows.server.ts). The Library's: rust/shelf.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from 'node:test'
import { ROOT, folder } from './kit.mjs'

test('whatever a query says, it sees and changes one person\'s rows', (t) => {
  const f = join(folder(t).tmp, 'rows.db'), got = JSON.parse(execFileSync(process.execPath, ['--no-warnings', join(ROOT, 'tests/fakes/rows.mjs'), f], { encoding: 'utf8' }))
  assert.deepEqual([got.ann, got.ben, got.asked_for_all, got.everyone], [['a1'], ['b1'], ['a1'], ['a1', 'b1']])
  for (const k of ['nobody', 'empty', 'after']) assert.match(got[k], /say whose rows/)
  for (const k of ['add_for_ben', 'over_bens', 'change', 'give', 'drop']) assert.match(got[k], /someone else/, k)
  assert.match(got.waits, /wait/)
  assert.deepEqual(got.inside, [['a1'], ['a1', 'b1']])
  assert.deepEqual([got.left, got.own], [['a1 ann x', 'b1 ben x'], 1])
  // nothing of it is in the file: an older version opens it as before
  assert.deepEqual(new DatabaseSync(f).prepare("select type from sqlite_master where name not like 'sqlite_%'").all().map((r) => r.type), ['table'])
})

test("every table with a person's things is guarded", () => {
  const at = join(ROOT, 'web/src/server'), code = Object.fromEntries(readdirSync(at, { recursive: true }).filter((f) => f.endsWith('.ts')).map((f) => [f, readFileSync(join(at, f), 'utf8')])), text = Object.values(code).join('\n')
  const guarded = Object.fromEntries([...text.matchAll(/guard\(db, \{([^}]*)\}\)/g)].flatMap((b) => [...b[1].matchAll(/(\w+): "(\w+)"/g)].map((m) => [m[1], m[2]])))
  const owned = Object.fromEntries([...text.matchAll(/create table if not exists (\w+)\(([^;`"]*)/g)].map(([, table, cols]) => [table, cols.match(/\b(person|user|owner) text/)?.[1]]).filter(([, c]) => c))
  assert(Object.keys(owned).length)
  assert.deepEqual(guarded, owned)
  // reads go through the view, changes name the table
  const around = new RegExp(`\\b(from|join) main\\.(${Object.keys(guarded).join('|')})\\b`)
  for (const [f, s] of Object.entries(code)) assert(!around.test(s.replaceAll('delete from main.', '')), `${f} reads around the guard`)
})
