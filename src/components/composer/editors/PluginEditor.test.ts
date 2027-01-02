import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { defineComponent } from 'vue'
import type { Element } from '@/types'
import PluginEditor from './PluginEditor.vue'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key, locale: { value: 'en' } }) }))

it('stages a coach recording in the draft until the instructor saves', async () => {
  const element = { id: 'lesson', plugin_id: null, content_inline: null } as Element
  const plugin = { plugin_cid: 'workout-cid', plugin_id: 'workout', enabled: true, version: '0.1.0', manifest_json: '{"authoring":true}' }
  invoke.mockImplementation(async (cmd: string) => cmd === 'plugin_list' ? [plugin] : cmd === 'plugin_list_available' ? [] : element)
  const PluginHost = defineComponent({ emits: ['author-config'], template: '<div />' })
  const wrapper = mount(PluginEditor, {
    props: { element },
    global: {
      mocks: { $t: (key: string) => key },
      stubs: { PluginHost, AppButton: { template: '<button><slot /></button>' }, AppBadge: true },
    },
  })
  await flushPromises()
  await wrapper.get('select').setValue('workout')
  const editor = wrapper.getComponent(PluginHost)
  expect(editor.attributes('mode')).toBe('author')
  const config = JSON.stringify({ duration: 3000, frames: [], clip: {type:'video/webm', data:'example'} })
  editor.vm.$emit('author-config', config)
  expect(invoke).not.toHaveBeenCalledWith('update_element', expect.anything())
  await wrapper.get('button').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('update_element', {
    elementId: 'lesson', req: { plugin_id: 'workout', plugin_min_version: '0.1.0', content_inline: config },
  })
  wrapper.unmount()
})

const $t = (key: string, params?: Record<string, unknown>) =>
  params ? `${key} ${Object.values(params).join(' ')}` : key
const waitingPlugins = [
  { plugin_id: 'model', name: '3D Model Explorer', version: '0.1.0', size_bytes: 8_900_000 },
  { plugin_id: 'workout', name: 'Workout Assist', version: '0.2.0', size_bytes: 12_000_000 },
  { plugin_id: 'lab', name: 'Language Lab', version: '0.3.0', size_bytes: 450_000 },
]

function mountWithWaiting(element: Element) {
  const installed: { plugin_id: string }[] = []
  invoke.mockReset()
  invoke.mockImplementation(async (cmd: string, args?: { pluginId?: string }) => {
    if (cmd === 'plugin_list') return [...installed]
    if (cmd === 'plugin_list_available') {
      return waitingPlugins.filter(w => !installed.some(i => i.plugin_id === w.plugin_id))
    }
    if (cmd === 'plugin_ensure_installed') {
      const waiting = waitingPlugins.find(w => w.plugin_id === args?.pluginId)
      if (waiting) installed.push({ ...waiting, plugin_cid: `${waiting.plugin_id}-cid`, enabled: true, manifest_json: '{"authoring":true}' } as { plugin_id: string })
      return true
    }
    return element
  })
  const PluginHost = defineComponent({ template: '<div />' })
  const wrapper = mount(PluginEditor, {
    props: { element },
    global: {
      mocks: { $t },
      stubs: { PluginHost, AppButton: { template: '<button><slot /></button>' }, AppBadge: true },
    },
  })
  return { wrapper, PluginHost }
}

it('stores a picked plugin on the device only when the author saves the lesson', async () => {
  const element = { id: 'lesson', plugin_id: null, content_inline: null } as Element
  const { wrapper, PluginHost } = mountWithWaiting(element)
  await flushPromises()
  expect(wrapper.get('option[value="model"]').text()).toBe('3D Model Explorer v0.1.0 · +8.9 MB')
  await wrapper.get('select').setValue('model')
  await flushPromises()
  expect(invoke).not.toHaveBeenCalledWith('plugin_ensure_installed', expect.anything())
  expect(wrapper.get('[role="status"]').text()).toBe('instructor.editors.plugin.downloadsOnSave 3D Model Explorer 8.9 MB')
  expect(wrapper.findComponent(PluginHost).exists()).toBe(false)

  await wrapper.get('button').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('plugin_ensure_installed', { pluginId: 'model', minVersion: '0.1.0' })
  expect(invoke).toHaveBeenCalledWith('update_element', {
    elementId: 'lesson', req: { plugin_id: 'model', plugin_min_version: '0.1.0', content_inline: '{}' },
  })
  expect(wrapper.getComponent(PluginHost).attributes('mode')).toBe('author')
  expect(wrapper.get('option[value="model"]').text()).toBe('3D Model Explorer v0.1.0')
  wrapper.unmount()
})

