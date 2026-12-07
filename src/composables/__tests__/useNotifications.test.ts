import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { AppNotification } from '@/types'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, callback: (event: { payload: unknown }) => void) => Promise<() => void>>(),
  openPath: vi.fn<(path: string | null | undefined) => Promise<void>>(),
  openNotification: vi.fn<(intent: unknown) => Promise<void>>(),
  openLink: vi.fn<(raw: string) => Promise<void>>(),
}))

vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('../usePlatform', () => ({ isMobilePlatform: true }))
vi.mock('@/deeplink/useDeepLinks', () => ({
  useDeepLinks: () => ({ openPath: mocks.openPath, openLink: mocks.openLink, openNotification: mocks.openNotification }),
}))

async function fresh() {
  vi.resetModules()
  return (await import('../useNotifications')).useNotifications()
}

beforeEach(() => {
  mocks.openPath.mockReset().mockResolvedValue()
  mocks.openLink.mockReset().mockResolvedValue()
  mocks.listen.mockReset().mockResolvedValue(() => undefined)
  mocks.invoke.mockReset().mockImplementation(async (command) => {
    if (command === 'notifications_list') return []
    if (command === 'notifications_unread_count') return 0
    return null
  })
})

describe('notification routes', () => {
  it('hands an in-app path to the deep-link runtime', async () => {
    const notifications = await fresh()
    await notifications.openRoute('/interview-room/abc')
    expect(mocks.openPath).toHaveBeenCalledWith('/interview-room/abc')
    expect(mocks.openLink).not.toHaveBeenCalled()
  })

  it('hands a whole deep link to the parser instead', async () => {
    const notifications = await fresh()
    await notifications.openRoute('alexandria://classroom/c-1')
    expect(mocks.openLink).toHaveBeenCalledWith('alexandria://classroom/c-1')
    expect(mocks.openPath).not.toHaveBeenCalled()
  })

  it('ignores a row without a route', async () => {
    const notifications = await fresh()
    await notifications.openRoute(null)
    expect(mocks.openPath).not.toHaveBeenCalled()
    expect(mocks.openLink).not.toHaveBeenCalled()
  })

  it('follows a tap the backend held from before the listener existed', async () => {
    mocks.invoke.mockImplementation(async (command) => {
      if (command === 'notifications_list') return []
      if (command === 'notifications_unread_count') return 0
      if (command === 'notifications_pending_open') return { id: 'tap', profile_id: 'A', network_id: 'network', recipient: 'r', route: '/settings/organisations' }
      return null
    })
    const notifications = await fresh()
    await notifications.initOpens()
    expect(mocks.openNotification).toHaveBeenCalledWith({ id: 'tap', profile_id: 'A', network_id: 'network', recipient: 'r', route: '/settings/organisations' })
  })

  it('routes an open event from the backend', async () => {
    const notifications = await fresh()
    const handlers = new Map<string, (event: { payload: unknown }) => void>()
    mocks.listen.mockImplementation(async (event, callback) => {
      handlers.set(event, callback)
      return () => undefined
    })
    await notifications.initOpens()
    handlers.get('notifications:open')!({ payload: { id: 'tap', profile_id: 'A', network_id: 'network', recipient: null, route: '/credentials/1' } })
    await Promise.resolve()
    expect(mocks.openNotification).toHaveBeenCalledWith({ id: 'tap', profile_id: 'A', network_id: 'network', recipient: null, route: '/credentials/1' })
  })
})

