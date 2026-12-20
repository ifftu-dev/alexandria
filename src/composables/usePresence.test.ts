import { afterEach, expect, test, vi } from 'vitest'

import { lastSeenDot, placesFrom, seenDot, seenFor } from '@/utils/presence'

const t = (key: string, values?: Record<string, unknown>) => `${key}${values ? ` ${JSON.stringify(values)}` : ''}`
// Sunday 20 Dec 2026, 14:47 local time.
const NOW = Math.floor(new Date(2026, 11, 20, 14, 47).getTime() / 1000)
const MIN = 60
const DAY = 86_400

test('roughly shows 5-minute steps under an hour, then today, then this week, then nothing', () => {
  expect(lastSeenDot(NOW - 2 * MIN, 'roughly', NOW, t, 'en')).toEqual({ kind: 'recent', label: 'settings.presence.seen.minutes {"n":5}' })
  expect(lastSeenDot(NOW - 17 * MIN, 'roughly', NOW, t, 'en')).toEqual({ kind: 'recent', label: 'settings.presence.seen.minutes {"n":15}' })
  expect(lastSeenDot(NOW - 3 * 60 * MIN, 'roughly', NOW, t, 'en')).toEqual({ kind: 'earlier', label: 'settings.presence.seen.today' })
  expect(lastSeenDot(NOW - 2 * DAY, 'roughly', NOW, t, 'en')).toEqual({ kind: 'earlier', label: 'settings.presence.seen.thisWeek' })
  expect(lastSeenDot(NOW - 8 * DAY, 'roughly', NOW, t, 'en')).toBeNull()
})

test('recently is one amber label for under a day, else nothing', () => {
  expect(lastSeenDot(NOW - 5 * 60 * MIN, 'recently', NOW, t, 'en')).toEqual({ kind: 'recent', label: 'settings.presence.seen.recently' })
  expect(lastSeenDot(NOW - DAY, 'recently', NOW, t, 'en')).toBeNull()
})

test('exact shows the time, then the weekday, then the date up to 30 days', () => {
  expect(lastSeenDot(NOW - 15 * MIN, 'exact', NOW, t, 'en-GB')?.label).toBe('settings.presence.seen.at {"time":"14:32"}')
  expect(lastSeenDot(NOW - 2 * DAY, 'exact', NOW, t, 'en-GB')?.label).toBe('settings.presence.seen.dayAt {"day":"Fri","time":"14:47"}')
  expect(lastSeenDot(NOW - 8 * DAY, 'exact', NOW, t, 'en-GB')?.label).toBe('settings.presence.seen.on {"when":"12 Dec"}')
  expect(lastSeenDot(NOW - 31 * DAY, 'exact', NOW, t, 'en-GB')).toBeNull()
})

test('each bucket the backend hands over has one label, and nothing finer', () => {
  expect(seenDot({ kind: 'minutes', minutes: 25 }, NOW, t, 'en')).toEqual({ kind: 'recent', label: 'settings.presence.seen.minutes {"n":25}' })
  expect(seenDot({ kind: 'today' }, NOW, t, 'en')).toEqual({ kind: 'earlier', label: 'settings.presence.seen.today' })
  expect(seenDot({ kind: 'this_week' }, NOW, t, 'en')).toEqual({ kind: 'earlier', label: 'settings.presence.seen.thisWeek' })
  expect(seenDot({ kind: 'recently' }, NOW, t, 'en')).toEqual({ kind: 'recent', label: 'settings.presence.seen.recently' })
  expect(seenDot({ kind: 'exact', at: NOW - 15 * MIN }, NOW, t, 'en-GB')?.label).toBe('settings.presence.seen.at {"time":"14:32"}')
})

test('a week starts on Monday, so last Sunday is no longer this week', () => {
  expect(seenFor(NOW - 6 * DAY, 'roughly', NOW)).toEqual({ kind: 'this_week' })
  expect(seenFor(NOW - 7 * DAY, 'roughly', NOW)).toBeNull()
})

test('a stored list of places keeps only known places; nothing stored means the defaults', () => {
  expect([...placesFrom(['chat', 'nowhere', 'search'])]).toEqual(['chat', 'search'])
  expect([...placesFrom(null)]).toEqual(['members', 'chat', 'tutoring', 'team', 'guardian'])
})

// ── The composable ─────────────────────────────────────────────────

function entry(key: string, kind: string, value: string) {
  return { key, scope: 'sync', category: 'Privacy', label: key, description: '', kind, default_value: value, current_value: value, is_default: true }
}

async function loadPresence(views: unknown[], showIn = '["members","chat","tutoring","team","guardian"]') {
  vi.resetModules()
  const settings = [
    entry('presence.audience', 'string', 'shared'),
    entry('presence.last_seen', 'string', 'roughly'),
    entry('presence.hide_last_seen', 'bool', 'false'),
    entry('presence.show_in', 'json', showIn),
    entry('presence.children_same', 'bool', 'true'),
  ]
  const invoke = vi.fn(async (command: string, _args?: Record<string, unknown>) => {
    switch (command) {
      case 'list_settings': return settings
      case 'presence_list': return views
      case 'presence_mine': return { supervised: false, reach: 'shared', last_seen: 'roughly', rules: null, guardian_name: null }
      default: return undefined
    }
  })
  vi.doMock('./useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
  vi.doMock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }))
  const { useSettings } = await import('./useSettings')
  await useSettings().initialize()
  const { startPresence, usePresence } = await import('./usePresence')
  const { createApp } = await import('vue')
  const { i18n } = await import('@/i18n')
  startPresence()
  let presence!: ReturnType<typeof usePresence>
  createApp({ setup() { presence = usePresence(); return () => null } }).use(i18n).mount(document.createElement('div'))
  await vi.waitFor(() => expect(presence.views.value.size).toBe(views.length))
  return { presence, invoke }
}

afterEach(() => {
  for (const module of ['./useLocalApi', '@tauri-apps/api/event']) vi.doUnmock(module)
  vi.useRealTimers()
})

test('someone open now shows green in a place I turned on, and nothing in one I turned off', async () => {
  const { presence } = await loadPresence([{ did: 'did:asha', state: 'open', seen: null }])
  expect(presence.presenceFor('did:asha', 'members')).toEqual({ kind: 'open', label: 'Open now' })
  expect(presence.presenceFor('did:asha', 'search')).toBeNull()
  expect(presence.presenceFor('did:nobody-heard', 'members')).toBeNull()
  expect(presence.presenceFor(null, 'members')).toBeNull()
})

test('a last seen shows in the words its owner allowed', async () => {
  const { presence } = await loadPresence([{ did: 'did:tom', state: 'away', seen: { kind: 'recently' } }], '["chat"]')
  expect(presence.presenceFor('did:tom', 'chat')).toEqual({ kind: 'recent', label: 'Seen recently' })
  expect(presence.presenceFor('did:tom', 'members')).toBeNull()
})

test('it tells the backend whether Alexandria is on screen and writes choices to settings', async () => {
  const { presence, invoke } = await loadPresence([])
  expect(invoke).toHaveBeenCalledWith('presence_set_on_screen', { onScreen: expect.any(Boolean) })
  await presence.setPlaces(['members', 'search'])
  expect(invoke).toHaveBeenCalledWith('set_setting', { key: 'presence.show_in', value: '["members","search"]' })
  await presence.setChildRules(['link-1', 'link-2'], { audience: 'guardian', last_seen: 'hidden' })
  expect(invoke).toHaveBeenCalledWith('presence_set_child_rules', { linkIds: ['link-1', 'link-2'], audience: 'guardian', lastSeen: 'hidden' })
})