it('shows a failed install of the lesson plugin with a retry', async () => {
  invoke.mockReset()
  const element = { id: 'lesson', plugin_id: 'model', plugin_min_version: '0.1.0', content_inline: null } as Element
  let installs = 0
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'plugin_ensure_installed') {
      installs += 1
      if (installs === 1) throw 'No space left on device'
      return true
    }
    if (cmd === 'plugin_list' || cmd === 'plugin_list_available') return []
    return element
  })
  const wrapper = mount(PluginEditor, {
    props: { element },
    global: {
      mocks: { $t: (key: string) => key },
      stubs: { teleport: true, PluginHost: true, AppButton: { template: '<button><slot /></button>' }, AppBadge: true },
    },
  })
  await flushPromises()
  expect(wrapper.text()).toContain('instructor.editors.plugin.installFailed')
  await wrapper.get('[data-testid="plugin-install-retry"]').trigger('click')
  await flushPromises()
  expect(installs).toBe(2)
  expect(wrapper.text()).not.toContain('instructor.editors.plugin.installFailed')
  wrapper.unmount()
})

it('shows a failed install on save with a retry that saves again', async () => {
  const element = { id: 'lesson', plugin_id: null, content_inline: null } as Element
  const { wrapper } = mountWithWaiting(element)
  const fallback = invoke.getMockImplementation()
  let failed = false
  invoke.mockImplementation(async (cmd: string, args?: { pluginId?: string }) => {
    if (cmd === 'plugin_ensure_installed' && !failed) {
      failed = true
      throw 'No space left on device'
    }
    return fallback?.(cmd, args)
  })
  await flushPromises()
  await wrapper.get('select').setValue('model')
  await flushPromises()
  await wrapper.get('button').trigger('click')
  await flushPromises()
  expect(wrapper.get('[role="alert"]').text()).toContain('instructor.editors.plugin.installFailed')
  expect(invoke).not.toHaveBeenCalledWith('update_element', expect.anything())
  await wrapper.get('[data-testid="plugin-install-retry"]').trigger('click')
  await flushPromises()
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  expect(invoke).toHaveBeenCalledWith('update_element', {
    elementId: 'lesson', req: { plugin_id: 'model', plugin_min_version: '0.1.0', content_inline: '{}' },
  })
  wrapper.unmount()
})

it('installs nothing when the author tries three plugins and then cancels', async () => {
  const element = { id: 'lesson', plugin_id: null, content_inline: null } as Element
  const { wrapper } = mountWithWaiting(element)
  await flushPromises()
  for (const cid of ['model', 'workout', 'lab']) {
    await wrapper.get('select').setValue(cid)
    await flushPromises()
  }
  expect(wrapper.get('[role="status"]').text()).toBe('instructor.editors.plugin.downloadsOnSave Language Lab 450 kB')
  await wrapper.get('select').setValue('')
  await flushPromises()
  wrapper.unmount()
  expect(invoke).not.toHaveBeenCalledWith('plugin_ensure_installed', expect.anything())
  expect(invoke).not.toHaveBeenCalledWith('update_element', expect.anything())
})

it('installs a missing plugin when an existing lesson that uses it is opened', async () => {
  const element = { id: 'lesson', plugin_id: 'lab', plugin_min_version: '0.3.0', content_inline: '{}' } as Element
  const { wrapper } = mountWithWaiting(element)
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('plugin_ensure_installed', { pluginId: 'lab', minVersion: '0.3.0' })
  expect(wrapper.find('[role="status"]').exists()).toBe(false)
  wrapper.unmount()
})

