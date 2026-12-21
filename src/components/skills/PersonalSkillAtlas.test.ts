import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { defineComponent, h } from 'vue'
import { createI18n } from 'vue-i18n'
import { createMemoryHistory, createRouter, RouterView } from 'vue-router'
import en from '@/locales/en'
import { atlasBackend, type AtlasBackendOptions } from '../../../tests/desktop-ui/atlasBackend'

const ipc = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke: ipc, transformCallback: () => 1 }))
let wrapper: VueWrapper | undefined
beforeEach(() => { vi.resetModules(); ipc.mockReset(); Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: { invoke: ipc, transformCallback: () => 1, unregisterCallback: () => {} } }); Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { configurable: true, value: { unregisterListener: () => {} } }) })
afterEach(() => { wrapper?.unmount(); document.body.innerHTML = ''; sessionStorage.clear() })
function button(name: string, root: ParentNode = document) {
  const target = [...root.querySelectorAll('button')].find(el => (el.getAttribute('aria-label') ?? el.textContent?.trim()) === name)
  if (!target) throw new Error(`Missing button ${name}`)
  return target
}
async function click(name: string, root: ParentNode = document) { button(name, root).click(); await flushPromises() }
/** Selects a page tab by its label; the count beside it is not part of the name. */
async function tab(label: string) {
  const target = [...document.querySelectorAll<HTMLElement>('[role="tab"]')].find(el => el.firstChild?.textContent?.trim() === label)
  if (!target) throw new Error(`Missing tab ${label}`)
  target.click()
  await flushPromises()
}
/** Whether the view switch inside `root` shows this view as active. */
function showing(view: 'Simple' | 'Detailed', root: ParentNode = document) {
  return button(view, root).getAttribute('aria-pressed') === 'true'
}
/** The skills page (the modal is teleported outside it). */
const page = () => wrapper!.element as HTMLElement
const map = (root: ParentNode) => root.querySelector('[role="group"][aria-label="Skill map"]') ?? (() => { throw new Error('Missing skill map') })()
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]') ?? (() => { throw new Error('Missing modal') })()
async function setup(options: AtlasBackendOptions = {}) {
  const backend = atlasBackend('stress', options)
  ipc.mockImplementation(backend.invoke)
  const { useProfiles } = await import('@/composables/useProfiles')
  const { useSkillAtlas } = await import('@/composables/useSkillAtlas')
  const { default: Page } = await import('@/pages/skills/Index.vue')
  const { default: Detail } = await import('@/pages/skills/Detail.vue')
  const { default: Sidebar } = await import('@/components/layout/SidebarSkillGraph.vue')
  const { default: Host } = await import('@/components/skills/SkillAtlasHost.vue')
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/courses', component: (await import('@/pages/courses/Index.vue')).default },
    { path: '/courses/:id', component: (await import('@/pages/courses/Detail.vue')).default },
    { path: '/skills', component: Page }, { path: '/skills/:id', component: Detail }, { path: '/goals', component: (await import('@/pages/goals/Index.vue')).default }, { path: '/other', component: { template: '<p>Other</p>' } },
  ] })
  await useProfiles().initialize()
  await router.push('/skills')
  const atlas = useSkillAtlas()
  const Root = defineComponent({ setup() { return () => h('div', [h(Host), h(Sidebar), h(RouterView)]) } })
  wrapper = mount(Root, { attachTo: document.body, global: { plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return { backend, router, atlas, profiles: useProfiles() }
}
const PAGE_KEY = 'ui.skill_graph_view'
const EXPANDED_KEY = 'ui.skill_graph_expanded_view'
type Backend = Awaited<ReturnType<typeof setup>>['backend']
const stored = (backend: Backend, profile: string, key: string) => backend.settingsOf(profile).find(entry => entry.key === key)

it('opens the page and the expanded graph in Simple for a profile that never chose', async () => {
  const { atlas } = await setup()
  await tab('Graph')
  expect(showing('Simple', page())).toBe(true)
  // Simple has search, and the skill map's dots carry the presenter's names.
  expect(page().querySelector('input[type="search"]')).not.toBeNull()
  expect(button('Big-O Analysis, earned, Bloom level 2 Understand', map(page())).querySelector('.web-dot')).not.toBeNull()
  atlas.setModalOpen(true)
  await flushPromises()
  expect(showing('Simple', dialog())).toBe(true)
  expect(dialog().querySelector('input[type="search"]')).not.toBeNull()
  expect(button('Big-O Analysis, earned, Bloom level 2 Understand', map(dialog())).querySelector('.web-dot')).not.toBeNull()
})

it('opens each surface in its own remembered view', async () => {
  const { atlas } = await setup({ views: { 'profile-a': 'detailed' }, expandedViews: { 'profile-a': 'simple' } })
  await tab('Graph')
  expect(showing('Detailed', page())).toBe(true)
  atlas.setModalOpen(true)
  await flushPromises()
  expect(showing('Simple', dialog())).toBe(true)
})

it('remembers a switch on one surface without moving the other', async () => {
  const { atlas, backend } = await setup()
  await tab('Graph')
  await click('Detailed', page())
  expect(showing('Detailed', page())).toBe(true)
  expect(stored(backend, 'profile-a', PAGE_KEY)?.current_value).toBe('detailed')
  expect(stored(backend, 'profile-a', EXPANDED_KEY)?.is_default).toBe(true)
  atlas.setModalOpen(true)
  await flushPromises()
  expect(showing('Simple', dialog())).toBe(true)
  await click('Detailed', dialog())
  await click('Simple', dialog())
  expect(stored(backend, 'profile-a', EXPANDED_KEY)?.current_value).toBe('simple')
  expect(showing('Detailed', page())).toBe(true)
  expect(stored(backend, 'profile-a', PAGE_KEY)?.current_value).toBe('detailed')
})

it('returns the next profile to its own remembered views after a lock', async () => {
  const { profiles, router, backend, atlas } = await setup({ views: { 'profile-b': 'detailed' }, expandedViews: { 'profile-b': 'detailed' } })
  const { clearSettingsCache } = await import('@/composables/useSettings')
  await tab('Graph')
  expect(showing('Simple', page())).toBe(true)
  // The app clears the settings cache when a profile locks.
  await profiles.lockProfile()
  clearSettingsCache()
  await profiles.unlockProfile('profile-b', 'fixture-only')
  await router.push('/skills')
  await flushPromises()
  await tab('Graph')
  expect(showing('Detailed', page())).toBe(true)
  atlas.setModalOpen(true)
  await flushPromises()
  expect(showing('Detailed', dialog())).toBe(true)
  await click('Simple', dialog())
  expect(stored(backend, 'profile-b', EXPANDED_KEY)?.current_value).toBe('simple')
  expect(stored(backend, 'profile-a', PAGE_KEY)?.is_default).toBe(true)
  expect(stored(backend, 'profile-a', EXPANDED_KEY)?.is_default).toBe(true)
})

it('keeps each surface\'s view through Open skill and return', async () => {
  const { atlas, router } = await setup({ views: { 'profile-a': 'detailed' } })
  await tab('Graph')
  await click('Simple', page())
  await click('Big-O Analysis, earned, Bloom level 2 Understand', map(page()))
  await click('Open skill', page())
  expect(router.currentRoute.value.path).toBe('/skills/skill_big_o')
  await click('Back to all skills')
  expect(showing('Simple', page())).toBe(true)
  expect(page().querySelector('[aria-label="Skill inspector"]')?.textContent).toContain('Big-O Analysis')
  await router.push('/other')
  await flushPromises()
  atlas.setModalOpen(true)
  await flushPromises()
  // The expanded graph opens in Simple, and selecting a dot opens the same inspector.
  await click('Big-O Analysis, earned, Bloom level 2 Understand', map(dialog()))
  await click('Open skill', dialog())
  await click('Back to all skills')
  expect(showing('Simple', dialog())).toBe(true)
  expect(dialog().querySelector('[aria-label="Skill inspector"]')?.textContent).toContain('Big-O Analysis')
})

it('keeps browse filters separate and restores graph selection, camera and controls after opening a real skill detail', async () => {
  const { atlas, router, backend } = await setup()
  await tab('Browse')
  await wrapper!.get('input').setValue('impossible browse query')
  await tab('Graph')
  // Visibility lives with My skills; the Graph tab keeps the screen for the graph.
  expect(wrapper!.text()).not.toContain('Visibility & teaching')
  // Search and the map's camera belong to the Detailed view.
  await click('Detailed')
  // The list shows every loaded skill in its count and renders its first window.
  expect(wrapper!.find('.atlas-list summary').text()).toContain('114 matching skills')
  expect(wrapper!.findAll('[aria-label="Full-label skill list"] button')).toHaveLength(50)
  await wrapper!.get('input[type="search"]').setValue('Big-O')
  // The sidebar names its earned preview the same way, so pick from the page's list.
  await click('Big-O Analysis, earned, Bloom level 2 Understand', document.querySelector('[aria-label="Full-label skill list"]')!)
  map(page()).dispatchEvent(new KeyboardEvent('keydown', { key: '+', bubbles: true }))
  await flushPromises()
  await click('Focus dependents')
  const saved = structuredClone(JSON.parse(JSON.stringify(atlas.pageView.value)))
  expect(router.currentRoute.value.path).toBe('/skills')
  await click('Open skill')
  expect(router.currentRoute.value.path).toBe('/skills/skill_big_o')
  expect(wrapper!.text()).toContain('Big-O Analysis')
  await click('Back to all skills')
  expect(atlas.pageView.value).toEqual(saved)
  expect(showing('Detailed')).toBe(true)
  expect(wrapper!.get<HTMLInputElement>('input[type="search"]').element.value).toBe('Big-O')
  expect(wrapper!.get('[aria-label="Skill inspector"] [data-bloom-steps]').attributes('aria-label')).toContain('Understand, step 2 of 6')
  expect(backend.state.unexpected).toEqual([])
})

it('returns to the expanded context once, releases scroll locks and does not reopen on a later visit', async () => {
  const { atlas, router, backend } = await setup()
  await router.push('/other')
  await flushPromises()
  atlas.setModalOpen(true)
  await flushPromises()
  const dialog = document.querySelector('[role="dialog"]')!
  expect(dialog).not.toBeNull()
  await click('Detailed', dialog)
  const input = dialog.querySelector('input[type="search"]') as HTMLInputElement
  input.value = 'Big-O'
  input.dispatchEvent(new Event('input', { bubbles: true }))
  await flushPromises()
  await click('Big-O Analysis, earned, Bloom level 2 Understand', dialog)
  map(dialog).dispatchEvent(new KeyboardEvent('keydown', { key: '+', bubbles: true }))
  await flushPromises()
  const saved = JSON.parse(JSON.stringify(atlas.modalView.value))
  expect(document.body.style.overflow).toBe('hidden')
  await click('Open skill', dialog)
  expect(router.currentRoute.value.path).toBe('/skills/skill_big_o')
  expect(document.querySelector('[role="dialog"]')).toBeNull()
  expect(document.body.style.overflow).toBe('')
  await click('Back to all skills')
  expect(document.querySelector('[role="dialog"]')).not.toBeNull()
  expect(atlas.modalView.value).toEqual(saved)
  expect(showing('Detailed', document.querySelector('[role="dialog"]')!)).toBe(true)
  await click('Close', document.querySelector('[role="dialog"]')!)
  expect(document.body.style.overflow).toBe('')
  await router.push('/skills/skill_big_o')
  router.back()
  await flushPromises()
  expect(document.querySelector('[role="dialog"]')).toBeNull()
  expect(backend.state.unexpected).toEqual([])
})

it('offers a course and enrollment for an already earned skill from the modal', async () => {
  const { atlas, backend } = await setup()
  // A previous kind preference must not silently hide matching learning content.
  sessionStorage.setItem('courses-kind-filter', 'tutorial')
  atlas.setModalOpen(true)
  await flushPromises()
  await click('Big-O Analysis, earned, Bloom level 2 Understand', document.querySelector('[role="dialog"]')!)
  await click('Find learning opportunities', document.querySelector('[role="dialog"]')!)
  expect(wrapper!.text()).toContain('Learning for Big-O Analysis')
  const courses = wrapper!.findAll('.cc-grid')
  expect(courses.map(course => course.text())).toEqual([expect.stringContaining('Further algorithm analysis')])
  // Grid cards open their content through the stretched title link.
  await courses[0]!.get('a.course-card-link').trigger('click')
  await flushPromises()
  expect(wrapper!.get('h1').text()).toBe('Further algorithm analysis')
  expect(wrapper!.text()).toContain('Linear and quadratic growth')
  expect(button('Enroll').disabled).toBe(false)
  expect(document.querySelector('[role="dialog"]')).toBeNull()
  expect(document.body.style.overflow).toBe('')
  expect(backend.state.unexpected).toEqual([])
  sessionStorage.clear()
})

it('keeps Ready learning accessible, updates the skill filter on route reuse and explains an empty result', async () => {
  const { router, backend } = await setup()
  await tab('Graph')
  await click('Detailed')
  await wrapper!.get('input[type="search"]').setValue('Sorting Algorithms')
  await click('Sorting Algorithms, not yet earned, Ready, learning-outcome Bloom level 3 Apply', document.querySelector('[aria-label="Full-label skill list"]')!)
  await click('Find learning opportunities')
  expect(wrapper!.text()).toContain('Learning for Sorting Algorithms')
  expect(wrapper!.findAll('.cc-grid').map(course => course.text())).toEqual([expect.stringContaining('Practising sorting algorithms')])
  await router.push('/courses?skillId=skill_big_o')
  await flushPromises()
  expect(wrapper!.text()).toContain('Learning for Big-O Analysis')
  expect(wrapper!.findAll('.cc-grid').map(course => course.text())).toEqual([expect.stringContaining('Further algorithm analysis')])
  await router.push('/courses?skillId=skill_logic')
  await flushPromises()
  expect(wrapper!.text()).toContain('No courses or tutorials for this skill in the selected category yet.')
  expect(wrapper!.findAll('.cc-grid')).toHaveLength(0)
  await click('Browse Courses')
  expect(wrapper!.findAll('.cc-grid')).toHaveLength(3)
  expect(backend.state.unexpected).toEqual([])
})

it('reports settings that fail to load in the modal and loads the remembered view on retry', async () => {
  const { atlas, backend } = await setup({ expandedViews: { 'profile-a': 'detailed' } })
  const { clearSettingsCache } = await import('@/composables/useSettings')
  clearSettingsCache()
  let failing = true
  ipc.mockImplementation((command: string, args?: Record<string, unknown>) => {
    if (command === 'list_settings' && failing) return Promise.reject(new Error('Settings are unavailable'))
    return backend.invoke(command, args)
  })
  atlas.setModalOpen(true)
  await flushPromises()
  expect(dialog().querySelector('[role="alert"]')?.textContent).toContain('Settings are unavailable')
  failing = false
  await click('Retry', dialog())
  expect(dialog().querySelector('[role="alert"]')).toBeNull()
  expect(showing('Detailed', dialog())).toBe(true)
})

it('keeps the modal open with an actionable error when learning navigation fails and allows retry', async () => {
  const { atlas, router } = await setup()
  atlas.setModalOpen(true)
  await flushPromises()
  const dialog = document.querySelector('[role="dialog"]')!
  await click('Big-O Analysis, earned, Bloom level 2 Understand', dialog)
  router.onError(() => {})
  const removeGuard = router.beforeEach(to => {
    if (to.path === '/courses') throw new Error('Could not open courses')
  })
  await click('Find learning opportunities', dialog)
  expect(router.currentRoute.value.path).toBe('/skills')
  expect(dialog.querySelector('[role="alert"]')?.textContent).toContain('Could not open courses')
  removeGuard()
  await click('Find learning opportunities', dialog)
  expect(wrapper!.text()).toContain('Further algorithm analysis')
  expect(document.querySelector('[role="dialog"]')).toBeNull()
})

it('clears modal returns on lock and tears down the app refresh owner without leaking the scroll lock', async () => {
  const { atlas, profiles, router, backend } = await setup()
  document.body.style.overflow = 'clip'
  atlas.setModalOpen(true)
  await flushPromises()
  await click('Big-O Analysis, earned, Bloom level 2 Understand', document.querySelector('[role="dialog"]')!)
  await click('Open skill', document.querySelector('[role="dialog"]')!)
  await profiles.lockProfile()
  backend.state.earned = false
  await profiles.unlockProfile('profile-b', 'fixture-only')
  router.back()
  await flushPromises()
  expect(document.querySelector('[role="dialog"]')).toBeNull()
  expect(atlas.modalView.value.selectedSkillId).toBeNull()
  atlas.setModalOpen(true)
  await flushPromises()
  expect(document.body.style.overflow).toBe('hidden')
  wrapper!.unmount()
  wrapper = undefined
  expect(document.body.style.overflow).toBe('clip')
  document.body.style.overflow = ''
  const reads = backend.state.reads
  const { announceCredentialsChanged } = await import('@/composables/credentialEvents')
  announceCredentialsChanged()
  await router.push('/other')
  await flushPromises()
  expect(backend.state.reads).toBe(reads)
})

it('keeps graph visibility and teaching settings usable alongside independent browse filters', async () => {
  const { backend } = await setup()
  await tab('My skills')
  expect(wrapper!.text()).toContain('Visibility & teaching')
  await click('👁 Public')
  let prefs = JSON.parse(backend.settings.find(item => item.key === 'instructor.graph_prefs')!.current_value)
  expect(prefs.skill_big_o.public).toBe(false)
  await click('🔒 Private')
  await click('☆ Teach')
  prefs = JSON.parse(backend.settings.find(item => item.key === 'instructor.graph_prefs')!.current_value)
  expect(prefs.skill_big_o).toEqual({ public: true, teaching: true })
})

it('accepted: learning for a skill shows courses and tutorials whatever kind the catalog last browsed', async () => {
  const { router, backend } = await setup()
  sessionStorage.setItem('courses-kind-filter', 'tutorial')
  await router.push('/courses')
  await flushPromises()
  expect(wrapper!.findAll('.cc-grid')).toHaveLength(0)
  await router.push('/courses?skillId=skill_big_o')
  await flushPromises()
  expect(wrapper!.text()).toContain('Learning for Big-O Analysis')
  expect(wrapper!.findAll('.cc-grid').map(course => course.text())).toEqual([expect.stringContaining('Further algorithm analysis')])
  expect(backend.state.unexpected).toEqual([])
})

it('accepted: the Browse Goal button saves one goal for a double tap and reports a failed save', async () => {
  const { router, backend } = await setup()
  await tab('Browse')
  const saves: Array<() => void> = []
  let failure: Error | null = null
  ipc.mockImplementation((command: string, args?: Record<string, unknown>) => {
    if (command !== 'set_setting' || args?.key !== 'learner.targets') return backend.invoke(command, args)
    if (failure) return Promise.reject(failure)
    return new Promise(resolve => saves.push(() => resolve(backend.invoke(command, args))))
  })
  const goal = () => document.querySelector<HTMLButtonElement>('button[title="Set Big-O Analysis as a goal"]')!
  goal().click()
  goal().click()
  await flushPromises()
  expect(goal().disabled).toBe(true)
  expect(saves).toHaveLength(1)
  saves[0]!()
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/goals')
  expect(JSON.parse(backend.settings.find(entry => entry.key === 'learner.targets')!.current_value)).toHaveLength(1)
  await router.push('/skills')
  await flushPromises()
  await tab('Browse')
  failure = new Error('Disk full')
  document.querySelector<HTMLButtonElement>('button[title="Set Sorting Algorithms as a goal"]')!.click()
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/skills')
  expect(document.querySelector('[role="alert"]')?.textContent).toContain('Disk full')
  expect(document.querySelector<HTMLButtonElement>('button[title="Set Sorting Algorithms as a goal"]')!.disabled).toBe(false)
})
