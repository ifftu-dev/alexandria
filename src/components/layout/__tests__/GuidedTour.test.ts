import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { nextTick, ref } from 'vue'
import en from '@/locales/en'
import GuidedTour from '../GuidedTour.vue'

const status = ref({ activation_state: 'active', roles: ['learner'] })
const activeProfile = ref({ id: 'one', local_child: false })
const isLockBlocked = ref(false)
const seen = ref<boolean | null>(false)
const set = vi.fn()
const push = vi.fn()
vi.mock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({ status }) }))
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({ activeProfile, isLockBlocked }) }))
vi.mock('@/composables/useSettings', () => ({ useSetting: () => ({ ref: seen, set }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push }) }))
let wrapper: ReturnType<typeof mount>
function render(manualOnly = false) {
  wrapper = mount(GuidedTour, {
    props: { landing: true, manualOnly },
    global: {
      stubs: { teleport: true },
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    },
  })
}
async function click(label: string) {
  const button = wrapper.findAll('button').find(item => item.text().startsWith(label))
  expect(button, label).toBeDefined()
  await button!.trigger('click')
}
beforeEach(() => {
  status.value = { activation_state: 'active', roles: ['learner'] }
  activeProfile.value = { id: 'one', local_child: false }
  isLockBlocked.value = false
  seen.value = false
  vi.clearAllMocks()
  set.mockResolvedValue(undefined)
})
afterEach(() => wrapper.unmount())

it('waits for settings and offers a single learner tour with real network and privacy guidance', async () => {
  seen.value = null
  render()
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false)
  seen.value = false
  await nextTick()
  expect(wrapper.text()).toContain('1 / 6')
  for (const phrase of ['peer-to-peer', 'cloud backup', 'skill graph', 'endorsements', 'Sentinel']) {
    await click('Next')
    expect(wrapper.text()).toContain(phrase)
  }
  await click('Done')
  expect(set).toHaveBeenCalledWith(true)
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false)
})
it('adds chosen roles, goes back and opens a relevant destination', async () => {
  status.value.roles.push('parent', 'instructor')
  render()
  expect(wrapper.text()).toContain('1 / 8')
  await click('Next')
  expect(wrapper.text()).toContain('tutorial')
  await click('Back')
  await click('Family')
  expect(push).toHaveBeenCalledWith('/guardian?tab=planner')
  expect(set).toHaveBeenCalledWith(true)
})
it('keeps replay explicit and available after dismissal', async () => {
  seen.value = true
  render(true)
  expect(wrapper.find('[role="dialog"]').exists()).toBe(false)
  await click('How Alexandria works')
  await click('Skip tour')
  expect(set).not.toHaveBeenCalled()
  await click('How Alexandria works')
  expect(wrapper.text()).toContain('1 / 6')
})
it('closes on lock and blocks local children and pending profiles', async () => {
  render()
  await click('Next')
  isLockBlocked.value = true
  await nextTick()
  expect(wrapper.text()).toBe('')
  activeProfile.value = { id: 'child', local_child: true }
  isLockBlocked.value = false
  await nextTick()
  expect(wrapper.text()).toBe('')
  status.value.activation_state = 'pending_guardian'
  activeProfile.value = { id: 'two', local_child: false }
  await nextTick()
  expect(wrapper.text()).toBe('')
  status.value.activation_state = 'active'
  await nextTick()
  expect(wrapper.text()).toContain('1 / 6')
  expect(set).not.toHaveBeenCalled()
})

it('never clears dismissal when locking and switching profiles', async () => {
  seen.value = true
  render()
  isLockBlocked.value = true
  seen.value = null
  await nextTick()
  activeProfile.value = { id: 'other', local_child: false }
  isLockBlocked.value = false
  await nextTick()
  expect(wrapper.text()).toBe('')
  seen.value = false
  await nextTick()
  await click('Skip tour')
  expect(set.mock.calls).toEqual([[true]])
  isLockBlocked.value = true
  seen.value = null
  await nextTick()
  activeProfile.value = { id: 'one', local_child: false }
  seen.value = true
  isLockBlocked.value = false
  await nextTick()
  expect(wrapper.text()).toBe('')
  expect(set.mock.calls).toEqual([[true]])
})
