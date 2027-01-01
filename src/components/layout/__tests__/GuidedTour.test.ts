import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { computed, nextTick, reactive, ref } from 'vue'
import en from '@/locales/en'
import { useArrival } from '@/composables/useArrival'
import GuidedTour from '../GuidedTour.vue'

type Mode = 'learn' | 'teach' | 'family' | 'hiring'
const status = ref({ activation_state: 'active', roles: ['learner'] })
const activeProfile = ref({ id: 'one', local_child: false })
const isLockBlocked = ref(false)
const seen = ref<string[] | null>([])
const mode = ref<Mode>('learn')
const availableModes = ref<Mode[]>(['learn'])
const set = vi.fn()
const route = reactive({ path: '/home' })
const push = vi.fn((path: string) => { route.path = path; return Promise.resolve() })
vi.mock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({ status }) }))
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({ activeProfile, isLockBlocked }), onProfileReady: () => () => {}, onProfileLocked: () => () => {} }))
vi.mock('@/composables/useSettings', () => ({ useSetting: () => ({ ref: seen, set }) }))
vi.mock('@/composables/useAppearance', () => ({ accentFor: () => 'indigo' }))
vi.mock('@/composables/useWorkspace', () => ({ useWorkspace: () => ({ current: computed(() => mode.value), isAdded: (id: Mode) => availableModes.value.includes(id), open: (id: Mode) => { mode.value = id } }) }))
vi.mock('vue-router', () => ({ useRoute: () => route, useRouter: () => ({ push }) }))

// The controls each tour points at, as the shell renders them on desktop.
const TARGETS = [
  ['data-testid', 'home-resume'], ['data-testid', 'home-widget-courses'], ['data-tour', 'nav-skills'],
  ['data-tour', 'skill-graph'], ['data-tour', 'add-workspace'], ['data-tour', 'workspace-learn'], ['data-tour', 'new'],
  ['data-tour', 'nav-instructor-courses'], ['data-tour', 'nav-instructor-inbox'], ['data-tour', 'nav-classrooms'],
  ['data-tour', 'nav-guardian-children'], ['data-tour', 'nav-guardian-family'], ['data-tour', 'nav-guardian-alerts'], ['class', 'topbar-search'],
] as const
function placeTargets(except: string[] = []) {
  document.querySelectorAll('[data-fixture-target]').forEach(el => el.remove())
  for (const [attr, value] of TARGETS) {
    if (except.includes(value)) continue
    const el = document.createElement('button')
    el.setAttribute(attr, value)
    el.setAttribute('data-fixture-target', '')
    document.body.appendChild(el)
  }
}

let wrapper: ReturnType<typeof mount>
async function render() {
  wrapper = mount(GuidedTour, {
    props: { landing: true },
    attachTo: document.body,
    global: {
      stubs: { teleport: true },
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    },
  })
  await settle()
}
async function settle() {
  await flushPromises()
  await vi.advanceTimersByTimeAsync(2000)
  await flushPromises()
}
async function click(label: string) {
  const button = wrapper.findAll('button').find(item => item.text().startsWith(label))
  expect(button, label).toBeDefined()
  await button!.trigger('click')
  await flushPromises()
}
const offer = () => wrapper.find('[data-testid="tour-offer"]')
/** Takes the offered tour. */
async function accept() {
  const choice = wrapper.find(`[data-testid="tour-start-${mode.value}"]`)
  await (choice.exists() ? choice : wrapper.get('[data-testid="tour-offer-start"]')).trigger('click')
  // No clock advancement. Missing optional controls must never delay the spotlight.
  await flushPromises()
}
const title = () => wrapper.find('[data-testid="tour-card"] h2').text()

beforeEach(() => {
  vi.useFakeTimers()
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue(
    { x: 20, y: 20, top: 20, left: 20, right: 120, bottom: 60, width: 100, height: 40, toJSON: () => ({}) },
  )
  status.value = { activation_state: 'active', roles: ['learner'] }
  activeProfile.value = { id: 'one', local_child: false }
  isLockBlocked.value = false
  seen.value = []
  mode.value = 'learn'
  availableModes.value = ['learn']
  route.path = '/home'
  set.mockReset()
  set.mockResolvedValue(undefined)
  push.mockClear()
  placeTargets()
})
afterEach(() => {
  wrapper.unmount()
  vi.useRealTimers()
  vi.restoreAllMocks()
})

it('waits for settings, then walks the learner through real controls and ends with the concepts', async () => {
  seen.value = null
  await render()
  expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  seen.value = []
  await settle()
  await accept()
  expect(wrapper.text()).toContain('1 of 7')
  expect(title()).toBe('Pick up where you left off')
  for (const next of ['Your courses', 'Skills and credentials', 'Your skill graph', 'Do more here', 'Find anything']) {
    await click('Next')
    expect(title()).toBe(next)
  }
  await click('Next')
  expect(wrapper.find('[data-testid="tour-concepts"]').text()).toContain('Your credentials are yours')
  expect(wrapper.text()).toContain('Nothing is backed up to a cloud')
  expect(wrapper.text()).not.toContain('Sentinel')
  await click('Got it')
  expect(set).toHaveBeenCalledWith(['learn'])
  expect(wrapper.find('[data-testid="tour-concepts"]').exists()).toBe(false)
})

it('skips a stop whose control is not on screen and points to adding a workspace', async () => {
  placeTargets(['home-resume'])
  availableModes.value = ['learn', 'teach']
  await render()
  await accept()
  expect(wrapper.text()).toContain('1 of 6')
  expect(title()).toBe('Your courses')
  for (let i = 0; i < 3; i++) await click('Next')
  expect(title()).toBe('Do more here')
})

