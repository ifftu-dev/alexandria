import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  currentRoute: { value: { fullPath: '/' } },
  push: vi.fn<(to: unknown) => Promise<void>>(),
  resolve: vi.fn<(path: string) => { matched: unknown[]; fullPath?: string }>(),
  unlocked: { value: false },
  profile: { value: null as string | null },
  readyCallbacks: [] as Array<() => void | Promise<void>>,
  confirm: vi.fn<(host: string) => Promise<boolean>>(),
}))

vi.mock('./confirmInterviewLink', () => ({ confirmInterviewLink: mocks.confirm }))

const opportunity = vi.hoisted(() => ({
  check: { cloud_origin: 'https://jobs.example', host: 'jobs.example', network_cloud: false, opportunity_id: null as string | null },
  staged: [] as unknown[],
  checkLink: vi.fn(),
}))
vi.mock('@/composables/useOpportunities', () => ({
  OPENING_PATH: '/opportunities/open',
  useOpportunities: () => ({
    checkLink: opportunity.checkLink,
    stage: (request: unknown) => { opportunity.staged.push(request) },
  }),
}))

const account = vi.hoisted(() => ({ openings: { value: true } }))
vi.mock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({
  loaded: { value: true }, openingsAvailable: account.openings, refreshAccountStatus: vi.fn(),
}) }))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))

vi.mock('@/router', () => ({ default: { push: mocks.push, resolve: mocks.resolve, currentRoute: mocks.currentRoute, beforeResolve: () => () => {} } }))
vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({ isUnlocked: mocks.unlocked, activeProfileId: mocks.profile }),
  onProfileReady: (cb: () => void | Promise<void>) => {
    mocks.readyCallbacks.push(cb)
    return () => {}
  },
}))

async function fresh() {
  vi.resetModules()
  return (await import('./useDeepLinks')).useDeepLinks()
}

/** A profile becomes ready: unlocked, then every replay hook runs. */
async function unlock() {
  mocks.unlocked.value = true
  for (const cb of mocks.readyCallbacks) await cb()
}

beforeEach(() => {
  mocks.invoke.mockReset().mockResolvedValue(null)
  mocks.confirm.mockReset().mockResolvedValue(true)
  mocks.unlocked.value = false
  mocks.readyCallbacks.length = 0
  mocks.push.mockReset().mockImplementation(async to => { mocks.currentRoute.value.fullPath = typeof to === 'string' ? to : '/' })
  mocks.resolve.mockReset().mockImplementation((path) => ({ matched: path.startsWith('/nowhere') ? [] : [{}], fullPath: path }))
})

describe('openPath', () => {
  it('navigates at once when a profile is unlocked', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    await links.openPath('/interview-room/abc')
    expect(mocks.push).toHaveBeenCalledWith('/interview-room/abc')
    await unlock()
    expect(mocks.push).toHaveBeenCalledOnce()
  })

  it('holds a path while locked and replays it on the next unlock', async () => {
    const links = await fresh()
    await links.openPath('/settings/organisations')
    expect(mocks.push).not.toHaveBeenCalled()

    await unlock()
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/settings/organisations')
    await unlock()
    expect(mocks.push).toHaveBeenCalledOnce()
  })

  it('keeps only the most recent held target', async () => {
    const links = await fresh()
    await links.openPath('/credentials/1')
    await links.openPath('/credentials/2')
    await unlock()
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/credentials/2')
  })

  it('refuses a path the router does not know', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    await links.openPath('/nowhere')
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('refuses anything that is not a same-document absolute path', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    await links.openPath('//evil.example/x')
    await links.openPath('/\\evil.example/x')
    await links.openPath('/\t/evil.example/x')
    await links.openPath('javascript:alert(1)')
    await links.openPath('skills')
    await links.openPath('')
    await unlock()
    expect(mocks.push).not.toHaveBeenCalled()
  })
})

describe('openLink', () => {
  it('routes a recognised deep link and ignores a foreign one', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    await links.openLink('alexandria://classroom/c-1')
    expect(mocks.push).toHaveBeenCalledWith('/classrooms/c-1')
    await links.openLink('https://example.com/notifications')
    expect(mocks.push).toHaveBeenCalledTimes(1)
  })
})

