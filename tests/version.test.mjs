// bin/version.mjs: a number for every commit on main that nobody picks, and the version that brought each entry of the changelog.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const ROOT = fileURLToPath(new URL('..', import.meta.url))

test('counts merges and finds what each brought', (t) => {
  const tmp = mkdtempSync(join(tmpdir(), 'version-')), repo = join(tmp, 'r')
  t.after(() => rmSync(tmp, { recursive: true, force: true }))
  mkdirSync(join(repo, 'bin'), { recursive: true })
  copyFileSync(join(ROOT, 'bin/version.mjs'), join(repo, 'bin/version.mjs'))
  const git = (args, at = '2027-01-30T10:00:00Z') => {
    const r = spawnSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', ...args],
      { cwd: repo, encoding: 'utf8', env: { ...process.env, GIT_COMMITTER_DATE: at, GIT_AUTHOR_DATE: at } })
    assert.equal(r.status, 0, r.stderr)
  }
  const note = (entry) => {
    const f = join(repo, 'CHANGELOG.md')
    writeFileSync(f, `## ${entry} Words\n- New: x\n${existsSync(f) ? readFileSync(f, 'utf8') : ''}`)
    git(['add', '.'])
  }
  const run = (cwd, ...a) => spawnSync('node', ['bin/version.mjs', ...a], { cwd, encoding: 'utf8' })

  git(['init', '-b', 'main'])
  note('2027-01-30 09:00')
  git(['commit', '-m', 'one'])
  for (const name of ['a', 'b']) { // two branches at once, several commits each
    git(['checkout', '-b', name, 'main'])
    for (let n = 0; n < 3; n++) git(['commit', '--allow-empty', '-m', name + n])
  }
  note('2027-01-30 11:00')
  git(['commit', '-m', 'words'])
  git(['checkout', 'main'])
  git(['merge', '--no-ff', '-m', 'a', 'a'], '2027-01-31T23:59:59Z')
  git(['merge', '--no-ff', '-m', 'b', 'b'], '2027-01-31T20:00:00-05:00') // February already, in UTC
  git(['commit', '--allow-empty', '-m', 'a slow clock'], '2027-01-31T23:00:00Z')
  const r = JSON.parse(run(repo).stdout)
  assert.equal(r.version, '2027.2.2')
  assert.deepEqual(r.notes, { '2027-01-30T11:00:00Z': { version: '2027.2.1', at: '2027-02-01T01:00:00Z' }, '2027-01-30T09:00:00Z': { version: '2027.1.1', at: '2027-01-30T10:00:00Z' } })

  const labels = Object.fromEntries(run(repo, '--labels').stdout.trim().split('\n').map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]))
  assert.equal(labels['org.opencontainers.image.version'], '2027.2.2')
  assert.doesNotMatch(labels['bambuly.notes'], /[",]/)
  const read = Object.fromEntries([...labels['bambuly.notes'].matchAll(/(\S+?)=(\d{4}\.\d{1,2}\.\d+)\//g)].map((m) => [m[1], m[2]])) // as the app reads it
  assert.deepEqual(read, Object.fromEntries(Object.entries(r.notes).map(([k, v]) => [k, v.version])))

  assert.equal(spawnSync('git', ['clone', '-q', '--depth', '1', `file://${repo}`, join(tmp, 's')]).status, 0)
  const short = run(join(tmp, 's'))
  assert(short.status !== 0 && short.stderr.includes('whole history')) // a wrong number is worse than none
})

test('the image keeps the number that was worked out for it', (t) => {
  const tmp = mkdtempSync(join(tmpdir(), 'version-'))
  t.after(() => rmSync(tmp, { recursive: true, force: true }))
  const step = /AS version\n(?:COPY .*\n)RUN ((?:.*\\\n)*.*)/.exec(readFileSync(join(ROOT, 'Dockerfile'), 'utf8'))[1]
  const rev = 'a'.repeat(40), made = { revision: rev, at: '2027-01-30T10:00:00Z', version: '2027.1.5', notes: {} }
  const image = (said) => {
    writeFileSync(join(tmp, 'HEAD'), `${rev}\n`)
    writeFileSync(join(tmp, 'version.json'), JSON.stringify(said)) // as bin/version.mjs writes it
    const r = spawnSync('sh', ['-c', step.replaceAll('/src', tmp).replaceAll('/version.json', join(tmp, 'out.json'))], { encoding: 'utf8' })
    assert.equal(r.status, 0, r.stderr)
    return JSON.parse(readFileSync(join(tmp, 'out.json'), 'utf8'))
  }
  assert.deepEqual(image(made), made)
  assert.equal(image({ ...made, revision: 'b'.repeat(40) }).version, undefined) // that of another commit
})
