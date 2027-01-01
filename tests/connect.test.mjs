// Agents that sign in, such as claude.ai: from the first refused call to a working one. Needs a build of web/.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { join } from 'node:path'
import { test } from 'node:test'
import { ME, ROOT, Site, built, cookies, folder } from './kit.mjs'

const it = (name, f) => test(name, { skip: built }, f)
const HOSTED = 'https://claude.ai/oauth/hosted', CODE = 'https://claude.ai/oauth/code', BACK = 'https://claude.ai/api/mcp/auth_callback', SECRET = 'a'.repeat(50)
const call = (name, args = {}) => ({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }), LIST = call('designs_list')
const DAY = 86_400

/** The app, its first person, and everything an agent's server does. */
async function open(t) {
  const s = await Site.open(t, folder(t), { NODE_OPTIONS: `--import=${join(ROOT, 'tests/fakes/clients.mjs')}` })
  await s.join()
  const mine = [...s.cookies].map(([k, v]) => `${k}=${v}`).join('; '), base = `http://localhost:${s.port}`, here = { Host: `localhost:${s.port}`, Origin: base } // the app's own address here is localhost
  const as = (cookie, path, body, headers = {}) => s.go(path, body, { cookie, headers })
  const o = {
    s, mine, base, as,
    form: (path, fields) => s.go(path, new URLSearchParams(fields).toString(), { cookie: null, headers: { 'Content-Type': 'application/x-www-form-urlencoded', Host: here.Host, Origin: undefined, 'X-App': undefined } }),
    mcp: (token, body = LIST) => as(null, '/mcp', body, { ...here, ...(token ? { Authorization: `Bearer ${token}` } : {}) }),
    ask: (cookie = mine, client = HOSTED, back = BACK, more = {}) => as(cookie, `/api/auth/oauth2/authorize?${new URLSearchParams({ response_type: 'code', client_id: client, redirect_uri: back, state: '12345', scope: 'mcp offline_access', resource: `${base}/mcp`,
      code_challenge: createHash('sha256').update(SECRET).digest('base64url'), code_challenge_method: 'S256', ...more })}`, undefined, here),
    /** The signed request, as the Allow page sends it back. */
    async packed(r) {
      assert(r.status === 302 && r.headers.location.includes('/connect/start?'), r.headers.location)
      const next = await as(null, `/connect/start?${r.headers.location.split('?').slice(1).join('?')}`)
      assert.equal(next.status, 302)
      return Buffer.from(next.headers.location.split('q=q')[1], 'base64url').toString()
    },
    answer: (cookie, query, yes = true) => as(cookie, '/api/auth/oauth2/consent', { accept: yes, oauth_query: query }, here),
    async connect(cookie = mine, client = HOSTED, back = BACK) {
      const r = await o.answer(cookie, await o.packed(await o.ask(cookie, client, back)))
      assert.equal(r.status, 200, r.body.toString())
      const url = new URL(r.json.url)
      assert(r.json.url.startsWith(`${back}?`) && url.searchParams.get('state') === '12345')
      const got = await o.form('/api/auth/oauth2/token', { grant_type: 'authorization_code', code: url.searchParams.get('code'), redirect_uri: back, client_id: client, code_verifier: SECRET, resource: `${base}/mcp` })
      assert.equal(got.status, 200, got.body.toString())
      return got.json
    },
    agents: async (cookie = mine) => (await as(cookie, '/api/account')).json.agents,
    listed: async (cookie = mine) => (await as(cookie, '/api/connected')).json,
    async checked(id) { const r = await as(mine, '/api/connected', { do: 'check', id }); assert.equal(r.status, 200); return r.json.lines.map((x) => `${x.is} ${x.says.split(' ')[0]}`) },
    /** An admin adds someone, who then opens their link and chooses a password. */
    async add() {
      const a = await as(mine, '/api/auth/people/add', { name: 'Ben', email: 'ben@example.com', role: null, extra: ['share', 'agents'] })
      assert.equal(a.status, 200, a.body.toString())
      const r = await as(null, '/api/auth/people/join', { code: a.json.code, password: 'battery staple' })
      assert(r.status === 200 && !r.json.signIn)
      return [a.json.id, cookies(r)]
    },
  }
  return o
}