describe('recipient-bound notification taps', () => {
  it('refuses a tap or a held open whose route could leave the app', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    mocks.profile.value = 'A'
    await links.openNotification({ id: 'bad', profile_id: 'A', network_id: 'network', recipient: null, route: '/\\evil.example' })
    mocks.invoke.mockResolvedValueOnce({ id: 'held', profile_id: 'A', network_id: 'network', recipient: null, route: '/\\evil.example' })
    await links.openNotification({ id: 'held', profile_id: 'A', network_id: 'network', recipient: null, route: '' })
    expect(mocks.invoke).toHaveBeenCalledWith('notifications_pending_open')
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('holds A through B unlock, then routes A once despite event and drain delivery', async () => {
    const links = await fresh()
    const tap = { id: 'tap-1', profile_id: 'A', network_id: 'network', recipient: 'binding-A', route: '/settings/organisations' }
    await links.openNotification(tap)
    mocks.profile.value = 'B'
    mocks.unlocked.value = true
    for (const cb of mocks.readyCallbacks) await cb()
    expect(mocks.push).not.toHaveBeenCalled()
    mocks.profile.value = 'A'
    for (const cb of mocks.readyCallbacks) await cb()
    await links.openNotification(tap)
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/settings/organisations')
    expect(links.hasUnlockDestination()).toBe(true)
  })
})

const PANEL_LINK = 'alexandria://interview/join?cloud=https%3A%2F%2Fcloud.example.org&id=i&panelist=p&token=t'

/** The backend's answers: the link check (host, any local session) and the open. */
function panelBackend(sessionId: string | null) {
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'interview_panel_check_link') return { host: 'cloud.example.org', sessionId }
    if (command === 'interview_panel_open') return { sessionId: sessionId ?? 'new-seat' }
    return null
  })
}

const opens = () => mocks.invoke.mock.calls.filter(([command]) => command === 'interview_panel_open')

describe('interview links from outside the app', () => {
  it('asks first, naming the server, and fetches nothing when declined', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    panelBackend(null)
    mocks.confirm.mockResolvedValue(false)
    await links.openLink(PANEL_LINK)
    expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith('cloud.example.org')
    expect(opens()).toHaveLength(0)
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('forgets a declined link rather than asking again on the next unlock', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    panelBackend(null)
    mocks.confirm.mockResolvedValue(false)
    await links.openLink(PANEL_LINK)
    await unlock()
    expect(mocks.confirm).toHaveBeenCalledOnce()
    expect(opens()).toHaveLength(0)
  })

  it('opens the interview once when the person agrees', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    panelBackend(null)
    await links.openLink(PANEL_LINK)
    expect(mocks.confirm).toHaveBeenCalledOnce()
    expect(opens()).toEqual([['interview_panel_open', { link: PANEL_LINK }]])
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/panel/new-seat')
  })

  it('reopens an interview this device already has without asking', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    panelBackend('seat-1')
    await links.openLink(PANEL_LINK)
    expect(mocks.confirm).not.toHaveBeenCalled()
    expect(opens()).toHaveLength(1)
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/panel/seat-1')
  })

  it('asks only after a profile unlocks, for a link that arrived while locked', async () => {
    const links = await fresh()
    panelBackend(null)
    await links.openLink(PANEL_LINK)
    expect(mocks.confirm).not.toHaveBeenCalled()
    await unlock()
    expect(mocks.confirm).toHaveBeenCalledOnce()
    expect(opens()).toHaveLength(1)
  })

  it('drops a link the backend refuses, without asking', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    mocks.invoke.mockRejectedValue(new Error('not an interview link'))
    await links.openLink(PANEL_LINK)
    expect(mocks.confirm).not.toHaveBeenCalled()
    expect(opens()).toHaveLength(0)
  })

  it('does not open the interview if the profile session changed while asking', async () => {
    const links = await fresh()
    const sessions = await import('@/composables/profileSession')
    sessions.setProfileSessionToken('session-A')
    mocks.unlocked.value = true
    panelBackend(null)
    let answer!: (yes: boolean) => void
    mocks.confirm.mockImplementation(() => new Promise(resolve => { answer = resolve }))
    const opening = links.openLink(PANEL_LINK)
    await vi.waitFor(() => expect(mocks.confirm).toHaveBeenCalled())
    sessions.setProfileSessionToken('session-B')
    answer(true)
    await opening
    expect(opens()).toHaveLength(0)
    expect(mocks.push).not.toHaveBeenCalled()
  })
})

