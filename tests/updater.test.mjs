// The updater, with real containers: a small stand-in for the app, a registry of its own, and Docker on this machine.
// Needs Docker, and cd rust && cargo build --release -p studio3d-updater.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { describe, test } from 'node:test'
import { setTimeout as rest } from 'node:timers/promises'
import { ROOT } from './tapes.mjs'

const EXE = join(ROOT, 'rust/target/release/studio3d-updater'), SOCK = 'local:/run/updates/updates.sock'
const sh = (args, input) => spawnSync('docker', args, { input, encoding: 'utf8', maxBuffer: 1 << 28 })
const docker = (...a) => { const r = sh(a); assert.equal(r.status, 0, `${a.join(' ')}: ${r.stderr}`); return r.stdout.trim() }
const tried = (...a) => (sh(a).stdout ?? '').trim()
const skip = !existsSync(EXE) || sh(['info']).status !== 0 ? 'needs Docker and the built updater' : false

// Each version brings the updater along, as the real image does, and notes in the data that it ran, as a new version that changes the data would.
const WELL = 'touch /tmp/well; exec sleep 1000', APP = (v, then, updater) => `FROM debian:stable-slim
ENV WHO=${v}
LABEL org.opencontainers.image.revision=${v}
RUN useradd -u 1000 app && ln -s ${updater} /run-updater && mkdir /data && chown 1000:1000 /data
USER app
VOLUME /data
HEALTHCHECK --interval=1s --retries=1 CMD test -e /tmp/well
CMD ["sh", "-c", "echo $WHO >> /data/ran; rm -f /data/only-${v}; touch /data/new-${v}; ${then}"]
`

class Place {
  constructor(t) {
    const id = this.id = `upd${randomUUID().slice(0, 8)}`
    this.made = []
    t.after(() => this.close())
    docker('run', '-d', '--name', `${id}-reg`, '-p', '127.0.0.1::5000', 'registry:2')
    this.repo = `localhost:${docker('port', `${id}-reg`, '5000').split('\n')[0].split(':').at(-1)}/me/app`
    this.edge = `${this.repo}:edge`
    for (const n of [id, `${id}2`]) docker('network', 'create', n)
    for (const v of ['data', 'backups', 'door']) docker('volume', 'create', `${id}-${v}`)
  }
  /** Someone else puts it on the registry. What this machine calls `edge` stays what it was. */
  publish(v, then = WELL, updater = '/updater') {
    const had = this.made.length, mine = `${this.repo}:mine`
    if (had) docker('tag', this.edge, mine)
    const r = sh(['build', '-q', '-t', this.edge, '-'], APP(v, then, updater))
    assert.equal(r.status, 0, r.stderr)
    docker('push', '-q', this.edge)
    this.made.push(docker('image', 'inspect', '-f', '{{.Id}}', this.edge))
    if (had) { docker('tag', mine, this.edge); docker('rmi', mine) }
  }
  start(wait = 20) {
    const { id } = this
    docker('run', '-d', '--name', id, '--network', id, '--network-alias', 'the-app', '--restart', 'unless-stopped', '--memory', '64m', '--cap-drop', 'ALL', '-e', 'MINE=yes', '-l', 'com.docker.compose.image=old', '-v', `${id}-data:/data`, this.edge)
    docker('network', 'connect', '--alias', 'second', `${id}2`, id)
    this.sh('mkdir /data/keys; echo secret > /data/keys/a; chmod 600 /data/keys/a; ln -s keys/a /data/link; touch /data/only-two /data/only-bad')
    this.helper(wait)
  }
  sh(what) { return docker('exec', this.id, 'sh', '-c', what) }
  helper(wait = 20, data = `${this.id}-data`) {
    const { id } = this
    tried('rm', '-f', `${id}-helper`)
    docker('run', '-d', '--name', `${id}-helper`, '--network', 'none', '--read-only', '--cap-drop', 'ALL', ...['DAC_OVERRIDE', 'CHOWN', 'FOWNER'].flatMap((c) => ['--cap-add', c]), '--security-opt', 'no-new-privileges:true', '-e', `UPDATE_IMAGE=${this.edge}`,
      '-e', `UPDATE_CONTAINER=${id}`, '-e', `UPDATE_WAIT=${wait}`, '-v', `${data}:/data`, '-v', `${id}-backups:/backups`, '-v', `${id}-door:/run/updates`, '-v', '/var/run/docker.sock:/var/run/docker.sock', '-v', `${EXE}:/updater:ro`, '--user', '0', '--no-healthcheck',
      '--entrypoint', '/run-updater', this.edge)
  }
  /** As the app does it: user 1000, the door mounted read-only, one word. */
  async say(word, user = '1000', tries = 50) {
    for (let i = 0; i < tries; i++) {
      const r = sh(['run', '--rm', '-i', '--user', user, '--cap-drop', 'ALL', '--network', 'none', '-v', `${this.id}-door:/run/updates:ro`, 'alpine:3', 'nc', SOCK], `${word}\n`)
      if (r.stdout) return JSON.parse(r.stdout)
      await rest(200)
    }
    if (tries === 1) return null
    throw new Error(tried('logs', `${this.id}-helper`))
  }
  async until(...states) {
    let s
    for (let i = 0; i < 200; i++) { s = await this.say('status'); if (states.includes(s.state)) return s; await rest(200) }
    throw new Error(JSON.stringify(s))
  }
  async go(word) { await this.say(word); return this.until('idle') }
  async update() {
    await this.say('fetch')
    const s = await this.until('ready', 'idle')
    return s.state === 'ready' ? this.go('install') : s
  }
  async installing() { await this.say('fetch'); await this.until('ready'); await this.say('install') }
  look(name = this.id) { return JSON.parse(docker('inspect', name))[0] }
  get now() { return this.look(`${this.id}-helper`) }
  get next() { return docker('ps', '-aq', '-f', `name=${this.id}-helper-next`) }
  data(what = 'cat /data/ran') { return docker('run', '--rm', '-v', `${this.id}-data:/data`, 'alpine:3', 'sh', '-c', what).split(/\s+/) }
  close() {
    const { id } = this
    tried('rm', '-f', '-v', ...['', '-before', '-helper', '-helper-next', '-reg'].map((x) => id + x))
    tried('volume', 'rm', ...['data', 'backups', 'door', 'other'].map((v) => `${id}-${v}`))
    tried('network', 'rm', id, `${id}2`)
    tried('rmi', '-f', ...new Set(this.made), this.edge, `${this.repo}:previous`)
  }
}
const all = [], it = (name, f) => all.push([name, f])
const wait = async (n, ms, f) => { for (let i = 0; i < n && !f(); i++) await rest(ms) }

