// The website in docs/site: it builds, says every change, and links to nothing that isn't there. And the forms on GitHub.
import assert from 'node:assert/strict'
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { build } from '../docs/site/build.mjs'
import { numbered, releases, together } from '../docs/site/changes.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const all = (text, re) => [...text.matchAll(re)].map((m) => m[1])

test('the website', async (t) => {
  const out = mkdtempSync(join(tmpdir(), 'site-'))
  t.after(() => rmSync(out, { recursive: true, force: true }))
  await build(out)
  const pages = Object.fromEntries(['index.html', 'changes.html'].map((p) => [p, readFileSync(join(out, p), 'utf8')]))
  for (const [page, text] of Object.entries(pages)) {
    assert(!text.includes('[[') && !text.includes('\u2014'))
    const forms = all(text, /\/issues\/new\?template=([\w.]+)"/g)
    assert(['idea.yml', 'problem.yml'].every((f) => forms.includes(f)))
    for (const link of all(text, /(?:src|href|srcset)="([^"]+)"/g)) {
      if (link.startsWith('https://')) continue
      const [name, part] = link.replace(/^\.\//, '').split('#')
      assert(!name || (existsSync(join(out, name)) && statSync(join(out, name)).isFile()), link)
      assert(!part || pages[name || (link.startsWith('./') ? 'index.html' : page)].includes(`id="${part}"`), link)
    }
  }
  const want = releases(readFileSync(join(ROOT, 'CHANGELOG.md'), 'utf8')), changes = pages['changes.html']
  const versions = all(changes, /<details class="release"[^>]*><summary><span><small><b>([\d.]+)<\/b>/g) // none without git
  const order = (v) => v.split('.').reduce((a, n) => a * 10_000 + Number(n), 0)
  assert.equal(new Set(versions).size, versions.length)
  assert.deepEqual(versions, [...versions].sort((a, b) => order(b) - order(a)))
  assert(want.length > 20 && want.every((r) => changes.includes(r.title.replaceAll('&', '&amp;').replaceAll("'", '&#x27;').replaceAll('"', '&quot;'))))
  assert.equal(changes.split('<li ').length - 1, want.reduce((n, r) => n + r.items.length, 0))
})

test('the forms on GitHub', () => { // links fill them in by these ids: .../issues/new?template=problem.yml&version=...
  const want = { problem: ['happened', 'expected', 'steps', 'version', 'where', 'printer', 'browser', 'details'], idea: ['want', 'why', 'how'] }
  for (const [name, ids] of Object.entries(want)) {
    const form = readFileSync(join(ROOT, '.github/ISSUE_TEMPLATE', `${name}.yml`), 'utf8')
    const fields = form.split(/^ {2}- type: /m).slice(1).filter((f) => !f.startsWith('markdown'))
    assert(/^name: \S/m.test(form) && /^description: \S/m.test(form))
    assert.deepEqual(fields.map((f) => /^ {4}id: (\w+)/m.exec(f)?.[1]), ids)
    assert(fields.every((f) => /^(input|textarea)\b/.test(f))) // the kinds a link can fill in
    assert.equal(new Set(fields.map((f) => /^ {6}label: (.+)/m.exec(f)[1])).size, ids.length)
  }
})

test('a version is one group and the newest is first', () => {
  // Two branches write their entries side by side and are merged in the other order; one merge brings several.
  const log = releases('## 2027-01-02 09:00 C\n- New: c\n## 2027-01-02 08:00 B\n- New: b\n## 2027-01-01 08:00 A\n- New: a\n## 2026-12-31 08:00 Old\n- New: o\n')
  const first = { version: '2027.1.1', at: '2027-01-02T10:00:00Z' }, second = { version: '2027.1.2', at: '2027-01-02T11:00:00Z' }
  const got = together(numbered(log, { '2027-01-02T09:00:00Z': first, '2027-01-02T08:00:00Z': second, '2027-01-01T08:00:00Z': second }))
  assert.deepEqual(got.map((g) => g.map((r) => r.title)), [['B', 'A'], ['C'], ['Old']])
  assert.deepEqual(together(numbered(log, {})).map((g) => g.length), [1, 1, 1, 1])
})
