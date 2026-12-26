import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import { beforeEach, expect, it, vi } from 'vitest'
import ChildDetail from './ChildDetail.vue'
import NotebookShare from '@/components/guardian/NotebookShare.vue'
import type { OneTimeShareInput } from '@/types'
import learn from '@/locales/en/learn.json'
import guardian from '@/locales/en/guardian.json'
import common from '@/locales/en/common.json'

const { safetyInvoke, query, overrides } = vi.hoisted(() => ({
  overrides: { value: {} as Record<string, { default_tab: string }> },
  safetyInvoke: vi.fn(async (cmd: string, _args?: unknown) => cmd === 'safety_inbox' ? [] : false),
  query: { evidence: undefined as string | undefined, request: undefined as string | undefined },
}))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: safetyInvoke }) }))
const originalReceipt = {
  source_entity_id: 'original', evidence_level: 'shared_item', seen_at: null,
  id: 'share-one', link_id: 'link-one', title: 'Kitchen garden',
  item_kind: 'share_item', summary: '  leaf\n    stem',
  received_at: '2026-12-01 09:10:00',
  data: { item_kind: 'drawing', learner_words: 'I grew this.', help_style: null as string | null },
}
let receipt = structuredClone(originalReceipt)
beforeEach(() => { receipt = structuredClone(originalReceipt); query.evidence = undefined; query.request = undefined; overrides.value = {}; safetyInvoke.mockClear() })
vi.mock('@/utils/rolePreferences', async importOriginal => ({
  ...await importOriginal<typeof import('@/utils/rolePreferences')>(),
  useRolePreference: () => ({ value: ref(overrides.value), available: ref(true), saving: ref(false), update: vi.fn() }),
}))
vi.mock('@/composables/useLearnerNotebook', () => ({ useLearnerNotebook: () => ({ work: async () => [] }) }))
vi.mock('vue-router', () => ({ useRoute: () => ({ params: { linkId: 'link-one' }, query }) }))
vi.mock('@/composables/useGuardian', () => ({
  childAge: () => null,
  useGuardian: () => ({
    guardians: ref([{ id: 'link-one', status: 'active', peer_display_name: 'Fern' }]),
    previewOneTimeShare: async (input: OneTimeShareInput) => ({
      ...input, recipients: [{ link_id: 'link-one', display_name: 'Fern' }], excluded_recipients: [],
    }),
    sendOneTimeShare: async (input: OneTimeShareInput) => {
      receipt.title = input.title
      receipt.summary = input.summary
      receipt.data.learner_words = input.learner_words ?? ''
      receipt.data.help_style = input.help_style ?? null
    },
    links: ref([{ id: 'link-one', side: 'guardian', status: 'active', peer_display_name: 'Ada' }]),
    refreshLinks: async () => {}, listActivityItems: async () => [receipt], childActivity: async () => [],
    getNotebook: async () => ({
      cover: { cover_preset: 'garden', accent_color: 'teal', chart_pattern: 'striped', cover_story: 'Our seeds' },
      last_received_at: receipt.received_at,
      recommendation: { activity: 'review_together', evidence: receipt },
    }),
  }),
}))

function mountOptions() {
  return { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, common, learn } } })],
    stubs: { GuardianRequests: true, teleport: true },
  } }
}

it.each([
  ['drawing', '  leaf\n    stem'],
  ['note', Array(6).fill('■□□□□□').join('\n')],
])('preserves the text of a %s fallback and keeps the learner’s words separate', async (kind, summary) => {
  receipt.data.item_kind = kind
  receipt.summary = summary
  const page = mount(ChildDetail, mountOptions())
  await flushPromises()
  expect(page.text()).toContain('Ada')
  expect(page.text()).toContain('Our seeds')
  expect(page.text()).toContain(guardian.notebook.askReview)
  const open = page.findAll('button').find(button => button.text() === guardian.notebook.evidence)
  expect(open).toBeDefined()
  await open!.trigger('click')
  const dialog = page.get('[role="dialog"]')
  expect(dialog.text()).toContain('Ada')
  expect(dialog.get('[data-pattern]').attributes('data-pattern')).toBe('striped')
  expect(dialog.text()).toContain('Kitchen garden')
  expect(dialog.find('[role="img"][aria-label="Kitchen garden"]').exists()).toBe(false)
  expect(dialog.element.textContent).toContain(receipt.summary)
  expect(dialog.get('blockquote').text()).toBe('I grew this.')
  page.unmount()
})