it('updates and keeps everything', async (s) => {
  s.publish('one')
  s.start()
  const was = s.look(), { id } = s
  assert.match((await s.update()).why, /newest/)
  s.publish('two')
  const { last } = await s.update(), c = s.look(), env = c.Config.Env
  assert(last.ok && last.from === 'one' && last.to === 'two', JSON.stringify(last))
  assert(c.Id !== was.Id && c.State.Health.Status === 'healthy')
  assert(env.includes('WHO=two') && env.includes('MINE=yes') && !env.includes('WHO=one'))
  assert(c.Config.Image === s.edge && c.Config.Labels['com.docker.compose.image'] === c.Image)
  for (const k of ['Memory', 'CapDrop', 'RestartPolicy', 'Binds', 'NetworkMode']) assert.deepEqual(c.HostConfig[k], was.HostConfig[k], k)
  const nets = c.NetworkSettings.Networks
  assert(nets[id].Aliases.includes('the-app') && nets[`${id}2`].Aliases.includes('second'))
  assert.deepEqual([s.data(), docker('ps', '-aq', '-f', `name=${id}-before`)], [['one', 'two'], ''])
  // the copy holds everything, as it was, for nobody else to read
  const kept = docker('run', '--rm', '-v', `${id}-backups:/b`, 'alpine:3', 'sh', '-c', "stat -c %a /b/before-*; mkdir /x; tar xzf /b/before-* -C /x; stat -c '%u %a' /x/keys/a; cat /x/link /x/ran")
  assert.deepEqual(kept.split('\n'), ['600', '1000 600', 'secret', 'one'])
})

for (const [why, then] of [['stops', 'exit 1'], ['is never well', 'exec sleep 1000']]) it(`goes back when the new one ${why}`, async (s) => {
  s.publish('one')
  s.start(8)
  const was = s.look().Id, image = () => docker('image', 'inspect', '-f', '{{.Id}}', s.edge), before = image()
  s.publish('bad', then)
  const { last } = await s.update(), c = s.look()
  assert(!last.ok && last.to === 'bad' && last.why, JSON.stringify(last))
  assert(c.Id === was && c.State.Running)
  assert(!s.data().includes('bad')) // what the new one did to the data is undone
  assert.deepEqual(s.data('ls -A /data').sort(), ['keys', 'link', 'new-one', 'only-bad', 'only-two', 'ran'])
  assert.deepEqual(s.data("stat -c '%u %a' /data/keys/a"), ['1000', '600'])
  assert.equal(image(), before) // `compose up` starts the one that works
  s.publish('two')
  assert((await s.update()).last.ok)
})

