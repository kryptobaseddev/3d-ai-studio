// Several people in one app.
import assert from 'node:assert/strict'
import { ME, Site, cookies, folder } from '../kit.mjs'
import { corner } from './solids.mjs'

export const BEN = { name: 'Ben', email: 'ben@example.com' }, CAT = { name: 'Cat', email: 'cat@example.com' }, RIGHTS = ['prints', 'filament', 'settings', 'share', 'agents', 'chat', 'credits'], NEW = 'battery staple'
/** What to send for a person who may do these. Everyone may share and connect agents unless a test says otherwise. */
export const has = ({ admin = false, ...may } = {}) => ({ role: admin ? 'admin' : null, extra: Object.entries({ share: true, agents: true, ...may }).filter(([, on]) => on).map(([k]) => k) })

/** The app and its first person. `as(who)` asks as someone: `.ok()` must work, `.code()` is only the status. */
export async function open(t, { home = folder(t), more, join: first = true } = {}) {
  const s = await Site.open(t, home, more)
  const as = (cookie) => {
    const go = (path, body, o = {}) => s.go(path, body, { cookie, ...o })
    return Object.assign(go, { cookie, code: async (...a) => (await go(...a)).status, ok: async (...a) => { const r = await go(...a); assert.equal(r.status, 200, `${a[0]}: ${r.body}`); return r.json } })
  }
  const no = as(null), h = { s, home, as, no, me: null }
  if (first) { const r = await no('/api/auth/sign-up/email', ME); assert.equal(r.status, 200, r.body.toString()); h.me = as(cookies(r)) }
  /** An admin adds someone, who then opens their link and chooses a password. */
  h.add = async (who = BEN, may = {}, by = h.me) => {
    const { id, code } = await by.ok('/api/auth/people/add', { ...who, ...has(may) }), r = await no('/api/auth/people/join', { code, password: NEW })
    assert(r.status === 200 && !r.json.signIn)
    return Object.assign(as(cookies(r)), { id })
  }
  h.people = () => h.me.ok('/api/auth/people/list')
  h.person = async (id) => (await h.people()).people.find((p) => p.id === id)
  h.agent = async (who) => {
    const { id, key } = await who.ok('/api/account/agent', { name: 'Laptop' })
    const use = async (name, args = {}) => { const r = await no('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }, { headers: { Authorization: `Bearer ${key}` } }); return r.status === 200 ? r.json.result : r.status }
    return Object.assign(use, { id, key })
  }
  return h
}
export const send = (who, name, path = '/api/upload', headers = {}) => who(path, corner(), { headers: { 'Content-Type': 'application/octet-stream', 'X-File-Name': name, ...headers } })
