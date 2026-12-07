import { mount, flushPromises } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import NotebookShare from './NotebookShare.vue'

const api = vi.hoisted(() => ({ preview: vi.fn(), send: vi.fn(), work: vi.fn() }))
vi.mock('@/composables/useLearnerNotebook', () => ({ useLearnerNotebook: () => ({ work: api.work }) }))
vi.mock('@/composables/useGuardian', () => ({ useGuardian: () => ({
  guardians: ref(['Fern','Reed'].map(id => ({ id, status: 'active', peer_display_name: id }))),
  refreshLinks: vi.fn(), previewOneTimeShare: api.preview, sendOneTimeShare: api.send,
}) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (s: string) => s }) }))

beforeEach(() => {
  vi.clearAllMocks()
  api.preview.mockImplementation(async input => ({ ...input, recipients: input.recipient_link_ids.map((link_id: string) => ({ link_id, display_name: link_id })), excluded_recipients: [] }))
  api.send.mockResolvedValue([])
})

it('previews and sends exactly one stored note to the chosen adult', async () => {
  api.work.mockResolvedValue([{ id: 'n1', kind: 'note', title: 'Leaf', body: 'A curled fern', score: null }])

  const wrapper = mount(NotebookShare, { global: { mocks: { $t: (s: string) => s } } })
  await flushPromises()
  await wrapper.get('select[data-source]').setValue('note:n1')
  await wrapper.get('input[value="Fern"]').setValue(true)
  await wrapper.get('[data-preview]').trigger('click')
  await flushPromises()
  expect(wrapper.get('[data-reviewed]').text()).toContain('A curled fern')
  expect(wrapper.get('[data-reviewed]').text()).not.toContain('Reed')
  expect(api.send).not.toHaveBeenCalled()
  await wrapper.get('[data-send]').trigger('click')
  await flushPromises()
  expect(api.send).toHaveBeenCalledWith({ item_kind: 'note', source_id: 'n1', title: 'Leaf', summary: 'A curled fern',
    recipient_link_ids: ['Fern'], learner_words: null, help_style: null })
})

it('keeps a drawing local until the named preview is confirmed, and bounds its title', async () => {
  api.preview.mockClear()
  api.send.mockClear()
  api.work.mockResolvedValue([])
  const wrapper = mount(NotebookShare, { global: { mocks: { $t: (s: string) => s } } })
  await flushPromises()
  await wrapper.get('[data-source]').setValue('drawing')
  await wrapper.get('input[value="Reed"]').setValue(true)
  const title = wrapper.get('input:not([type])')
  await title.setValue('Fern frond')
  expect(wrapper.get('[data-preview]').attributes('disabled')).toBeDefined()
  const cells = wrapper.findAll('button[aria-pressed]')
  expect(cells).toHaveLength(36)
  await cells[0]!.trigger('click')
  await title.setValue('葉'.repeat(90))
  expect(wrapper.get('[data-preview]').attributes('disabled')).toBeDefined()
  await title.setValue('Fern frond')
  await wrapper.get('[data-preview]').trigger('click')
  await flushPromises()
  expect(api.preview).toHaveBeenCalledWith(expect.objectContaining({
    item_kind: 'drawing', recipient_link_ids: ['Reed'], title: 'Fern frond',
    summary: ['■□□□□□', ...Array(5).fill('□□□□□□')].join('\n'),
  }))
  expect(wrapper.get('[data-reviewed] [role="img"]').attributes('aria-label')).toBe('Fern frond')
  expect(api.send).not.toHaveBeenCalled()
  await wrapper.findAll('button').find(b => b.text() === 'common.actions.cancel')!.trigger('click')
  expect(wrapper.find('[data-send]').exists()).toBe(false)
})

it('leaves the named lesson response unsent on cancel and sends only after a fresh preview', async () => {
  api.work.mockResolvedValue([{ id: 'plant', kind: 'lesson', title: 'Ferns', body: null, score: null }])
  const wrapper = mount(NotebookShare, { props: { lessonId: 'plant' }, global: { mocks: { $t: (s: string) => s } } })
  await flushPromises()
  expect((wrapper.get('[data-source]').element as HTMLSelectElement).value).toBe('lesson:plant')
  await wrapper.get('input[value="come_back_later"]').setValue(true)
  await wrapper.get('input[value="Fern"]').setValue(true)
  await wrapper.get('textarea').setValue('Tomorrow')
  await wrapper.get('[data-preview]').trigger('click')
  await flushPromises()
  await wrapper.findAll('button').find(b => b.text() === 'common.actions.cancel')!.trigger('click')
  await wrapper.get('input[value="ask_for_help"]').setValue(true)
  await wrapper.get('input[value="Fern"]').setValue(false)
  await wrapper.get('input[value="Reed"]').setValue(true)
  await wrapper.get('textarea').setValue('Help with the stem')
  expect(api.send).not.toHaveBeenCalled()
  expect(wrapper.find('[data-send]').exists()).toBe(false)
  await wrapper.get('[data-preview]').trigger('click')
  await flushPromises()
  expect(wrapper.get('[data-reviewed]').text()).toContain('Help with the stem')
  await wrapper.get('[data-send]').trigger('click')
  await flushPromises()
  expect(api.send).toHaveBeenCalledExactlyOnceWith({
    recipient_link_ids: ['Reed'], item_kind: 'activity_response', source_id: 'plant',
    title: 'Ferns', summary: 'learn.notebook.ask_for_help', learner_words: 'Help with the stem', help_style: null,
  })
})
