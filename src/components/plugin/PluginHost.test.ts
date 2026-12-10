import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { open as openFileDialog } from '@tauri-apps/plugin-dialog'
import { readFile } from '@tauri-apps/plugin-fs'
import { basename } from '@tauri-apps/api/path'
import { CREDENTIALS_CHANGED } from '@/composables/credentialEvents'
import type { Element, PluginManifest } from '@/types'
import PluginHost from './PluginHost.vue'
import { IRL_REVIEW_PLUGIN_ID } from '@/utils/irlReviewConfig'

const invoke = vi.hoisted(() => vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key, locale: { value: 'en' } }) }))
const progress = vi.hoisted(() => ({ handler: null as null | ((event: { payload: unknown }) => void) }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_: string, handler: (event: { payload: unknown }) => void) => {
    progress.handler = handler
    return () => { progress.handler = null }
  }),
}))
vi.mock('@tauri-apps/api/path', () => ({ basename: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))
vi.mock('@tauri-apps/plugin-fs', () => ({ readFile: vi.fn() }))

const { PluginIframe, resolveSubmit, resolveCapabilityRequest, resolvePickFiles } = vi.hoisted(() => {
  const resolveSubmit = vi.fn()
  const resolvePickFiles = vi.fn()
  const resolveCapabilityRequest = vi.fn()
  // A stand-in frame: the host drives it through the exposed port methods.
  const PluginIframe = {
    name: 'PluginIframe',
    emits: ['ready', 'request-capability', 'persist-state', 'emit-event', 'submit', 'complete', 'pick-files', 'progress', 'error'],
    setup(_: unknown, { expose }: { expose: (api: Record<string, unknown>) => void }) {
      expose({ resolveSubmit, sendSubmitAck: vi.fn(), resolveCapabilityRequest, resolveEvent: vi.fn(), resolvePickFiles, sendCapabilityGranted: vi.fn(), sendCapabilityRevoked: vi.fn() })
      return () => null
    },
  }
  return { PluginIframe, resolveSubmit, resolveCapabilityRequest, resolvePickFiles }
})
vi.mock('./PluginIframe.vue', () => ({ default: PluginIframe }))

const manifest = { name: 'Code runner', kinds: ['graded'], grader: 'grader.wasm', capabilities: [], entry: 'index.html', author_did: 'did:peer:4zQm' } as unknown as PluginManifest
const element = { id: 'el-1', plugin_id: 'did:peer:4zQm#runner', plugin_min_version: '1.2.0', content_inline: '{}' } as unknown as Element
/** The installed version `plugin_resolve` picks for the lesson. */
const resolved = { plugin_cid: 'cid-1-9', plugin_id: 'did:peer:4zQm#runner', version: '1.9.0', enabled: true }

function backend(grade: () => Promise<unknown>) {
  invoke.mockImplementation(async (command) => {
    if (command === 'plugin_resolve') return resolved
    if (command === 'plugin_get_manifest') return manifest
    if (command === 'plugin_list_permissions') return []
    if (command === 'plugin_load_element_state') return null
    if (command === 'plugin_submit_and_grade') return grade()
    return undefined
  })
}

const announced = vi.fn()
beforeEach(() => { invoke.mockReset(); resolveSubmit.mockReset(); resolveCapabilityRequest.mockReset(); window.addEventListener(CREDENTIALS_CHANGED, announced) })
afterEach(() => { window.removeEventListener(CREDENTIALS_CHANGED, announced); announced.mockReset() })

it.each([
  ['uses the display name', () => Promise.resolve('leaf.png'), 'leaf.png'],
  ['handles an empty display name', () => Promise.resolve(''), 'attachment'],
  ['handles an unavailable display name', () => Promise.reject(new Error('no basename')), 'attachment'],
] as const)('Android picker %s and keeps the original selected bytes', async (_, resolveName, name) => {
  const uri = 'content://com.android.providers.downloads.documents/document/raw%3A%2Fstorage%2Femulated%2F0%2FDownload%2Fleaf.png'
  const data = new Uint8Array([1, 2, 3])
  vi.mocked(openFileDialog).mockResolvedValue([uri])
  vi.mocked(readFile).mockResolvedValue(data)
  vi.mocked(basename).mockImplementation(resolveName)
  resolvePickFiles.mockClear()
  backend(() => Promise.resolve(null))
  const wrapper = mount(PluginHost, { props: { element }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  wrapper.getComponent(PluginIframe).vm.$emit('pick-files', 17, { multiple: true })
  await flushPromises()
  expect(readFile).toHaveBeenCalledWith(uri)
  expect(resolvePickFiles).toHaveBeenCalledWith(17, { files: [{ name, size: 3, data }] })
  wrapper.unmount()
})

it.each([
  ['a graded submission announces credential changes', () => Promise.resolve({ version: '1', score: 0.9, details: null }), 1],
  ['a failed grade stays silent', () => Promise.reject(new Error('grader trapped')), 0],
])('%s', async (_, grade, times) => {
  backend(grade)
  const wrapper = mount(PluginHost, { props: { element, enrollmentId: 'enr-1' }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  wrapper.getComponent(PluginIframe).vm.$emit('submit', 7, { answer: 1 }, null)
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('plugin_submit_and_grade', expect.objectContaining({ elementId: 'el-1', enrollmentId: 'enr-1' }))
  expect(resolveSubmit).toHaveBeenCalledTimes(1)
  expect(announced).toHaveBeenCalledTimes(times)
  wrapper.unmount()
})

it('in a hosted attempt hands the submission to the page and grades, stores and announces nothing', async () => {
  backend(() => Promise.resolve({ version: '1', score: 1, details: null }))
  const wrapper = mount(PluginHost, { props: { element, hosted: true }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  const frame = wrapper.getComponent(PluginIframe)
  frame.vm.$emit('persist-state', { source: 'console.log(1)' })
  frame.vm.$emit('submit', 3, { source: 'console.log(2)' }, null)
  await flushPromises()
  expect(wrapper.emitted('submission')).toEqual([[{ source: 'console.log(2)' }]])
  const commands = invoke.mock.calls.map(([command]) => command)
  expect(commands).not.toContain('plugin_submit_and_grade')
  expect(commands).not.toContain('plugin_load_element_state')
  expect(commands).not.toContain('plugin_save_element_state')
  expect(announced).not.toHaveBeenCalled()
  wrapper.unmount()
})

it('shows a failed install with a retry that installs again', async () => {
  let installs = 0
  invoke.mockImplementation(async command => {
    if (command === 'plugin_ensure_installed') {
      installs += 1
      if (installs === 1) throw new Error('No space left on device')
      return true
    }
    if (command === 'plugin_list_permissions') return []
    if (command === 'plugin_resolve') return resolved
    if (command === 'plugin_get_manifest') return manifest
    return null
  })
  const wrapper = mount(PluginHost, { props: { element }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  expect(wrapper.text()).toContain('plugins.host.installFailed')
  expect(wrapper.findComponent(PluginIframe).exists()).toBe(false)
  expect(invoke).not.toHaveBeenCalledWith('plugin_get_manifest', expect.anything())
  await wrapper.get('[data-testid="plugin-install-retry"]').trigger('click')
  await flushPromises()
  expect(installs).toBe(2)
  expect(wrapper.text()).not.toContain('plugins.host.installFailed')
  expect(wrapper.findComponent(PluginIframe).exists()).toBe(true)
  wrapper.unmount()
})

it('routes public configuration only to the visual authoring editor', async () => {
  backend(async () => null)
  const configuration = { preset: 'arm-raise' }
  invoke.mockImplementation(async command => {
    if (command === 'plugin_get_manifest') return { ...manifest, authoring: true, kinds: ['interactive'], grader: null }
    if (command === 'plugin_list_permissions') return []
    if (command === 'plugin_resolve') return resolved
    return null
  })
  for (const mode of ['learn', 'author'] as const) {
    const wrapper = mount(PluginHost, { props: { element, mode }, global: { mocks: { $t: (key: string) => key } } })
    await flushPromises()
    wrapper.findComponent(PluginIframe).vm.$emit('emit-event', 3, 'author_config', configuration)
    expect(wrapper.emitted('author-config')).toEqual(mode === 'author' ? [[JSON.stringify(configuration)]] : undefined)
    wrapper.unmount()
  }
})

it('keeps answers out of an authored configuration, which is published as is', async () => {
  invoke.mockImplementation(async command => {
    if (command === 'plugin_get_manifest') return { ...manifest, authoring: true, kinds: ['graded', 'interactive'] }
    if (command === 'plugin_list_permissions') return []
    if (command === 'plugin_resolve') return resolved
    return null
  })
  const wrapper = mount(PluginHost, { props: { element, mode: 'author' }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  const frame = wrapper.findComponent(PluginIframe)
  frame.vm.$emit('emit-event', 3, 'author_config', { target: 'x', grader_private: { answer: 'x' } })
  frame.vm.$emit('emit-event', 4, 'author_config', { target: 'x' })
  expect(wrapper.emitted('author-config')).toEqual([[JSON.stringify({ target: 'x' })]])
  wrapper.unmount()
})

it('grades an authored activity from a published course against its published configuration', async () => {
  const published = JSON.stringify({ target: '2sin(x)', x_min: -5, x_max: 5 })
  invoke.mockImplementation(async (command, args) => {
    if (command === 'plugin_get_manifest') return { ...manifest, authoring: true, kinds: ['graded', 'interactive'] }
    if (command === 'plugin_list_permissions') return []
    if (command === 'plugin_resolve') return resolved
    if (command === 'content_resolve_text') return args?.identifier === 'a'.repeat(64) ? published : null
    if (command === 'plugin_submit_and_grade') return { version: '1', score: 1, details: null }
    return null
  })
  const fromCourse = { ...element, content_inline: null, content_cid: 'a'.repeat(64) } as unknown as Element
  const wrapper = mount(PluginHost, { props: { element: fromCourse, enrollmentId: 'enr-1' }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  wrapper.getComponent(PluginIframe).vm.$emit('submit', 5, { expression: 'sin(x)+sin(x)' }, null)
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('plugin_submit_and_grade', expect.objectContaining({ contentJson: published }))
  wrapper.unmount()
})

it('plays a lesson in the installed version it resolves to and grades by the plugin name', async () => {
  backend(() => Promise.resolve({ version: '1', score: 1, details: null }))
  const wrapper = mount(PluginHost, { props: { element, enrollmentId: 'enr-1' }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  const lesson = { pluginId: 'did:peer:4zQm#runner', minVersion: '1.2.0' }
  expect(invoke).toHaveBeenCalledWith('plugin_ensure_installed', lesson)
  expect(invoke).toHaveBeenCalledWith('plugin_resolve', lesson)
  expect(invoke).toHaveBeenCalledWith('plugin_get_manifest', { pluginCid: 'cid-1-9' })
  expect(invoke).toHaveBeenCalledWith('plugin_list_permissions', { pluginId: 'did:peer:4zQm#runner' })
  expect(wrapper.getComponent(PluginIframe).vm.$attrs['plugin-cid']).toBe('cid-1-9')
  wrapper.getComponent(PluginIframe).vm.$emit('submit', 1, { answer: 1 }, null)
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('plugin_submit_and_grade', expect.objectContaining(lesson))
  wrapper.unmount()
})

/** A newer version of a camera plugin: the learner allowed the camera for an
 *  earlier version; this one declares `capabilities`. */
function mountNewerVersion(capabilities: string[]) {
  invoke.mockImplementation(async (command) => {
    if (command === 'plugin_resolve') return resolved
    if (command === 'plugin_get_manifest') return { ...manifest, kinds: ['interactive'], capabilities }
    if (command === 'plugin_list_permissions') {
      return [{ plugin_id: 'did:peer:4zQm#runner', capability: 'camera', scope: 'always', granted_at: '', granted_until: null }]
    }
    return undefined
  })
  return mount(PluginHost, { props: { element, enrollmentId: 'enr-1' }, global: { mocks: { $t: (key: string) => key } } })
}

it('camera consent carries to a newer version and only the capability it adds is asked for', async () => {
  const wrapper = mountNewerVersion(['camera', 'microphone'])
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('plugin_set_media_grants', { camera: true, microphone: false })
  const frame = wrapper.getComponent(PluginIframe)
  frame.vm.$emit('request-capability', 1, 'camera', '')
  await flushPromises()
  expect(resolveCapabilityRequest).toHaveBeenCalledWith(1, true)
  expect(wrapper.findComponent({ name: 'PermissionPrompt' }).exists()).toBe(false)
  frame.vm.$emit('request-capability', 2, 'microphone', '')
  await flushPromises()
  expect(resolveCapabilityRequest).not.toHaveBeenCalledWith(2, true)
  expect(wrapper.findComponent({ name: 'PermissionPrompt' }).props('capability')).toBe('microphone')
  wrapper.unmount()
})

it('a carried grant does not reach a version that no longer declares the capability', async () => {
  const wrapper = mountNewerVersion(['microphone'])
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('plugin_set_media_grants', { camera: false, microphone: false })
  wrapper.getComponent(PluginIframe).vm.$emit('request-capability', 1, 'camera', '')
  await flushPromises()
  expect(resolveCapabilityRequest).toHaveBeenCalledWith(1, false)
  expect(wrapper.findComponent({ name: 'PermissionPrompt' }).exists()).toBe(false)
  wrapper.unmount()
})

it('a grade on an earlier screen says it was practice and announces no credential', async () => {
  backend(() => Promise.resolve({ version: '1', score: 1, details: null, practice: 'screen_updating' }))
  const wrapper = mount(PluginHost, { props: { element, enrollmentId: 'enr-1' }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  wrapper.getComponent(PluginIframe).vm.$emit('submit', 1, { answer: 1 }, null)
  await flushPromises()
  expect(wrapper.find('[data-testid="plugin-practice-only"]').exists()).toBe(true)
  expect(announced).not.toHaveBeenCalled()
  expect(resolveSubmit).toHaveBeenCalledWith(1, { score: 1 })
  wrapper.unmount()
})

/** A backend whose plugin still has `bytes` to download. */
function downloading(options: { bytes: number; metered?: boolean; updating?: boolean; ensure?: () => Promise<unknown>; kinds?: string[] }) {
  invoke.mockImplementation(async (command) => {
    if (command === 'plugin_download_state') return { name: 'Workout Assist', bytes: options.bytes, updating: options.updating ?? false }
    if (command === 'network_is_metered') return options.metered ?? false
    if (command === 'plugin_ensure_installed') return options.ensure ? options.ensure() : true
    if (command === 'plugin_resolve') return resolved
    if (command === 'plugin_get_manifest') return { ...manifest, kinds: options.kinds ?? manifest.kinds }
    if (command === 'plugin_list_permissions') return []
    return null
  })
}
const mountLesson = () => mount(PluginHost, { props: { element, enrollmentId: 'enr-1' }, global: { mocks: { $t: (key: string) => key } } })
const view = (wrapper: ReturnType<typeof mountLesson>) => wrapper.find('[data-download-state]').attributes('data-download-state')

it('on mobile data a download over 20 MB waits for Wi-Fi until Download now', async () => {
  downloading({ bytes: 25_000_000, metered: true })
  const wrapper = mountLesson()
  await flushPromises()
  expect(view(wrapper)).toBe('wifi')
  expect(invoke).not.toHaveBeenCalledWith('plugin_ensure_installed', expect.anything())
  await wrapper.get('[data-testid="plugin-download-now"]').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('plugin_ensure_installed', { pluginId: 'did:peer:4zQm#runner', minVersion: '1.2.0' })
  expect(wrapper.findComponent(PluginIframe).exists()).toBe(true)
  wrapper.unmount()
})

it('a waiting download starts by itself once on Wi-Fi', async () => {
  vi.useFakeTimers()
  let metered = true
  downloading({ bytes: 25_000_000 })
  const base = invoke.getMockImplementation()!
  invoke.mockImplementation(async (command, args) => (command === 'network_is_metered' ? metered : base(command, args)))
  const wrapper = mountLesson()
  await vi.advanceTimersByTimeAsync(0)
  expect(view(wrapper)).toBe('wifi')
  metered = false
  await vi.advanceTimersByTimeAsync(15_000)
  expect(invoke).toHaveBeenCalledWith('plugin_ensure_installed', expect.anything())
  expect(wrapper.find('[data-download-state]').exists()).toBe(false)
  wrapper.unmount()
  vi.useRealTimers()
})

it('under 20 MB on mobile data downloads at once and shows its progress', async () => {
  let finish: (value: boolean) => void = () => {}
  downloading({ bytes: 7_300_000, metered: true, ensure: () => new Promise(resolve => { finish = resolve }) })
  const wrapper = mountLesson()
  await flushPromises()
  expect(view(wrapper)).toBe('downloading')
  progress.handler?.({ payload: { plugin_id: 'did:peer:4zQm#runner', done: 4_100_000, total: 7_300_000 } })
  await flushPromises()
  expect(wrapper.get('[role="progressbar"]').attributes('aria-valuenow')).toBe('56')
  finish(true)
  await flushPromises()
  expect(wrapper.findComponent(PluginIframe).exists()).toBe(true)
  wrapper.unmount()
})

it('short of space says how much more it needs and tries again', async () => {
  let attempts = 0
  downloading({ bytes: 7_300_000, ensure: async () => {
    attempts += 1
    if (attempts === 1) throw 'plugin-download:need-space:3100000 not enough space: 3100000 more bytes needed'
    return true
  } })
  const wrapper = mountLesson()
  await flushPromises()
  expect(view(wrapper)).toBe('space')
  expect(wrapper.text()).not.toContain('plugins.host.installFailed')
  await wrapper.get('[data-testid="plugin-download-retry"]').trigger('click')
  await flushPromises()
  expect(attempts).toBe(2)
  expect(wrapper.findComponent(PluginIframe).exists()).toBe(true)
  wrapper.unmount()
})

it('with no source asks for a connection and retries once online', async () => {
  let online = false
  downloading({ bytes: 7_300_000, ensure: async () => {
    if (!online) throw 'plugin-download:unavailable: plugin file ui/app.js is unavailable'
    return true
  } })
  const wrapper = mountLesson()
  await flushPromises()
  expect(view(wrapper)).toBe('offline')
  online = true
  window.dispatchEvent(new Event('online'))
  await flushPromises()
  expect(wrapper.findComponent(PluginIframe).exists()).toBe(true)
  wrapper.unmount()
})

it.each([
  ['an interactive activity shows a quiet update banner', ['interactive'], 'plugin-updating'],
  ['a graded activity says its result is practice only', ['graded'], 'plugin-practice-only'],
])('while an update downloads, %s', async (_, kinds, banner) => {
  downloading({ bytes: 0, updating: true, kinds })
  const wrapper = mountLesson()
  await flushPromises()
  expect(wrapper.find(`[data-testid="${banner}"]`).exists()).toBe(true)
  expect(wrapper.findComponent(PluginIframe).exists()).toBe(true)
  wrapper.unmount()
})

it("floats the plugin's setup progress over the activity until it clears it", async () => {
  backend(async () => null)
  const wrapper = mount(PluginHost, { props: { element }, global: { mocks: { $t: (key: string) => key } } })
  await flushPromises()
  const frame = wrapper.getComponent(PluginIframe)
  frame.vm.$emit('ready', [])
  frame.vm.$emit('progress', { title: 'Starting Python', detail: 'Loading the engine', fraction: null, step: null, steps: null })
  await flushPromises()
  const overlay = wrapper.get('[data-testid="plugin-progress-overlay"]')
  expect(overlay.classes()).toContain('pointer-events-none')
  expect(overlay.text()).toContain('Starting Python')
  expect(overlay.text()).toContain('Loading the engine')
  frame.vm.$emit('progress', null)
  await flushPromises()
  expect(wrapper.find('[data-testid="plugin-progress-overlay"]').exists()).toBe(false)
  wrapper.unmount()
})

it('resolves a published IRL Review configuration by its signed reference', async () => {
  const irlConfig = {
    format_version: 1,
    prompt: 'Upload a photograph of your circuit.',
    accept: 'image/*,application/pdf',
    max_file_bytes: 10_485_760,
    max_files: 3,
    rubric: [
      {
        id: 'clarity',
        title: 'Clarity',
        description: 'Labels are legible.',
        weight: 1,
        levels: [{ id: 'pass', label: 'Meets', description: 'Clear labels', score: 1 }],
      },
    ],
    completion_rule: 'released_passing',
    pass_score: 0.7,
    due_at: '2026-12-20T17:00:00Z',
    cutoff_at: null,
    max_attempts: 2,
    default_skills: ['circuits'],
  }
  const configHash = 'b'.repeat(64)
  invoke.mockImplementation(async (command, args) => {
    if (command === 'plugin_resolve') return resolved
    if (command === 'plugin_get_manifest') {
      return { ...manifest, name: 'IRL Review', authoring: false, kinds: ['interactive'], grader: null }
    }
    if (command === 'plugin_list_permissions') return []
    if (command === 'irl_attempt_history') return []
    if (command === 'irl_enrolled_config_cid') return configHash
    if (command === 'content_resolve_text') return args?.identifier === configHash ? JSON.stringify(irlConfig) : null
    return null
  })
  const hydratedElement = {
    ...element,
    plugin_id: IRL_REVIEW_PLUGIN_ID,
    // The saved config is authoritative even when an older draft has inline content.
    content_inline: '{"prompt":"Old draft"}',
    content_cid: null,
    plugin_config_cid: configHash,
  } as unknown as Element
  const wrapper = mount(PluginHost, {
    props: { element: hydratedElement, enrollmentId: 'enr-1' },
    global: { mocks: { $t: (key: string) => key } },
  })
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('content_resolve_text', { identifier: configHash, maxBytes: 2_000_000 })
  expect(wrapper.getComponent(PluginIframe).vm.$attrs.content).toEqual(irlConfig)
  wrapper.unmount()
})

it('in preview mode intercepts IRL Review submissions in-memory with zero production side effects', async () => {
  invoke.mockImplementation(async (command) => {
    if (command === 'plugin_resolve') return resolved
    if (command === 'plugin_get_manifest') {
      return { ...manifest, name: 'IRL Review', authoring: false, kinds: ['interactive'], grader: null }
    }
    if (command === 'plugin_list_permissions') return []
    return null
  })
  const wrapper = mount(PluginHost, {
    props: { element, preview: true },
    global: { mocks: { $t: (key: string) => key } },
  })
  await flushPromises()
  const frame = wrapper.getComponent(PluginIframe)
  const samplePayload = { files: [{ name: 'sketch.png', mime: 'image/png', size: 42, data_b64: 'AAAA' }], comment: 'Preview sample' }
  frame.vm.$emit('persist-state', { draft: 'ignore' })
  frame.vm.$emit('submit', 9, samplePayload, { type: 'irl_review', skills: ['circuits'] })
  await flushPromises()

  frame.vm.$emit('complete', 1, null)
  frame.vm.$emit('complete', 1, 0.8)
  expect(wrapper.emitted('complete')).toBeUndefined()
  expect(wrapper.emitted('scored-complete')).toBeUndefined()
  expect(wrapper.emitted('preview-submit')).toEqual([[samplePayload]])
  expect(resolveSubmit).toHaveBeenCalledWith(9, expect.objectContaining({ preview: true }))
  const commands = invoke.mock.calls.map(([command]) => command)
  expect(commands).not.toContain('irl_submit_for_review')
  expect(commands).not.toContain('irl_post_review')
  expect(commands).not.toContain('plugin_submit_and_grade')
  expect(commands).not.toContain('plugin_load_element_state')
  expect(commands).not.toContain('plugin_save_element_state')
  expect(announced).not.toHaveBeenCalled()
  wrapper.unmount()
})

it('opens and saves an enrolled upload with the frozen attempt id and applies only host-recorded progress', async () => {
  const attempt = { id: 'offline-1', revisions: [] }
  const progress = { element_id: element.id, enrollment_id: 'enr-1', status: 'submitted', score: null }
  invoke.mockImplementation(async command => {
    if (command === 'plugin_resolve') return resolved
    if (command === 'plugin_get_manifest') return { ...manifest, kinds: ['interactive'], grader: null }
    if (command === 'plugin_list_permissions') return []
    if (command === 'irl_attempt_history') return []
    if (command === 'get_progress') return [{ ...progress, status: 'completed', score: 0.91 }]
    if (command === 'irl_list_my_submissions') return []
    if (command === 'irl_start_attempt') return attempt
    if (command === 'irl_save_evidence') return { attempt, progress }
    return null
  })
  const wrapper = mount(PluginHost, {
    props: { element: { ...element, plugin_id: IRL_REVIEW_PLUGIN_ID }, enrollmentId: 'enr-1' },
    global: { mocks: { $t: (key: string) => key } },
  })
  await flushPromises()
  const frame = wrapper.getComponent(PluginIframe)
  frame.vm.$emit('emit-event', 1, 'irl_start', { number: 1 })
  await flushPromises()
  frame.vm.$emit('submit', 2, { files: [], comment: 'Draft' }, { type: 'irl_review', attempt_id: attempt.id, revision: 1 })
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('irl_save_evidence', {
    attemptId: attempt.id, revision: 1, confirmLate: false, evidence: { files: [], comment: 'Draft', skills: [] },
  })
  expect(wrapper.emitted('progress')).toEqual([[progress]])
  frame.vm.$emit('emit-event', 3, 'irl_refresh', {})
  await flushPromises()
  expect(wrapper.emitted('progress')).toEqual([[progress], [{ ...progress, status: 'completed', score: 0.91 }]])
  frame.vm.$emit('complete', 1, 1)
  expect(wrapper.emitted('scored-complete')).toBeUndefined()
  expect(wrapper.emitted('complete')).toBeUndefined()
  wrapper.unmount()
})

it('saves a cached 0.1.0 submission twice against the same host-bound evidence revision', async () => {
  const attempt = { id: 'first', number: 1, revisions: [{ number: 1, receipt: 'saved_local' }] }
  invoke.mockImplementation(async cmd => {
    if (cmd === 'plugin_resolve') return { ...resolved, version: '0.1.0', plugin_id: IRL_REVIEW_PLUGIN_ID }
    if (cmd === 'plugin_get_manifest') return { ...manifest, id: IRL_REVIEW_PLUGIN_ID, version: '0.1.0', kinds: ['interactive'], grader: null }
    if (cmd === 'irl_attempt_history' || cmd === 'plugin_list_permissions') return []
    if (cmd === 'irl_start_attempt') return attempt
    if (cmd === 'irl_save_evidence') return { attempt, progress: {} }
    return null
  })
  const wrapper = mount(PluginHost, {
    props: { element: { ...element, plugin_id: IRL_REVIEW_PLUGIN_ID, plugin_min_version: '0.1.0' }, enrollmentId: 'en' },
    global: { mocks: { $t: (key: string) => key } },
  })
  await flushPromises()
  const payload = { files: [{ name: 'leaf.txt', mime: 'text/plain', size: 1, data_b64: 'YQ==' }], comment: 'Leaf' }
  for (const id of [1, 2]) wrapper.getComponent(PluginIframe).vm.$emit('submit', id, payload, { type: 'irl_review', skills: ['botany'] })
  await flushPromises()
  const saves = invoke.mock.calls.filter(([command]) => command === 'irl_save_evidence')
  expect(saves).toHaveLength(2)
  for (const [, args] of saves) expect(args).toEqual({
    attemptId: 'first', revision: 1, confirmLate: false, evidence: { ...payload, skills: ['botany'] },
  })
  expect(invoke).toHaveBeenCalledWith('irl_start_attempt', { enrollmentId: 'en', elementId: element.id, number: 1, publishedConfig: null, pluginCid: resolved.plugin_cid })
  wrapper.unmount()
})
