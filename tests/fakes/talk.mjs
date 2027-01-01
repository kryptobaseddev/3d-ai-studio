// A person in the chat: the whole app with a stand-in for Claude, and sending messages the way the page does.
import { Asker, Site, folder } from '../kit.mjs'
import { KEY, start } from './claude.mjs'

export const HOOK = "def build():\n    w = P['width']\n    return (box(w, 4, 60, center=False) + box(w, 30, 5, center=False)).on_bed()\n"
export const SLIDER = { key: 'width', label: 'Hook width', value: 20, min: 10, max: 40, unit: 'mm' }
/** What came back, event by event. */
export const read = (r) => r.body.toString().split('\n').filter((l) => l.startsWith('data: {')).map((l) => JSON.parse(l.slice(6)))
export const custom = (ev, name) => ev.filter((e) => e.type === 'CUSTOM' && e.name === name).map((e) => e.value)
export const words = (ev) => ev.filter((e) => e.type === 'TEXT_MESSAGE_CONTENT').map((e) => e.delta).join('')
export const errors = (ev) => ev.filter((e) => e.type === 'RUN_ERROR').map((e) => e.message)

export async function talking(t) {
  const home = folder(t), fake = await start(), app = new Asker(t, home)
  t.after(() => fake.close())
  const key = (service, k) => app.ask('keys._keep', { service, key: k })
  await key('claude', KEY)
  const me = await Site.open(t, home, { ANTHROPIC_BASE_URL: fake.url })
  await me.join()
  const body = (chat, what, run, props) => {
    const list = typeof what === 'string' ? [{ type: 'text', content: what }] : what
    return { threadId: chat, runId: run, state: {}, tools: [], context: [], forwardedProps: props, messages: [{ id: `m-${run}`, role: 'user', content: typeof what === 'string' ? what : list, parts: list }] }
  }
  me.post = (chat, what, { run = 'r1', props = {}, headers, on } = {}) => me.go('/api/chat', body(chat, what, run, props), { headers: { 'X-Run-Id': run, ...headers }, on })
  /** Sends a message. `on` hears each event, and false from it leaves the page there. */
  me.say = async (chat, what, { on, ...o } = {}) => {
    let rest = ''
    const r = await me.post(chat, what, { ...o, on: on && ((d) => {
      const lines = (rest + d).split('\n')
      rest = lines.pop()
      for (const l of lines) if (l.startsWith('data: {') && on(JSON.parse(l.slice(6))) === false) return false
    }) })
    if (r.status !== 200) throw new Error(`${r.status} ${r.body}`)
    return read(r)
  }
  return { home, fake, me, key, app, chat: async () => (await me.go('/api/maker/new', {})).json.chat }
}