it('Claude finds the way in', async (t) => {
  const o = await open(t), here = { Host: `localhost:${o.s.port}`, Origin: o.base }, r = await o.mcp()
  assert.equal(r.status, 401)
  const where = r.headers['www-authenticate'].split('resource_metadata="')[1].split('"')[0]
  const page = (await o.as(null, where.replace(o.base, ''), undefined, here)).json
  assert.deepEqual([page.resource, page.resource_name], [`${o.base}/mcp`, 'Bambuly MCP'])
  const [issuer] = page.authorization_servers, at = (await o.as(null, `/.well-known/oauth-authorization-server${issuer.replace(o.base, '')}`, undefined, here)).json
  assert(at.issuer === issuer && at.client_id_metadata_document_supported === true && at.token_endpoint_auth_methods_supported.includes('none'))
  assert.deepEqual(at.code_challenge_methods_supported, ['S256'])
  assert(at.scopes_supported.includes('offline_access') && !('registration_endpoint' in at))
})

it('an agent signs in as the person who allowed it', async (t) => {
  const o = await open(t), got = await o.connect(), first = await o.mcp(got.access_token)
  assert(first.status === 200 && 'result' in first.json)
  const [a] = await o.agents()
  assert.deepEqual([a.name, a.site, a.prints, a.credits], ['Claude', 'claude.ai', false, false])
  const fresh = (await o.form('/api/auth/oauth2/token', { grant_type: 'refresh_token', refresh_token: got.refresh_token, client_id: HOSTED })).json
  assert.equal((await o.mcp(fresh.access_token)).status, 200)
  assert.equal((await o.as(null, '/api/jobs', undefined, { Authorization: `Bearer ${fresh.access_token}` })).status, 401) // a token opens /mcp and nothing else
  assert.equal((await o.mcp(`${fresh.access_token.slice(0, -8)}AAAAAAAA`)).status, 401)
  // removed in Settings: out at once, and back only when the person says so again
  assert.equal((await o.as(o.mine, '/api/account/agent/remove', { id: a.id })).status, 200)
  const out = await o.mcp(fresh.access_token)
  assert(out.status === 401 && out.headers['www-authenticate'].includes('resource_metadata'))
  await o.packed(await o.ask())
  assert.deepEqual(await o.agents(), [])
})

it('switches stay, and people stay apart', async (t) => {
  const o = await open(t), [benId, ben] = await o.add()
  await o.connect()
  const [mine] = await o.agents()
  await o.as(o.mine, '/api/account/agent/allow', { id: mine.id, what: 'prints', on: true })
  const his = await o.connect(ben), [a] = await o.agents(ben)
  assert(a.id !== mine.id && a.prints === false)
  await o.connect()
  assert.deepEqual((await o.agents()).map((x) => x.prints), [true])
  assert.equal((await o.mcp(his.access_token)).status, 200)
  assert.equal((await o.as(o.mine, '/api/auth/people/change', { id: benId, blocked: true })).status, 200)
  assert.equal((await o.mcp(his.access_token)).status, 401)
})