describe('inbox state', () => {
  it('counts a new unread row once and marks it read locally', async () => {
    const notifications = await fresh()
    const handlers = new Map<string, (event: { payload: unknown }) => void>()
    mocks.listen.mockImplementation(async (event, callback) => {
      handlers.set(event, callback)
      return () => undefined
    })
    await notifications.init()
    const row = { id: 'n1', kind: 'offer_sent', title: 'New offer', body: '', route: null, source: 'push', created_at: 'now', read_at: null, payload: null }
    handlers.get('notifications:new')!({ payload: { session: null, row } })
    handlers.get('notifications:new')!({ payload: { session: null, row } })
    expect(notifications.items.value).toHaveLength(1)
    expect(notifications.unread.value).toBe(1)

    await notifications.markRead(['n1'])
    expect(mocks.invoke).toHaveBeenCalledWith('notifications_mark_read', { ids: ['n1'] })
    expect(notifications.unread.value).toBe(0)
    expect(notifications.items.value[0]!.read_at).not.toBeNull()

    notifications.teardown()
    expect(notifications.items.value).toHaveLength(0)
  })

  it('opening a row marks it read, then follows its route', async () => {
    const notifications = await fresh()
    const row: AppNotification = { id: 'n2', kind: 'credential_issued', title: 'Credential', body: '', route: '/credentials/2', source: 'local', created_at: 'now', read_at: null, payload: null }
    await notifications.open(row)
    expect(mocks.invoke).toHaveBeenCalledWith('notifications_mark_read', { ids: ['n2'] })
    expect(mocks.openPath).toHaveBeenCalledWith('/credentials/2')
  })
})

describe('interview notifications', () => {
  // The routes as the backend records them for Cloud's two interview kinds.
  const row = (kind: AppNotification['kind'], route: string): AppNotification => ({
    id: kind, kind, title: '', body: '', route, source: 'push', created_at: 'now', read_at: null, payload: null,
  })

  it('opens an invitation on the candidate Interviews page', async () => {
    const notifications = await fresh()
    await notifications.open(row('interview_invited', '/my-interviews?invite=inv-1'))
    expect(mocks.openPath).toHaveBeenCalledWith('/my-interviews?invite=inv-1')
  })

  it('opens the lobby when the interview room opens', async () => {
    const notifications = await fresh()
    await notifications.open(row('interview_room_opened', '/interview-room/int-1?cloud=https%3A%2F%2Fcloud.example'))
    expect(mocks.openPath).toHaveBeenCalledWith('/interview-room/int-1?cloud=https%3A%2F%2Fcloud.example')
  })
})

describe('profile changes during actions', () => {
  it('does not follow an old row after mark-read rejects on profile lock', async () => {
    const notifications = await fresh()
    let rejectRead!: (cause: Error) => void
    mocks.invoke.mockImplementation(() => new Promise((_resolve, reject) => { rejectRead = reject }))
    const opening = notifications.open({ id: 'old', kind: 'offer_sent', title: '', body: '', route: '/settings/organisations', source: 'push', created_at: '', read_at: null, payload: null })
    notifications.teardown()
    rejectRead(new Error('Profile session changed'))
    await opening
    expect(mocks.openPath).not.toHaveBeenCalled()
  })
})

it('ignores a queued inbox event from the previous session after new listeners attach', async () => {
  const notifications = await fresh()
  const session = await import('../profileSession')
  session.setProfileSessionToken('session-B')
  const handlers = new Map<string, (event: { payload: unknown }) => void>()
  mocks.listen.mockImplementation(async (event, callback) => { handlers.set(event, callback); return () => {} })
  await notifications.init()
  handlers.get('notifications:new')!({ payload: { session: 'session-A', row: { id: 'private-A', read_at: null } } })
  expect(notifications.items.value).toEqual([])
  handlers.get('notifications:changed')!({ payload: { session: 'session-A', unread: 9 } })
  expect(notifications.unread.value).toBe(0)
  notifications.teardown()
})

it.each(['clear', 'markAllRead', 'markRead', 'refreshPushStatus', 'registerPush', 'unregisterPush'] as const)('ignores late %s completion after profile teardown', async action => {
  const notifications = await fresh()
  let finish!: (result: unknown) => void
  mocks.invoke.mockImplementation(() => new Promise(resolve => { finish = resolve }))
  const pending = action === 'markRead' ? notifications.markRead(['A']) : notifications[action]()
  notifications.teardown()
  mocks.invoke.mockImplementation(async command => command === 'notifications_list' ? [{ id: 'B', read_at: null }] : command === 'notifications_unread_count' ? 1 : null)
  await notifications.load()
  finish({ registered: true, cloud_origin: 'https://old-profile.example' })
  await pending
  expect(notifications.items.value).toEqual([{ id: 'B', read_at: null }])
  expect(notifications.unread.value).toBe(1)
  expect(notifications.pushStatus.value).toBeNull()
})

it('reconciles opted-out registrations on unlock so offline cleanup is retried', async () => {
  const notifications = await fresh()
  await notifications.reconcilePush()
  expect(mocks.invoke).toHaveBeenCalledWith('push_register')
})