it('does not navigate after a panel link resolves in an obsolete profile session', async () => {
  const links = await fresh()
  const sessions = await import('@/composables/profileSession')
  sessions.setProfileSessionToken('session-A')
  mocks.unlocked.value = true
  let finish!: (value: unknown) => void
  mocks.invoke.mockImplementation((command: string) => command === 'interview_panel_check_link'
    ? Promise.resolve({ host: 'cloud.example.org', sessionId: null })
    : new Promise(resolve => { finish = resolve }))
  const opening = links.openLink(PANEL_LINK)
  await vi.waitFor(() => expect(opens()).toHaveLength(1))
  sessions.setProfileSessionToken('session-B')
  finish({ sessionId: 'private-A-panel' })
  await opening
  expect(mocks.push).not.toHaveBeenCalled()
})

it('resolves an opaque cold tap only after its matching profile unlocks', async () => {
  const links = await fresh()
  const tap = { id: 'opaque-tap', profile_id: 'A', network_id: 'network', recipient: null, route: '' }
  await links.openNotification(tap)
  mocks.profile.value = 'B'
  mocks.unlocked.value = true
  for (const cb of mocks.readyCallbacks) await cb()
  expect(mocks.invoke).not.toHaveBeenCalled()
  mocks.profile.value = 'A'
  mocks.invoke.mockResolvedValueOnce({ ...tap, route: '/credentials/secret' })
  for (const cb of mocks.readyCallbacks) await cb()
  expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/credentials/secret')
  expect(mocks.invoke).toHaveBeenCalledWith('notifications_consume_open', { id: 'opaque-tap' })
})

it('does not navigate a decrypted tap returned after the profile session changes', async () => {
  const links = await fresh()
  const sessions = await import('@/composables/profileSession')
  sessions.setProfileSessionToken('A')
  mocks.unlocked.value = true
  mocks.profile.value = 'A'
  let finish!: (value: unknown) => void
  mocks.invoke.mockImplementation(() => new Promise(resolve => { finish = resolve }))
  const tap = { id: 'opaque', profile_id: 'A', network_id: 'network', recipient: null, route: '' }
  const opening = links.openNotification(tap)
  await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('notifications_pending_open'))
  sessions.setProfileSessionToken('B')
  finish({ ...tap, route: '/credentials/private-A' })
  await opening
  expect(mocks.push).not.toHaveBeenCalled()
})

describe('opportunity links', () => {
  const LINK = 'alexandria://opportunity?cloud=https%3A%2F%2Fjobs.example&org=o-1&listing=l-1'

  beforeEach(() => {
    opportunity.check = { cloud_origin: 'https://jobs.example', host: 'jobs.example', network_cloud: false, opportunity_id: null }
    opportunity.staged.length = 0
    opportunity.checkLink.mockReset().mockImplementation(async () => opportunity.check)
    account.openings.value = true
  })

  it('asks before reading from a Cloud other than the network one, naming its host', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    mocks.confirm.mockResolvedValue(false)
    await links.openLink(LINK)
    expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith('jobs.example', 'opportunity')
    expect(opportunity.staged).toHaveLength(0)
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('opens the network Cloud at once and keeps the token out of the route', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    opportunity.check.network_cloud = true
    await links.openLink(`${LINK}#secret-token`)
    expect(mocks.confirm).not.toHaveBeenCalled()
    expect(opportunity.staged).toEqual([{ cloud: 'https://jobs.example', org: 'o-1', listing: 'l-1', invite: 'secret-token', source: 'link' }])
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/opportunities/open')
  })

  it('says openings are not available on a profile without them, and contacts nobody', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    account.openings.value = false
    opportunity.check.network_cloud = true
    await links.openLink(`${LINK}#secret-token`)
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/openings-unavailable')
    expect(opportunity.checkLink).not.toHaveBeenCalled()
    expect(opportunity.staged).toHaveLength(0)
    expect(mocks.confirm).not.toHaveBeenCalled()
  })

  it('goes straight to a listing this device already holds', async () => {
    const links = await fresh()
    mocks.unlocked.value = true
    opportunity.check.opportunity_id = 'opp-1'
    await links.openLink(LINK)
    expect(mocks.confirm).not.toHaveBeenCalled()
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/opportunities/opp-1')
  })
})