it('shows the learner’s reviewed drawing in the guardian evidence dialog with the same 36 cells', async () => {
  const learner = mount(NotebookShare, mountOptions())
  await flushPromises()
  await learner.get('[data-source]').setValue('drawing')
  await learner.get('input[value="link-one"]').setValue(true)
  await learner.get('input:not([type])').setValue('Seed leaves')
  await learner.get('textarea').setValue('The first shoots.')
  await learner.get('select:not([data-source])').setValue('let_me_try_first')
  const cells = learner.findAll('button[aria-pressed]')
  for (const index of [0, 13, 35]) await cells[index]!.trigger('click')
  await learner.get('[data-preview]').trigger('click')
  await flushPromises()
  expect(learner.get('[data-reviewed]').text()).toContain('Let me try first')
  const preview = learner.get('[data-reviewed] [role="img"][aria-label="Seed leaves"]')
  const reviewed = preview.findAll('span').map(cell => cell.classes().includes('bg-foreground'))
  expect(reviewed).toEqual(Array.from({ length: 36 }, (_, index) => [0, 13, 35].includes(index)))
  await learner.get('[data-send]').trigger('click')
  await flushPromises()
  learner.unmount()

  const adult = mount(ChildDetail, mountOptions())
  await flushPromises()
  await adult.findAll('button').find(button => button.text() === guardian.notebook.evidence)!.trigger('click')
  const dialog = adult.get('[role="dialog"]')
  const drawing = dialog.get('[role="img"][aria-label="Seed leaves"]')
  expect(dialog.text()).toContain('Let me try first')
  expect(drawing.findAll('span').map(cell => cell.classes().includes('bg-foreground'))).toEqual(reviewed)
  expect(dialog.get('blockquote').text()).toBe('The first shoots.')
  adult.unmount()
})


it('acknowledges only the help request opened from the addressed notebook or planner', async () => {
  receipt.item_kind = receipt.evidence_level = 'help_request'
  receipt.source_entity_id = 'request-one'
  receipt.title = ''
  receipt.summary = 'Can we talk?'
  const page = mount(ChildDetail, mountOptions())
  await flushPromises()
  expect(safetyInvoke.mock.calls.filter(([cmd]) => cmd === 'safety_read')).toEqual([])
  page.unmount()

  query.evidence = receipt.id
  const detail = mount(ChildDetail, mountOptions())
  await flushPromises()
  expect(detail.get('[role="dialog"]').text()).toContain('Can we talk?')
  expect(safetyInvoke.mock.calls.filter(([cmd]) => cmd === 'safety_read')).toEqual([
    ['safety_read', { route: 'family:link-one', id: 'request-one' }],
  ])
  detail.unmount()
})

it('opens the actual stored score and graded counts from this recipient’s evidence', async () => {
  receipt.item_kind = 'assessment_outcome'
  receipt.evidence_level = 'evidence'
  receipt.summary = 'Audience preview'
  Object.assign(receipt.data, { score: 0.5, full_credit_items: 1, graded_items: 2 })
  const page = mount(ChildDetail, mountOptions())
  await flushPromises()
  await page.findAll('button').find(b => b.text() === guardian.notebook.evidence)!.trigger('click')
  const dialog = page.get('[role="dialog"]')
  expect(dialog.text()).toContain('Score: 50%')
  expect(dialog.text()).toContain('Full credit on 1 of 2 graded items.')
  expect(dialog.text()).not.toContain('Audience preview')
  page.unmount()
})

it('opens the tab with the request it was sent to, and keeps the saved default tab', async () => {
  overrides.value = { 'link-one': { default_tab: 'courses' } }
  const usual = mount(ChildDetail, mountOptions())
  await flushPromises()
  expect(usual.get('[role="tab"][aria-selected="true"]').attributes('data-tab')).toBe('courses')
  expect(usual.find('guardian-requests-stub').exists()).toBe(false)
  usual.unmount()

  query.request = 'request-one'
  const sent = mount(ChildDetail, mountOptions())
  await flushPromises()
  expect(sent.get('[role="tab"][aria-selected="true"]').attributes('data-tab')).toBe('overview')
  expect(sent.get('guardian-requests-stub').attributes('focusrequest')).toBe('request-one')
  expect((sent.get('[data-testid="child-default-tab-select"]').element as HTMLSelectElement).value).toBe('courses')
  sent.unmount()
})
