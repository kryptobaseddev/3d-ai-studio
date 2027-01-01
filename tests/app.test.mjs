// The whole app as people meet it: the web server in front, the engine behind. Needs a build of web/.
import assert from 'node:assert/strict'
import { createHmac } from 'node:crypto'
import { connect } from 'node:net'
import { test } from 'node:test'
import { ME, Site, built, cookies, folder, rest } from './kit.mjs'

const open = (t, more) => Site.open(t, folder(t), more)
const up = '/api/auth/sign-up/email', into = '/api/auth/sign-in/email'

test('one owner and a real login', { skip: built }, async (t) => {
  const s = await open(t), out = { cookie: null }
  const first = await s.go('/')
  assert([302, 307].includes(first.status) && first.headers.location.endsWith('/welcome'))
  assert.equal((await s.go('/api/home')).status, 401)
  assert.equal((await s.go(up, { ...ME, password: 'short' })).status, 400)
  await s.join()
  assert.equal((await s.go('/api/jobs')).status, 200)
  assert.equal((await s.go(up, { ...ME, email: 'eve@example.com' }, out)).status, 403)
  assert.equal((await s.go(into, { ...ME, password: 'wrong horse' }, out)).status, 401)
  const { code } = (await s.go('/api/auth/pair/start', {})).json // the QR code for a phone
  assert.equal((await s.go('/api/auth/pair/start', {}, out)).status, 401)
  const phone = await s.go('/api/auth/pair/finish', { code }, out)
  assert.equal(phone.status, 200)
  assert.equal((await s.go('/api/jobs', undefined, { cookie: cookies(phone) })).status, 200)
  assert((await s.go('/api/auth/pair/finish', { code }, out)).status >= 400)
})

test('outsiders and agents stay out', { skip: built }, async (t) => {
  const s = await (await open(t)).join(), status = async (...a) => (await s.go(...a)).status
  assert.equal(await status('/', undefined, { cookie: null, headers: { Host: 'evil.example' } }), 403) // DNS rebinding
  assert.equal(await status('/api/jobs', undefined, { headers: { Origin: 'https://evil.example' } }), 403)
  assert.equal(await status('/api/account/agent', {}, { headers: { 'X-App': '' } }), 403) // another site's form
  for (const headers of [{ 'X-Person': 'x' }, { 'X-Private': '1' }, { 'X-Engine-Secret': 'x', 'X-Person': 'x' }]) {
    assert.equal(await status('/api/jobs', undefined, { cookie: null, headers }), 401) // the engine's own headers mean nothing here
  }
  assert.equal(await status('/api/printer/allow', {}, { headers: { 'X-Private': '1' } }), 400) // still an ordinary call by a person
  const { key } = (await s.go('/api/account/agent', {})).json, agent = { cookie: null, headers: { Authorization: `Bearer ${key}` } }
  const ask = { jsonrpc: '2.0', id: 1, method: 'tools/list' }
  assert.deepEqual([await status('/mcp', ask, agent), await status('/mcp', ask, { cookie: null })], [200, 401])
  assert.equal(await status('/api/print/approve', {}, agent), 401)
  const csp = (await s.go('/welcome', undefined, { cookie: null })).headers['content-security-policy']
  assert(!csp.split('script-src')[1].split(';')[0].includes("'unsafe-inline'"))
})

test('plain web calls for agents: the same tools, with the same key', { skip: built }, async (t) => {
  const s = await (await open(t)).join(), { key } = (await s.go('/api/account/agent', {})).json, agent = { cookie: null, headers: { Authorization: `Bearer ${key}` } }
  for (const path of ['/api/v1', '/api/v1/tools']) assert.equal((await s.go(path, undefined, { cookie: null })).status, 401, path)
  const described = (await s.go('/api/v1', undefined, agent)).json, tools = (await s.go('/api/v1/tools', undefined, agent)).json
  const listed = (await s.go('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/list' }, agent)).json.result.tools.map((x) => x.name)
  const names = (tools.tools ?? tools).map((x) => x.name)
  assert(described.openapi.startsWith('3.1') && names.length > 80)
  for (const n of listed.filter((x) => !['find_tools', 'use_tool', 'load_skill'].includes(x))) assert(names.includes(n) && described.paths[`/api/v1/tools/${n}`], n)
  const made = await s.go('/api/v1/tools/design_make', { tool: 'name_sign', params: { text: 'Ada' } }, agent)
  assert.equal(made.status, 200, made.body.toString())
  assert(made.json.result)
  assert.equal((await s.go('/api/v1/tools/no_such_tool', {}, agent)).status, 404)
  assert(names.every((n) => !/approve|hands_on/.test(n))) // starting a print stays the person's
})

test('dropped connections do not stop the app', { skip: built }, async (t) => {
  const s = await (await open(t)).join(), mine = [...s.cookies].map(([k, v]) => `${k}=${v}`).join('; ')
  for (let n = 0; n < 15; n++) {
    const c = connect(s.port, '127.0.0.1')
    c.on('error', () => {})
    c.write(`POST /api/upload HTTP/1.1\r\nHost: 127.0.0.1:${s.port}\r\nCookie: ${mine}\r\nX-App: 1\r\nContent-Length: 9000\r\n\r\nhalf`)
    await rest(30)
    c.destroy()
  }
  await rest(500)
  assert.equal((await s.go('/api/jobs')).status, 200)
})