it('changes desired push state through one durable registration command', async () => {
  const notifications = await fresh()
  const result = { enabled: false, registered: false, pending_cleanup: true }
  mocks.invoke.mockResolvedValue(result)
  await notifications.setPushEnabled(false)
  expect(mocks.invoke).toHaveBeenCalledExactlyOnceWith('push_set_enabled', { enabled: false })
  expect(notifications.pushStatus.value).toEqual(result)
})


it('loads activity committed while the inbox listeners are being installed', async () => {
  const notifications = await fresh()
  const row = { id: 'during-unlock', read_at: null }
  let committed = false
  mocks.listen.mockImplementation(async () => {
    committed = true
    return () => {}
  })
  mocks.invoke.mockImplementation(async command => {
    if (command === 'notifications_list') return committed ? [row] : []
    if (command === 'notifications_unread_count') return committed ? 1 : 0
    return null
  })
  await notifications.init()
  expect(notifications.items.value).toEqual([row])
  expect(notifications.unread.value).toBe(1)
  notifications.teardown()
})

it('keeps an event received while an older initial snapshot is in flight', async () => {
  const notifications = await fresh()
  const handlers = new Map<string, (event: { payload: unknown }) => void>()
  mocks.listen.mockImplementation(async (event, callback) => { handlers.set(event, callback); return () => {} })
  let finishRows!: (rows: unknown) => void
  const oldRows = new Promise(resolve => { finishRows = resolve })
  let first = true
  const row = { id: 'after-snapshot', read_at: null }
  mocks.invoke.mockImplementation(async command => {
    if (command === 'notifications_list') {
      if (first) { first = false; return oldRows }
      return [row]
    }
    return first ? 0 : 1
  })
  const starting = notifications.init()
  await vi.waitFor(() => expect(first).toBe(false))
  handlers.get('notifications:new')!({ payload: { session: null, row } })
  finishRows([])
  await starting
  expect(notifications.items.value).toEqual([row])
  expect(notifications.unread.value).toBe(1)
  notifications.teardown()
})

it('does not publish a delayed inbox snapshot into a newly unlocked session', async () => {
  const notifications = await fresh()
  const session = await import('../profileSession')
  session.setProfileSessionToken('A')
  let finish!: (rows: unknown) => void
  const delayed = new Promise(resolve => { finish = resolve })
  mocks.invoke.mockImplementation(async command => command === 'notifications_list' ? delayed : 9)
  const starting = notifications.init()
  await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('notifications_list', expect.anything()))
  notifications.teardown()
  session.setProfileSessionToken('B')
  mocks.invoke.mockImplementation(async command => command === 'notifications_list' ? [{ id: 'B', read_at: null }] : 1)
  await notifications.init()
  finish([{ id: 'private-A' }])
  await starting
  expect(notifications.items.value).toEqual([{ id: 'B', read_at: null }])
  expect(notifications.unread.value).toBe(1)
  notifications.teardown()
})

describe('mobile resume', () => {
  function resume(state: DocumentVisibilityState = 'visible') {
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => state })
    document.dispatchEvent(new Event('visibilitychange'))
  }
  const calls = (command: string) => mocks.invoke.mock.calls.filter(([name]) => name === command).length
  let started: Awaited<ReturnType<typeof fresh>> | null = null
  afterEach(() => started?.teardown())

  it('looks for missed activity and re-registers push once each when the app returns', async () => {
    const notifications = started = await fresh()
    const session = await import('../profileSession')
    session.setProfileSessionToken('A')
    await notifications.init()
    mocks.invoke.mockClear()

    resume('hidden')
    expect(mocks.invoke).not.toHaveBeenCalled()
    resume()
    await vi.waitFor(() => expect(calls('push_register')).toBe(1))
    expect(calls('notifications_discover')).toBe(1)
  })

  it('does nothing on resume once the profile session has changed', async () => {
    const notifications = started = await fresh()
    const session = await import('../profileSession')
    session.setProfileSessionToken('A')
    await notifications.init()
    mocks.invoke.mockClear()
    session.setProfileSessionToken('B')
    resume()
    await Promise.resolve()
    expect(mocks.invoke).not.toHaveBeenCalled()
  })
})