it('offers each plugin once and names it by id with the version it was written for', async () => {
  invoke.mockReset()
  const element = { id: 'lesson', plugin_id: null, content_inline: null } as Element
  const versions = ['1.2.0', '1.10.0'].map(version => ({
    plugin_cid: `editor@${version}`, plugin_id: 'did:peer:4zQm#editor', name: 'Editor', version,
    enabled: true, manifest_json: '{"authoring":true}',
  }))
  invoke.mockImplementation(async (cmd: string) =>
    cmd === 'plugin_list' ? versions : cmd === 'plugin_list_available' ? [] : element)
  const PluginHost = defineComponent({ props: ['element'], emits: ['author-config'], template: '<div />' })
  const wrapper = mount(PluginEditor, {
    props: { element },
    global: {
      mocks: { $t: (key: string) => key },
      stubs: { PluginHost, AppButton: { template: '<button><slot /></button>' }, AppBadge: true },
    },
  })
  await flushPromises()
  expect(wrapper.findAll('option').map(o => o.text())).toEqual(['instructor.editors.plugin.pickOption', 'Editor v1.10.0'])
  await wrapper.get('select').setValue('did:peer:4zQm#editor')
  expect(wrapper.getComponent(PluginHost).props('element')).toMatchObject({
    plugin_id: 'did:peer:4zQm#editor', plugin_min_version: '1.10.0',
  })
  wrapper.getComponent(PluginHost).vm.$emit('author-config', '{"a":1}')
  await wrapper.get('button').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('update_element', {
    elementId: 'lesson', req: { plugin_id: 'did:peer:4zQm#editor', plugin_min_version: '1.10.0', content_inline: '{"a":1}' },
  })
  wrapper.unmount()
})

const IRL_PLUGIN_ID = 'did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G#irl-review'
const irlInstalledPlugin = {
  plugin_cid: 'irl-cid-010',
  plugin_id: IRL_PLUGIN_ID,
  name: 'IRL Review',
  version: '0.1.0',
  author_did: 'did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G',
  install_path: '/tmp/irl',
  source: 'builtin',
  enabled: true,
  manifest_json: JSON.stringify({
    id: IRL_PLUGIN_ID,
    name: 'IRL Review',
    version: '0.1.0',
    kinds: ['interactive'],
    authoring: false,
    platforms: ['macos', 'windows', 'linux', 'ios', 'android'],
    capabilities: [],
  }),
}

const irlSummary = {
  plugin_id: IRL_PLUGIN_ID,
  expected_evidence: 'Uploaded work (image, audio, video, or document) with learner note',
  evaluator_kind: 'human',
  platforms: ['macos', 'windows', 'linux', 'ios', 'android'],
  mobile_compatibility_declared: true,
  credential_eligible: false,
}

