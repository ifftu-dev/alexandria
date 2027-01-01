import { beforeEach, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import router from './index'

// Ticket 06 supplies this ordinary route in the integrated app. Exercise its
// route contract here even when this ticket is checked out independently.

const unlocked = ref(true)
const profile = ref({ local_child: false, management_mode: 'self_managed' })
const account = ref({ is_minor: false, reopen_after_activation: false })
const pending = ref(false)
const openings = ref(true)
const lock = vi.fn(async () => { unlocked.value = false })
vi.mock('@/composables/useProfiles', async (original) => ({ ...await original<typeof import('@/composables/useProfiles')>(), useProfiles: () => ({
  initialized: ref(true), isUnlocked: unlocked, activeProfile: profile, lockProfile: lock,
}) }))
vi.mock('@/composables/useSkillBloom', () => ({
  useSkillBloom: () => ({ earned: () => null, aim: () => null, known: () => false, name: () => '' }),
}))
vi.mock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({
  loaded: ref(true), status: account, isPendingGuardian: pending, openingsAvailable: openings,
  hasRole: () => !account.value.is_minor, refreshAccountStatus: vi.fn(),
}) }))

beforeEach(() => {
  unlocked.value = true
  profile.value = { local_child: false, management_mode: 'self_managed' }
  account.value = { is_minor: false, reopen_after_activation: false }
  pending.value = false
  openings.value = true
  lock.mockClear()
})

it('keeps the guardian in their own profile and locks it on entry to the picker', async () => {
  await router.push('/guardian')
  expect(router.currentRoute.value.name).toBe('guardian-children')
  await router.push('/profile/handover')
  expect(router.currentRoute.value.name).toBe('home')
  await router.push('/profiles')
  expect(lock).toHaveBeenCalledOnce()
  await router.push('/guardian/local-child')
  expect(router.currentRoute.value.name).toBe('profiles')
})

it('admits the offline notebook, handover and ordinary help while gating network routes', async () => {
  pending.value = true
  profile.value = { local_child: true, management_mode: 'adult_managed' }
  account.value.is_minor = true
  await router.push('/guardian')
  expect(router.currentRoute.value.name).toBe('local-child-notebook')
  await router.push('/profile/handover')
  expect(router.currentRoute.value.name).toBe('profile-handover')
  await router.push('/safety/help')
  expect(router.currentRoute.value.path).toBe('/safety/help')
  expect(router.currentRoute.value.name).toBe('safety-help')
  expect(router.currentRoute.value.meta.layout).toBe('blank')
  await router.push('/plugins/browse')
  expect(router.currentRoute.value.name).toBe('local-child-notebook')
  profile.value.management_mode = 'self_managed'
  await router.push('/profile/handover')
  expect(router.currentRoute.value.name).toBe('local-child-notebook')
})

it('keeps a panel seat open on a profile without Opportunities', async () => {
  openings.value = false
  await router.push('/panel/seat-1')
  expect(router.currentRoute.value.name).toBe('panel-session')
})

it('leads every opening to one page on a profile without Opportunities', async () => {
  openings.value = false
  for (const path of ['/opportunities', '/opportunities/open', '/opportunities/opp-1', '/opportunities/opp-1/gap', '/applications/app-1', '/my-interviews', '/interview-room/int-1', '/settings/organisations/org-1/openings']) {
    await router.push('/home')
    await router.push(path)
    expect(router.currentRoute.value.name, path).toBe('openings-unavailable')
  }
})