const guesses = async (s, from) => {
  const got = []
  for (let n = 0; n < 12; n++) got.push((await s.go(into, { ...ME, password: 'wrong horse' }, { cookie: null, headers: { 'X-Forwarded-For': from(n) } })).status)
  return got.slice(-2)
}
test('a stranger behind the proxy cannot lock the owner out', { skip: built }, async (t) => {
  const s = await (await open(t, { STUDIO3D_PROXIES: '10.9.0.0/16, 127.0.0.1' })).join()
  assert.deepEqual(await guesses(s, (n) => `9.9.9.${n}, 203.0.113.5`), [429, 429]) // what a caller writes itself comes first, and is not believed
  assert.equal((await s.go(into, ME, { cookie: null, headers: { 'X-Forwarded-For': '198.51.100.7' } })).status, 200)
})
test('without a known proxy nobody can pretend to be someone else', { skip: built }, async (t) => {
  const s = await (await open(t)).join()
  assert.deepEqual(await guesses(s, (n) => `203.0.113.${n}`), [429, 429])
})

/** What an authenticator app shows. */
function code(uri, ahead = 0) {
  const letters = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567', bits = [...new URL(uri).searchParams.get('secret')].map((c) => letters.indexOf(c).toString(2).padStart(5, '0')).join('')
  const key = Buffer.from(bits.match(/.{8}/g).map((b) => parseInt(b, 2))), at = Buffer.alloc(8)
  at.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30_000) + ahead))
  const d = createHmac('sha1', key).update(at).digest()
  return String((d.readUInt32BE(d.at(-1) & 15) & 0x7fffffff) % 1e6).padStart(6, '0')
}
test('two step sign in', { skip: built }, async (t) => {
  const s = await (await open(t)).join(), pw = { password: ME.password }, two = '/api/auth/two-factor'
  const enter = async () => { const r = await s.go(into, ME, { cookie: null }); return [r, cookies(r).split('; ').filter((c) => !c.endsWith('=')).join('; ')] }
  const jobs = async (cookie) => (await s.go('/api/jobs', undefined, { cookie })).status
  assert.equal((await s.go(`${two}/enable`, { password: 'wrong horse' })).status, 400)
  const setup = (await s.go(`${two}/enable`, pw)).json
  assert.equal(await jobs((await enter())[1]), 200) // not on until a code was right
  assert.equal((await s.go(`${two}/verify-totp`, { code: code(setup.totpURI) })).status, 200)

  const [r, half] = await enter()
  assert(r.status === 200 && r.json.twoFactorRedirect === true)
  assert.equal(await jobs(half), 401) // the password alone opens nothing
  assert.equal((await s.go(`${two}/verify-totp`, { code: '000000' }, { cookie: half })).status, 401)
  const good = await s.go(`${two}/verify-totp`, { code: code(setup.totpURI, 1) }, { cookie: half })
  assert.equal(good.status, 200)
  assert.equal(await jobs(cookies(good)), 200)
  for (const want of [200, 401]) { // a backup code works once
    assert.equal((await s.go(`${two}/verify-backup-code`, { code: setup.backupCodes[0] }, { cookie: (await enter())[1] })).status, want)
  }
  assert.equal((await s.go(`${two}/disable`, pw)).status, 200)
  assert(!('twoFactorRedirect' in (await enter())[0].json))
})

test('a shared link and an installed app have their pictures', { skip: built }, async (t) => {
  // Someone who is not signed in, such as a messaging app, sees the picture; a phone finds every icon the manifest names.
  const s = await open(t, { STUDIO3D_URL: 'https://bambuly.example.com/' }), get = (p) => s.go(p, undefined, { cookie: null })
  const page = (await get('/welcome')).body.toString()
  assert(page.includes('<meta property="og:image" content="https://bambuly.example.com/share.jpg"') && page.includes('content="summary_large_image"'))
  const share = await get('/share.jpg')
  assert(share.status === 200 && share.headers['content-type'] === 'image/jpeg' && share.body.length < 300_000)
  let at = 2
  while (![0xc0, 0xc2].includes(share.body[at + 1])) at += 2 + share.body.readUInt16BE(at + 2) // to where a JPEG says its size
  assert.deepEqual([share.body.readUInt16BE(at + 7), share.body.readUInt16BE(at + 5)], [1200, 630])
  const { icons } = (await get('/app.webmanifest')).json
  assert.deepEqual([...new Set(icons.map((i) => i.purpose))].sort(), ['any', 'maskable', 'monochrome'])
  for (const i of icons.filter((x) => x.type === 'image/png')) {
    const { body } = await get(i.src)
    assert.equal(`${body.readUInt32BE(16)}x${body.readUInt32BE(20)}`, i.sizes)
  }
  for (const link of ['/favicon.ico', '/icon-180.png']) assert(page.includes(`href="${link}"`) && (await get(link)).status === 200)
})