it('renews itself too', async (s) => {
  s.publish('one')
  s.start()
  for (const v of ['two', 'three']) { // the one that was put there by the last must do it again
    const was = s.now, before = s.look().Image
    s.publish(v)
    assert.equal((await s.update()).last.to, v)
    const { now } = s
    assert(now.Id !== was.Id && now.State.Running && now.Image === s.look().Image && now.Image !== before)
    for (const k of ['CapAdd', 'CapDrop', 'ReadonlyRootfs', 'NetworkMode', 'Binds', 'SecurityOpt']) assert.deepEqual(now.HostConfig[k], was.HostConfig[k], k)
    assert(now.Config.User === '0' && now.Config.Env.filter((e) => e.startsWith('UPDATE_REPLACES=')).length === 1)
    assert.equal(s.next, '')
  }
})

it('a broken new updater changes nothing', async (s) => {
  s.publish('one')
  s.start()
  const was = s.now.Id
  s.publish('two', WELL, '/bin/false')
  await s.installing()
  await wait(300, 100, () => s.next)
  docker('kill', `${s.id}-helper`) // and the power goes off just then
  docker('start', `${s.id}-helper`)
  let now
  for (let i = 0; i < 90; i++) { now = await s.say('status'); if (!s.next) break; await rest(1000) }
  assert(now.state === 'idle' && now.last.ok && s.look().State.Running && s.look().Config.Env.includes('WHO=two'), JSON.stringify(now))
  assert.deepEqual([s.now.Id, s.next], [was, ''])
})

it('a power cut while it renews itself', async (s) => {
  s.publish('one')
  s.start()
  s.publish('two')
  await s.installing()
  await wait(2000, 20, () => s.next)
  const both = [`${s.id}-helper`, `${s.id}-helper-next`]
  tried('kill', ...both)
  for (const x of both) tried('start', x) // as Docker does when the machine is back
  await wait(75, 1000, () => !s.next)
  assert(!s.next && s.now.State.Running)
  assert((await s.say('status')).last.ok && s.look().State.Running)
  s.publish('three')
  assert.equal((await s.update()).last.to, 'three')
})

it('without Docker there is no button', async (s) => { // Podman, or a socket somewhere else: it waits quietly instead of starting over and over
  s.publish('one')
  docker('run', '-d', '--name', `${s.id}-helper`, '--network', 'none', '-e', `UPDATE_IMAGE=${s.edge}`, '-v', `${s.id}-door:/run/updates`, '-v', `${EXE}:/updater:ro`, '--user', '0', '--no-healthcheck', '--entrypoint', '/run-updater', s.edge)
  await rest(2000)
  assert(s.now.State.Running && sh(['logs', `${s.id}-helper`]).stderr.includes('no Update button'))
  assert.equal(docker('run', '--rm', '-v', `${s.id}-door:/d`, 'alpine:3', 'ls', '/d'), '')
})

it('a power cut in the middle', async (s) => {
  s.publish('one')
  s.start(8)
  const was = s.look().Id
  s.publish('bad', 'exec sleep 1000')
  await s.installing()
  await wait(100, 100, () => s.data().includes('bad'))
  docker('kill', `${s.id}-helper`)
  assert.notEqual(s.look().Id, was)
  s.helper(3)
  const { last } = await s.until('idle'), c = s.look()
  assert(!last.ok && c.Id === was && c.State.Running && !s.data().includes('bad'))
})

it('refuses what it was not made for', async (s) => {
  s.publish('one')
  s.start()
  const was = s.look().Id
  s.publish('two')
  for (const word of ['install', 'rm -rf /']) assert.equal((await s.say(word)).state, 'idle')
  s.helper(20, `${s.id}-other`)
  assert.match((await s.update()).why, /same data folder/)
  assert.equal(s.look().Id, was)
  assert.equal(await s.say('status', '1001', 1), null) // the door opens to the app's user only
})