it('an agent that signed in needs the switch for reports too', async (t) => {
  const o = await open(t), { access_token: token } = await o.connect(), ask = call('report_prepare', { kind: 'idea', title: 'A clock', want: 'See the time.', why: 'It is small.' })
  const names = async () => (await o.as(o.mine, '/api/report/prepared')).json.waiting.map((r) => r.agent)
  assert((await o.mcp(token, ask)).body.includes('only the person can allow this'))
  assert.deepEqual(await names(), [])
  const [a] = await o.agents()
  assert.equal(a.reports, false)
  assert.equal((await o.as(o.mine, '/api/account/agent/allow', { id: a.id, what: 'reports', on: true })).status, 200)
  assert((await o.mcp(token, ask)).body.includes('Nothing was sent'))
  assert.deepEqual(await names(), ['Claude'])
  assert.equal((await o.as(null, '/api/report/prepared', undefined, { Authorization: `Bearer ${token}` })).status, 401)
  await o.as(o.mine, '/api/account/agent/remove', { id: a.id })
  assert.equal((await o.mcp(token, ask)).status, 401)
  assert.deepEqual(await names(), ['Claude'])
})

it('Claude Code comes back on any port', async (t) => {
  const o = await open(t)
  assert.equal((await o.mcp((await o.connect(o.mine, CODE, 'http://localhost:53118/callback')).access_token)).status, 200)
})

it('what is refused', async (t) => {
  const o = await open(t)
  // someone else's address to go back to, and no address of its own
  for (const [client, back] of [[HOSTED, 'https://evil.example/cb'], ['https://claude.ai/oauth/unknown', BACK], ['made-up', BACK]]) {
    const where = (await o.ask(o.mine, client, back)).headers.location ?? ''
    assert(!where.includes('/connect/start') && !where.includes('evil.example'), where)
  }
  const query = await o.packed(await o.ask())
  assert.equal((await o.answer(o.mine, query.replace('claude.ai', 'evil.example'))).status, 400) // changed on the way
  assert.equal((await o.answer(null, query)).status, 401) // nobody signed in
  const no = await o.answer(o.mine, query, false)
  assert(no.status === 200 && no.json.url.includes('error=access_denied'))
  assert.deepEqual(await o.agents(), [])
  assert((await o.ask(o.mine, HOSTED, BACK, { prompt: 'none' })).headers.location.includes('/connect/start')) // asks again even when the agent says it needn't
  await o.packed(await o.ask(null)) // signed out, the same page is where they sign in first
})

it("the plugin's other addresses are shut", async (t) => {
  const o = await open(t)
  for (const path of ['oauth2/create-client', 'oauth2/register', 'oauth2/get-clients', 'oauth2/userinfo', 'oauth2/introspect', 'oauth2/continue', 'admin/oauth2/create-client', 'admin/oauth2/resources',
    'admin/oauth2/resources/x', '%6fauth2/get-clients', 'oauth2/consent/', 'token', 'admin/list-users']) {
    for (const body of [undefined, {}]) assert.equal((await o.as(o.mine, `/api/auth/${path}`, body)).status, 404, path)
  }
})

it('no sign in for agents without a safe address', async (t) => {
  const s = await Site.open(t, folder(t), { STUDIO3D_URL: 'http://192.168.1.20:8765' }), out = { cookie: null }
  const r = await s.go('/mcp', LIST, { cookie: null, headers: { Host: '192.168.1.20:8765', Origin: 'http://192.168.1.20:8765' } })
  assert.deepEqual([r.status, r.headers['www-authenticate']], [401, 'Bearer'])
  for (const path of ['/.well-known/oauth-protected-resource/mcp', '/api/auth/oauth2/authorize?client_id=x']) assert.equal((await s.go(path, undefined, out)).status, 404, path)
})

it('the Allow page without a request says so', async (t) => {
  const o = await open(t)
  for (const q of ['', '?q=', '?q=1', '?q=qAAAA', `?q=q${'A'.repeat(9000)}`]) {
    assert([302, 307].includes((await o.as(null, `/connect${q}`)).status), q) // signed out: sign in first
    let r = await o.as(o.mine, `/connect${q}`)
    if (r.status === 307) { // the router drops what makes no sense
      assert(r.headers.location.endsWith('/connect'))
      r = await o.as(o.mine, '/connect')
    }
    assert(r.status === 200 && r.body.includes('Start again'), q)
  }
})