it('shows capability summary and saves structured IRL Review rubric, terms, and completion rule', async () => {
  invoke.mockReset()
  const element = { id: 'el-irl', title: 'Solder board', plugin_id: null, content_inline: null, plugin_config_cid: null } as unknown as Element
  let storedBytes: number[] = []
  invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === 'plugin_list') return [irlInstalledPlugin]
    if (cmd === 'plugin_list_available') return []
    if (cmd === 'plugin_capability_summary') return irlSummary
    if (cmd === 'irl_get_preview_receipt') {
      return {
        element_id: 'el-irl',
        config_hash: 'h'.repeat(64),
        learner_previewed_at: null,
        reviewer_previewed_at: null,
        verified: false,
      }
    }
    if (cmd === 'content_add') {
      storedBytes = (args?.data as number[]) ?? []
      return { hash: 'c'.repeat(64) }
    }
    if (cmd === 'update_element') {
      return { ...element, plugin_id: IRL_PLUGIN_ID, plugin_min_version: '0.1.0', plugin_config_cid: 'c'.repeat(64) }
    }
    return element
  })

  const wrapper = mount(PluginEditor, {
    props: { element },
    global: {
      mocks: { $t },
      stubs: { teleport: true, PluginHost: true, AppButton: { template: '<button v-bind="$attrs"><slot /></button>' }, AppBadge: { template: '<span><slot /></span>' } },
    },
  })
  await flushPromises()
  await wrapper.get('select').setValue(IRL_PLUGIN_ID)
  await flushPromises()

  // Capability summary card renders expected evidence, human evaluator, mobile support, credential eligibility.
  const capCard = wrapper.get('[data-testid="plugin-capability-card"]')
  expect(capCard.text()).toContain(irlSummary.expected_evidence)
  expect(capCard.text()).toContain('instructor.editors.plugin.capabilities.evaluators.human')
  expect(capCard.text()).toContain('instructor.editors.plugin.capabilities.mobileUnverified')
  expect(capCard.text()).toContain('instructor.editors.plugin.capabilities.notCredentialEligible')

  // Author fills structured IRL Review config fields.
  await wrapper.get('[data-testid="irl-prompt-input"]').setValue('Photograph your soldered board.')
  await wrapper.get('[data-testid="irl-accept-input"]').setValue('image/*,application/pdf')
  await wrapper.get('[data-testid="irl-criterion-title-0"]').setValue('Solder joints')
  await wrapper.get('[data-testid="irl-completion-rule"]').setValue('submission')
  await wrapper.get('[data-testid="irl-due-at"]').setValue('2026-12-20T17:00:00Z')
  await wrapper.get('[data-testid="irl-cutoff-at"]').setValue('2026-12-22T17:00:00Z')
  await wrapper.get('[data-testid="irl-max-attempts"]').setValue('2')
  await flushPromises()

  await wrapper.get('[data-testid="plugin-editor-save"]').trigger('click')
  await flushPromises()

  expect(invoke).toHaveBeenCalledWith('content_add', expect.objectContaining({ data: expect.any(Array) }))
  const savedConfig = JSON.parse(new TextDecoder().decode(new Uint8Array(storedBytes)))
  expect(savedConfig).toMatchObject({
    format_version: 1,
    prompt: 'Photograph your soldered board.',
    accept: 'image/*,application/pdf',
    completion_rule: 'submission',
    due_at: '2026-12-20T17:00:00Z',
    cutoff_at: '2026-12-22T17:00:00Z',
    max_attempts: 2,
  })
  expect(savedConfig.rubric[0].title).toBe('Solder joints')
  expect(invoke).toHaveBeenCalledWith('update_element', {
    elementId: 'el-irl',
    req: {
      plugin_id: IRL_PLUGIN_ID,
      plugin_min_version: '0.1.0',
      content_inline: expect.stringContaining('Photograph your soldered board.'),
      plugin_config_cid: 'c'.repeat(64),
    },
  })
  wrapper.unmount()
})