it('offers Teach its tour the first time it opens, from its own home', async () => {
  seen.value = ['learn']
  availableModes.value = ['learn', 'teach']
  await render()
  expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  mode.value = 'teach'
  route.path = '/instructor'
  await settle()
  expect(offer().text()).toContain('courses, inbox and classes')
  await accept()
  expect(title()).toBe('Start something new')
  expect(wrapper.text()).toContain('1 of 6')
  await click('Skip tour')
  expect(set).toHaveBeenCalledWith(['learn', 'teach'])
})

it('starts immediately with missing controls and ends when another workspace opens', async () => {
  seen.value = ['learn']
  availableModes.value = ['learn', 'teach']
  placeTargets(['new', 'nav-instructor-courses', 'nav-instructor-inbox', 'nav-classrooms'])
  await render()
  mode.value = 'teach'
  route.path = '/instructor'
  await flushPromises()
  await wrapper.get('[data-testid="tour-offer-start"]').trigger('click')
  await flushPromises()
  expect(title()).toBe('Back to learning')
  mode.value = 'learn'
  route.path = '/home'
  await settle()
  expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  expect(set).toHaveBeenCalledWith(['learn', 'teach'])
})

it('runs the Family tour with children, planner, alerts and the way back', async () => {
  mode.value = 'family'
  availableModes.value = ['learn', 'family']
  await render()
  await accept()
  await vi.advanceTimersToNextFrame()
  await flushPromises()
  expect(push).toHaveBeenCalledWith('/guardian')
  const titles = [title()]
  for (let i = 0; i < 3; i++) {
    await click('Next')
    titles.push(title())
  }
  expect(titles).toEqual(['My children', 'Family planner', 'Alerts', 'Back to learning'])
})

it('moves with the arrow keys and closes on Escape', async () => {
  await render()
  await accept()
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight' }))
  await flushPromises()
  expect(title()).toBe('Your courses')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft' }))
  await flushPromises()
  expect(title()).toBe('Pick up where you left off')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  expect(set).toHaveBeenCalledWith(['learn'])
})

it('replays from Help in the shell tour and does not rewrite a seen tour', async () => {
  seen.value = ['learn']
  await render()
  const help = mount(GuidedTour, {
    props: { manualOnly: true },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  await help.get('button').trigger('click')
  await settle()
  expect(help.find('[data-testid="tour-card"]').exists()).toBe(false)
  expect(document.body.textContent).toContain('1 of 7')
  document.querySelector<HTMLElement>('[data-testid="tour-skip"]')!.click()
  await flushPromises()
  expect(document.querySelector('[data-testid="tour-card"]')).toBeNull()
  expect(set).not.toHaveBeenCalled()
  help.unmount()
})

it('closes on lock and blocks local children and pending profiles', async () => {
  await render()
  await accept()
  await click('Next')
  isLockBlocked.value = true
  await nextTick()
  expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  expect(wrapper.find('[data-testid="tour-chooser"]').exists()).toBe(false)
  activeProfile.value = { id: 'child', local_child: true }
  isLockBlocked.value = false
  await settle()
  expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  expect(wrapper.find('[data-testid="tour-chooser"]').exists()).toBe(false)
  status.value.activation_state = 'pending_guardian'
  activeProfile.value = { id: 'two', local_child: false }
  await settle()
  expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  expect(offer().exists()).toBe(false)
  expect(wrapper.find('[data-testid="tour-chooser"]').exists()).toBe(false)
  status.value.activation_state = 'active'
  await settle()
  await accept()
  expect(wrapper.text()).toContain('1 of 7')
  expect(set).not.toHaveBeenCalled()
})

it('opens the first-login picker without navigating and remembers Skip', async () => {
  await render()
  expect(wrapper.get('[data-testid="tour-chooser"]').text()).toContain("who sees when you're online")
  expect(wrapper.find('[data-testid="tour-layer"]').exists()).toBe(false)
  expect(push).not.toHaveBeenCalled()
  expect(set).not.toHaveBeenCalled()
  await wrapper.get('[data-testid="tour-dismiss"]').trigger('click')
  expect(wrapper.find('[data-testid="tour-chooser"]').exists()).toBe(false)
  expect(set).toHaveBeenCalledWith(['learn'])
})

it('opens the tour chooser over the first Home without a second offer', async () => {
  const arrival = useArrival()
  arrival.begin()
  try {
    await render()
    expect(offer().exists()).toBe(false)
    expect(wrapper.find('[data-testid="tour-chooser"]').exists()).toBe(true)
    await wrapper.get('[data-testid="tour-dismiss"]').trigger('click')
    expect(arrival.arriving.value).toBe(true)
    arrival.end()
    await settle()
    expect(offer().exists()).toBe(false)
    expect(wrapper.find('[data-testid="tour-card"]').exists()).toBe(false)
  } finally {
    arrival.end()
  }
})

it('adds a late card without delaying or replacing the first visible stop', async () => {
  placeTargets(['home-resume'])
  await render()
  await accept()
  expect(title()).toBe('Your courses')
  placeTargets()
  expect(title()).toBe('Your courses')
  await click('Next')
  expect(title()).toBe('Pick up where you left off')
  await click('Next')
  expect(title()).toBe('Skills and credentials')
})

it('has no tour to offer in Hiring', async () => {
  seen.value = ['learn']
  availableModes.value = ['learn', 'hiring']
  await render()
  mode.value = 'hiring'
  route.path = '/interviews'
  await settle()
  expect(offer().exists()).toBe(false)
})