it('connections tell what is used', async (t) => {
  const o = await open(t), got = await o.connect(), one = async () => (await o.listed()).agents[0]
  let a = await one()
  assert(a.site === 'claude.ai' && a.seen === null && a.used === null && a.until > a.made + 20 * DAY)
  // looking at what there is, is not using it
  const hello = { jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', clientInfo: { name: 'claude-ai', version: '1.2' } } }
  const { serverInfo } = (await o.mcp(got.access_token, hello)).json.result
  assert.deepEqual([serverInfo.title, serverInfo.icons[0].src], ['Bambuly MCP', `${o.base}/icon-192.png`])
  a = await one()
  assert(a.seen && a.used === null)
  assert.deepEqual([a.app, a.version, a.month], ['claude-ai', '1.2', 0])
  for (let n = 0; n < 3; n++) await o.mcp(got.access_token)
  a = await one()
  assert(a.used)
  assert.deepEqual([a.last, a.today, a.month], [{ tool: 'designs_list', ok: true }, 3, 3])
  await o.mcp(got.access_token, call('use_tool', { name: 'print_get', inputs: { job: 'nothing' } }))
  a = await one()
  assert.deepEqual([a.last, a.today], [{ tool: 'print_get', ok: false }, 4])
  assert((await o.checked(a.id)).includes('good Signed'))
  // the sign-in still counts after it has renewed itself, and no longer once it was taken back
  const fresh = (await o.form('/api/auth/oauth2/token', { grant_type: 'refresh_token', refresh_token: got.refresh_token, client_id: HOSTED })).json
  assert((await one()).until > 0)
  await o.form('/api/auth/oauth2/revoke', { token: fresh.refresh_token, token_type_hint: 'refresh_token', client_id: HOSTED })
  assert.equal((await one()).until, 0)
  assert((await o.checked(a.id)).includes('bad Its'))
})

it('connections have names and stay with their person', async (t) => {
  const o = await open(t), [, ben] = await o.add(), me = o.mine, status = async (...x) => (await o.as(...x)).status
  const names = async (who) => (await o.listed(who)).agents.map((a) => a.name), rename = (who, id, name) => status(who, '/api/account/agent/rename', { id, name })
  await o.as(me, '/api/account/agent', { name: 'Claude Code' })
  const { id } = (await o.as(me, '/api/account/agent', { name: 'Claude Code' })).json
  assert.deepEqual(await names(me), ['Claude Code', 'Claude Code 2'])
  assert.deepEqual([await rename(me, id, 'Mac mini'), await rename(me, id, '  '), await rename(ben, id, 'Mine'), await status(ben, '/api/connected', { do: 'check', id })], [200, 400, 400, 400])
  assert.deepEqual([await names(me), await names(ben)], [['Claude Code', 'Mac mini'], []])

  const { code } = (await o.as(me, '/api/auth/pair/start', {})).json, phone = cookies(await o.as(null, '/api/auth/pair/finish', { code }, { 'User-Agent': 'iPhone Safari' }))
  const { devices } = await o.listed(me), other = devices.find((d) => !d.here)
  assert(devices.length === 2 && other.what === 'iPhone, Safari' && !('token' in other))
  assert.equal(await status(me, '/api/connected', { do: 'name', id: other.id, name: 'My phone' }), 200)
  for (const what of [{ do: 'name', name: 'x' }, { do: 'end' }]) assert.equal(await status(ben, '/api/connected', { ...what, id: other.id }), 400)
  assert.deepEqual((await o.listed(phone)).devices.filter((d) => d.here).map((d) => d.name), ['My phone'])
  assert.equal(await status(me, '/api/connected', { do: 'end', id: other.id }, { 'X-App': '' }), 403)
  assert.equal(await status(me, '/api/connected', { do: 'end', id: other.id }), 200)
  assert.equal(await status(phone, '/api/connected'), 401)
  assert.equal((await o.listed(me)).devices.length, 1)
  assert.equal(await status(null, '/api/connected'), 401)
})
