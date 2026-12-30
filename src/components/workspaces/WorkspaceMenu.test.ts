import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { computed, nextTick, reactive, ref } from 'vue'
import common from '@/locales/en/common.json'
import settings from '@/locales/en/settings.json'

const mocks = vi.hoisted(() => ({ push: vi.fn(), switchWorkspace: vi.fn() }))
const route = reactive({ fullPath: '/home' })
vi.mock('vue-router', () => ({ useRoute: () => route, useRouter: () => ({ push: mocks.push }) }))

const activeId = ref('all')
const custom = ref<{ id: string, name: string, description: string, color: string }[]>([])
const available = ref(true)
vi.mock('@/composables/useWorkspaces', () => ({
  ALL_LEARNING_WORKSPACE_ID: 'all',
  WORKSPACE_COLOR_SWATCH: { rose: 'rgb(225, 29, 72)' },
  useWorkspaces: () => ({
    customWorkspaces: custom, activeWorkspaceId: activeId, available, loading: ref(false),
    activeWorkspace: computed(() => custom.value.find(item => item.id === activeId.value) ?? null),
    switchWorkspace: mocks.switchWorkspace,
  }),
}))

import WorkspaceMenu from './WorkspaceMenu.vue'

const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: { common, settings } } })
let wrapper: ReturnType<typeof mountMenu>
const mountMenu = (phone = false) =>
  mount(WorkspaceMenu, { attachTo: document.body, props: { phone }, global: { plugins: [i18n] } })
const byId = (id: string) => document.querySelector<HTMLElement>(`[data-testid="${id}"]`)
const focused = () => document.activeElement?.getAttribute('data-testid')
const press = (key: string) => {
  const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })
  document.activeElement!.dispatchEvent(event)
  return event
}
async function openMenu() {
  await wrapper.get('[data-testid="workspace-trigger"]').trigger('click')
  await nextTick()
}

beforeEach(() => {
  activeId.value = 'all'
  available.value = true
  route.fullPath = '/home'
  custom.value = [{ id: 'ws-exam', name: 'Exam prep', description: '', color: 'rose' }]
  mocks.push.mockReset()
  mocks.switchWorkspace.mockReset().mockImplementation(async (id: string) => { activeId.value = id })
})
afterEach(() => wrapper.unmount())

it('names All Learning and offers management before any workspace exists', async () => {
  custom.value = []
  wrapper = mountMenu()
  expect(byId('workspace-trigger')!.getAttribute('aria-label')).toBe('Workspace: All Learning')
  await openMenu()
  expect(byId('workspace-option-all')!.getAttribute('aria-checked')).toBe('true')
  expect(byId('workspace-menu')!.textContent).toContain(settings.workspaces.emptyCustom)
  byId('workspace-manage')!.click()
  await nextTick()
  expect(mocks.push).toHaveBeenCalledWith('/settings/personalization?group=workspaces')
  expect(byId('workspace-trigger')!.getAttribute('aria-expanded')).toBe('false')
})

it('switches, closes and hands focus back', async () => {
  wrapper = mountMenu()
  await openMenu()
  byId('workspace-option-ws-exam')!.click()
  await flushPromises()
  expect(mocks.switchWorkspace).toHaveBeenCalledWith('ws-exam')
  expect(focused()).toBe('workspace-trigger')
  expect(byId('workspace-trigger')!.getAttribute('aria-label')).toBe('Workspace: Exam prep')
  expect(byId('workspace-trigger')!.getAttribute('aria-expanded')).toBe('false')
})

it('stays open with the reason when switching fails, then works on a retry', async () => {
  mocks.switchWorkspace.mockRejectedValueOnce(new Error('disk full'))
  wrapper = mountMenu()
  await openMenu()
  byId('workspace-option-ws-exam')!.click()
  await flushPromises()
  expect(byId('workspace-error')!.textContent).toContain(settings.workspaces.actionError)
  expect(byId('workspace-option-all')!.getAttribute('aria-checked')).toBe('true')
  byId('workspace-option-ws-exam')!.click()
  await flushPromises()
  expect(activeId.value).toBe('ws-exam')
  expect(byId('workspace-trigger')!.getAttribute('aria-expanded')).toBe('false')
})

it('takes one switch at a time and none while settings are unavailable', async () => {
  let finish = () => {}
  mocks.switchWorkspace.mockImplementation(() => new Promise<void>(resolve => { finish = resolve }))
  wrapper = mountMenu()
  await openMenu()
  byId('workspace-option-ws-exam')!.click()
  byId('workspace-option-ws-exam')!.click()
  expect(mocks.switchWorkspace).toHaveBeenCalledTimes(1)
  finish()
  await flushPromises()

  available.value = false
  await openMenu()
  expect(byId('workspace-error')!.textContent).toContain(settings.workspaces.loadSettingsError)
  byId('workspace-option-ws-exam')!.click()
  expect(mocks.switchWorkspace).toHaveBeenCalledTimes(1)
})

it('moves with the keyboard, keeps the arrows from the page, and closes on Escape or a new page', async () => {
  activeId.value = 'ws-exam'
  wrapper = mountMenu()
  await openMenu()
  expect(focused()).toBe('workspace-option-ws-exam')
  press('ArrowDown')
  expect(focused()).toBe('workspace-manage')
  press('ArrowDown')
  expect(focused()).toBe('workspace-option-all')
  press('End')
  expect(focused()).toBe('workspace-manage')
  press('Home')
  expect(focused()).toBe('workspace-option-all')
  expect(press('ArrowRight').defaultPrevented).toBe(true)
  press('Escape')
  await nextTick()
  expect(focused()).toBe('workspace-trigger')

  await openMenu()
  route.fullPath = '/goals'
  await nextTick()
  expect(byId('workspace-trigger')!.getAttribute('aria-expanded')).toBe('false')
})

it('is a dialog of pressed buttons on a phone', async () => {
  wrapper = mountMenu(true)
  await openMenu()
  expect(document.querySelector('[role="dialog"]')!.textContent).toContain('Exam prep')
  expect(byId('workspace-option-all')!.getAttribute('aria-pressed')).toBe('true')
  byId('workspace-option-ws-exam')!.click()
  await flushPromises()
  expect(focused()).toBe('workspace-trigger')
})