it('runs isolated learner-then-reviewer preview with zero production writes and invalidates on edit', async () => {
  invoke.mockReset()
  const verifiedHashes = new Map<string, { learner: string | null; reviewer: string | null }>()
  const hashOf = (json: string) => `hash:${json}`
  const initialConfig = JSON.stringify({
    format_version: 1,
    prompt: 'Upload a sketch of your bridge truss.',
    accept: 'image/*',
    max_file_bytes: 5_242_880,
    max_files: 2,
    rubric: [
      {
        id: 'c1',
        title: 'Load paths',
        description: 'Tension and compression marked.',
        weight: 1,
        levels: [
          { id: 'l1', label: 'Meets', description: 'Correct', score: 1 },
          { id: 'l2', label: 'Revise', description: 'Incomplete', score: 0.5 },
        ],
      },
    ],
    completion_rule: 'released_passing',
    pass_score: 0.6,
    due_at: null,
    cutoff_at: null,
    max_attempts: 3,
    default_skills: [],
  })
  const element = {
    id: 'el-truss',
    title: 'Bridge Truss',
    plugin_id: IRL_PLUGIN_ID,
    plugin_min_version: '0.1.0',
    content_inline: null,
    plugin_config_cid: 'd'.repeat(64),
  } as unknown as Element

  invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === 'plugin_ensure_installed') return true
    if (cmd === 'plugin_list') return [irlInstalledPlugin]
    if (cmd === 'plugin_list_available') return []
    if (cmd === 'plugin_capability_summary') return irlSummary
    if (cmd === 'content_get_text') return initialConfig
    if (cmd === 'irl_get_preview_receipt') {
      const h = hashOf(String(args?.configJson ?? ''))
      const entry = verifiedHashes.get(h) ?? { learner: null, reviewer: null }
      return {
        element_id: 'el-truss',
        config_hash: h,
        learner_previewed_at: entry.learner,
        reviewer_previewed_at: entry.reviewer,
        verified: Boolean(entry.learner && entry.reviewer),
      }
    }
    if (cmd === 'irl_record_preview_step') {
      const h = hashOf(String(args?.configJson ?? ''))
      const entry = verifiedHashes.get(h) ?? { learner: null, reviewer: null }
      if (args?.role === 'learner') entry.learner = '2026-12-06T12:00:00Z'
      if (args?.role === 'reviewer') entry.reviewer = '2026-12-06T12:01:00Z'
      verifiedHashes.set(h, entry)
      return {
        element_id: 'el-truss',
        config_hash: h,
        learner_previewed_at: entry.learner,
        reviewer_previewed_at: entry.reviewer,
        verified: Boolean(entry.learner && entry.reviewer),
      }
    }
    return element
  })

  const wrapper = mount(PluginEditor, {
    props: { element },
    global: {
      mocks: { $t },
      stubs: { teleport: true, PluginHost: true, AppButton: { template: '<button v-bind="$attrs"><slot /></button>' }, AppBadge: { template: '<span><slot /></span>' } },
    },
  })
  await flushPromises()

  expect(wrapper.get('[data-testid="irl-preview-status"]').attributes('data-verified')).toBe('false')

  // Open isolated dual preview modal.
  await wrapper.get('[data-testid="irl-open-preview"]').trigger('click')
  await flushPromises()
  expect(wrapper.find('[data-testid="irl-preview-isolation-notice"]').exists()).toBe(true)

  const learner = wrapper.getComponent({ name: 'PluginHost' })
  expect(learner.props('preview')).toBe(true)
  expect(JSON.parse(learner.props('element').content_inline).prompt).toBe('Upload a sketch of your bridge truss.')
  learner.vm.$emit('preview-submit', {
    files: [{ name: 'bridge-sketch.png', mime: 'image/png', size: 3, data_b64: 'AQID' }],
    comment: 'Here is my bridge sketch.',
  })
  await flushPromises()

  expect(invoke).toHaveBeenCalledWith('irl_record_preview_step', expect.objectContaining({
    elementId: 'el-truss',
    role: 'learner',
  }))

  // Step 2: Reviewer opens the resulting evidence and completes review preview.
  expect(wrapper.get('[data-testid="irl-preview-reviewer-evidence"]').text()).toContain('bridge-sketch.png')
  expect(wrapper.get('[data-testid="irl-preview-reviewer-evidence"]').text()).toContain('Here is my bridge sketch.')
  await wrapper.get('[data-testid="irl-preview-reviewer-complete"]').trigger('click')
  await flushPromises()

  expect(invoke).toHaveBeenCalledWith('irl_record_preview_step', expect.objectContaining({
    elementId: 'el-truss',
    role: 'reviewer',
  }))
  expect(wrapper.get('[data-testid="irl-preview-status"]').attributes('data-verified')).toBe('true')

  // Zero production commands invoked during dual preview.
  const cmds = invoke.mock.calls.map(([c]) => c)
  expect(cmds).not.toContain('enroll')
  expect(cmds).not.toContain('irl_submit_for_review')
  expect(cmds).not.toContain('irl_post_review')
  expect(cmds).not.toContain('update_progress')
  expect(cmds).not.toContain('plugin_submit_and_grade')

  // Editing prompt invalidates preview verification until re-verified.
  await wrapper.get('[data-testid="irl-prompt-input"]').setValue('Upload a sketch AND load calculations.')
  await flushPromises()
  expect(wrapper.get('[data-testid="irl-preview-status"]').attributes('data-verified')).toBe('false')

  wrapper.unmount()
})
