import { afterEach, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import EnrollPluginDialog, { type PluginProgress, type RequiredPlugin } from './EnrollPluginDialog.vue'

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key, locale: { value: 'en' } }) }))

const plugin = (name: string, size_bytes: number, installed = false): RequiredPlugin => ({
  plugin_id: name, min_version: '1.0.0', name, icon_path: null, scope: 'global', installed, size_bytes,
})

const mounted: ReturnType<typeof mount>[] = []
function render(
  plugins: RequiredPlugin[],
  metered: boolean,
  run: { installing?: boolean; progress?: Record<string, PluginProgress>; error?: string } = {},
) {
  const wrapper = mount(EnrollPluginDialog, {
    props: { open: true, plugins, installing: false, progress: {}, error: null, metered, ...run },
    global: { mocks: { $t: (key: string, named?: Record<string, unknown>) => (named?.count !== undefined ? `${key}:${named.count}` : key) } },
    attachTo: document.body,
  })
  mounted.push(wrapper)
  return wrapper
}
const body = () => document.body
const row = (id: string) => body().querySelector(`[data-plugin="${id}"]`)?.textContent ?? ''
const barWidth = () => (byTest('enroll-progress') as HTMLElement).style.width
const byTest = (id: string) => body().querySelector(`[data-testid="${id}"]`)

afterEach(() => { mounted.splice(0).forEach(w => w.unmount()) })

it('lists what each activity downloads, what is already here, and the total', () => {
  render([plugin('Workout Assist', 7_300_000), plugin('Code Editor: Python', 9_700_000), plugin('Multiple Choice Question', 0, true)], false)
  const text = body().textContent ?? ''
  expect(text).toContain('courses.enrollPlugins.bodyDownload:2')
  expect(text).toContain('7.3\u00a0MB')
  expect(text).toContain('9.7\u00a0MB')
  expect(text).toContain('courses.enrollPlugins.status.onDevice')
  expect(byTest('enroll-download-total')?.textContent).toBe('17.0\u00a0MB')
  expect(byTest('enroll-download')?.textContent).toContain('courses.enrollPlugins.enrollAndDownload')
  expect(byTest('enroll-wifi-note')).toBeNull()
})

it('on mobile data waits for Wi-Fi only above 20\u00a0MB', async () => {
  render([plugin('Code Editors', 25_100_000), plugin('Workout Assist', 7_300_000)], true)
  expect(byTest('enroll-wifi-note')?.textContent).toContain('courses.enrollPlugins.meteredNote')
  expect(byTest('enroll-download')).toBeNull()
  mounted.splice(0).forEach(w => w.unmount())

  render([plugin('Code Editors', 12_000_000), plugin('Workout Assist', 7_300_000)], true)
  expect(byTest('enroll-wifi-note')).toBeNull()
  expect(byTest('enroll-download')).not.toBeNull()
})

it('defers the download or downloads now, as the learner picks', async () => {
  const wrapper = render([plugin('Code Editors', 25_100_000)], true)
  ;(byTest('enroll-on-wifi') as HTMLElement).click()
  ;(byTest('enroll-download-now') as HTMLElement).click()
  await wrapper.vm.$nextTick()
  expect(wrapper.emitted('defer')).toHaveLength(1)
  expect(wrapper.emitted('continue')).toHaveLength(1)
})

it('says a plugin is on this device only once it is installed', () => {
  render([plugin('Workout Assist', 7_300_000), plugin('Chart Maker', 0), plugin('Multiple Choice Question', 0, true)], false)
  expect(row('Chart Maker')).toContain('courses.enrollPlugins.status.noDownload')
  expect(row('Chart Maker')).not.toContain('courses.enrollPlugins.status.onDevice')
  expect(row('Multiple Choice Question')).toContain('courses.enrollPlugins.status.onDevice')
  expect(body().textContent).toContain('courses.enrollPlugins.bodyDownload:1')
})

it('does not claim plugins are installed when they only need no download', () => {
  render([plugin('Chart Maker', 0), plugin('Multiple Choice Question', 0, true)], false)
  expect(body().textContent).toContain('courses.enrollPlugins.bodySetup')
  expect(body().textContent).not.toContain('courses.enrollPlugins.bodyReady')
})

it('fills the bar with the plugins this batch has finished', async () => {
  const wrapper = render([plugin('A', 0), plugin('B', 0), plugin('C', 0, true)], false, { installing: true })
  expect(barWidth()).toBe('0%')
  await wrapper.setProps({ progress: { A: { step: 'installing', index: 1, total: 2 } } })
  expect(barWidth()).toBe('0%')
  await wrapper.setProps({ progress: { A: { step: 'done', index: 1, total: 2 }, B: { step: 'installing', index: 2, total: 2 } } })
  expect(barWidth()).toBe('50%')
  expect(row('A')).toContain('courses.enrollPlugins.status.onDevice')
  expect(row('B')).toContain('courses.enrollPlugins.status.installing')
  await wrapper.setProps({ progress: { A: { step: 'done', index: 1, total: 2 }, B: { step: 'done', index: 2, total: 2 } } })
  expect(barWidth()).toBe('100%')
})

it('counts dependencies the list does not name, and never rounds up to full', () => {
  const done = Object.fromEntries(Array.from({ length: 299 }, (_, i) =>
    [`dep-${i}`, { step: 'done', index: i + 1, total: 300 }]))
  render([plugin('Code Editors', 0)], false, {
    installing: true, progress: { ...done, 'Code Editors': { step: 'installing', index: 300, total: 300 } },
  })
  expect(barWidth()).toBe('99%')
})

it('offers a retry after a failure', () => {
  render([plugin('Chart Maker', 0)], false, { error: 'disk is read-only' })
  expect(byTest('enroll-download')?.textContent).toContain('common.actions.retry')
  expect(body().querySelector('[role=alert]')?.textContent).toContain('disk is read-only')
})