const kept = async (s) => (await s.say('status')).copies.map((c) => c.name.split('-')[0])
it('a copy while it runs, and going back to it', async (s) => {
  s.publish('one')
  s.start()
  const was = s.look()
  s.sh('mkdir -p /data/.copy/keys /data/w; echo half > /data/keys/a.db; echo x > /data/keys/a.db-wal; echo whole > /data/.copy/keys/a.db; touch /data/log; (while :; do head -c 100000 /dev/zero >> /data/log; done) & echo $! > /tmp/busy') // a file that never stops growing
  let r = await s.go('copy 2')
  assert(r.copied.ok && r.copies.length === 1 && r.copies[0].size > 100, JSON.stringify(r))
  assert.equal(s.look().State.StartedAt, was.State.StartedAt) // it went on all the while
  s.sh('kill $(cat /tmp/busy); rm /data/log; echo changed > /data/keys/a; touch /data/later')
  r = await s.go(`restore ${r.copies[0].name}`)
  assert(r.restored.ok && r.restored.of === r.copies.at(-1).at, JSON.stringify(r))
  const c = s.look()
  assert(c.Id === was.Id && c.State.Health.Status === 'healthy' && c.State.StartedAt !== was.State.StartedAt)
  assert.deepEqual(s.data("cat /data/keys/a /data/keys/a.db; ls -A /data /data/keys; stat -c '%u %a' /data/keys/a"), ['secret', 'whole', '/data:', 'keys', 'link', 'log', 'new-one', 'only-bad', 'only-two', 'ran', 'w', '/data/keys:', 'a', 'a.db', '1000', '600'])
  assert.deepEqual(await kept(s), ['undo', 'copy']) // and back again: what it had was kept
  assert((await s.go(`restore ${r.copies[0].name}`)).restored.ok)
  assert.deepEqual(s.data('cat /data/keys/a; ls /data/later'), ['changed', '/data/later'])
  for (let i = 0; i < 3; i++) { await rest(1100); await s.go('copy 2') }
  assert.deepEqual((await kept(s)).sort(), ['copy', 'copy', 'undo', 'undo'])
  for (const bad of ['restore ../state.json', 'restore /etc/passwd', 'restore copy-1.tar.gz', 'restore']) assert.match((await s.go(bad)).why, /gone/)
})

it('a copy that does not start, or cannot be read, changes nothing', async (s) => {
  s.publish('one', `test -e /data/broken && exit 1; ${WELL}`)
  s.start(8)
  s.sh('touch /data/broken')
  const { name } = (await s.go('copy 7')).copies[0]
  s.sh('rm /data/broken; touch /data/mine')
  const r = await s.go(`restore ${name}`)
  assert(!r.restored.ok && r.restored.why, JSON.stringify(r))
  assert(s.look().State.Running)
  assert.deepEqual(s.data("ls /data/mine /data/broken 2>/dev/null; ls -A /data | grep -c '^[.]' || true"), ['/data/mine', '0'])
  const began = s.look().State.StartedAt
  docker('run', '--rm', '-v', `${s.id}-backups:/b`, 'alpine:3', 'sh', '-c', `head -c 200 /b/${name} > /b/x; cat /b/x > /b/${name}`)
  assert.match((await s.go(`restore ${name}`)).why, /can't be read/)
  assert.equal(s.look().State.StartedAt, began) // noticed before anything is stopped
})

for (const step of ['copy', 'back', 'start']) it(`a power cut while it restores (${step})`, async (s) => {
  s.publish('one')
  s.start()
  s.sh('head -c 60000000 /dev/urandom > /data/big') // so that each step takes a moment
  const { name } = (await s.go('copy 7')).copies[0], helper = `${s.id}-helper`
  s.sh('touch /data/later')
  await s.say(`restore ${name}`)
  await wait(600, 20, () => JSON.parse(docker('exec', helper, 'cat', '/backups/state.json')).restoring?.step === step)
  docker('kill', helper)
  docker('start', helper)
  const r = await s.until('idle')
  assert.equal(r.restored.ok, step !== 'copy', JSON.stringify(r))
  assert(s.look().State.Running)
  assert.deepEqual(s.data('ls -A /data').sort(), ['big', 'keys', 'link', 'new-one', 'only-bad', 'only-two', 'ran', ...(step === 'copy' ? ['later'] : [])].sort())
})

describe('the updater', { skip }, () => { for (const [name, f] of all) test(name, (t) => f(new Place(t))) })
