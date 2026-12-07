import { flushPromises, mount } from '@vue/test-utils'
import { ref } from 'vue'
import { beforeEach, expect, it, vi } from 'vitest'
import Children from './Children.vue'
import { createI18n } from 'vue-i18n'
import guardian from '@/locales/en/guardian.json'
import common from '@/locales/en/common.json'

const children = ref([{ id: 'ada', peer_display_name: 'Ada', side: 'guardian', status:'active', peer_did: 'did:ada' },
  { id: 'jo', peer_display_name: 'Jo', side: 'guardian', status:'active', peer_did: 'did:jo' }])
const start = ref('notebooks')
const contrast = ref(false)
vi.mock('@/composables/useSettings', () => ({
  useSetting: (key: string) => key === 'guardian.start_screen'
    ? { ref: start, set: async (value: string) => { start.value = value } }
    : { ref: contrast, set: async (value: boolean) => { contrast.value = value } },
}))
vi.mock('vue-router', async importOriginal => ({
  ...await importOriginal<typeof import('vue-router')>(),
  useRoute: () => ({ query: {} }),
  useRouter: () => ({ push: vi.fn(), replace: vi.fn() }),
}))
vi.mock('@/composables/useGuardian', () => ({
  childAge: () => null,
  useGuardian: () => ({
    children, localNotebooks: async () => [], loaded: ref(true), refreshLinks: async () => children.value,
    getNotebook: async (id: string) => ({
      cover: { accent_color: 'teal', chart_pattern: id === 'ada' ? 'striped' : 'dotted' },
      highlight: id === 'ada' ? { item_kind: 'share_item', title:'Leaf sketch' } : { item_kind:'help_request', evidence_level:'help_request', title:'', summary:'Help with my graph' },
      last_received_at:'2026-05-02 12:30:00',
    }),
  }),
}))
const show = () => mount(Children, { global: {
  plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, common } } })],
  stubs: { AppModal: true, RouterLink: { template: '<a><slot /></a>' } },
} })
beforeEach(() => {
  start.value = 'notebooks'
  contrast.value = false
})
it('opens the notebooks or the guardian’s saved planner tab', async () => {
  for (const [setting, label] of [['notebooks', 'Notebooks'], ['planner', 'Week planner']] as const) {
    start.value = setting
    const page = show()
    await flushPromises()
    expect(page.get('[role="tab"][aria-selected="true"]').text()).toBe(label)
    page.unmount()
  }
})

it('leads with addressed help and keeps a dated shared item on each same-colour notebook', async () => {
  const page = show()
  await flushPromises()
  const cards = page.findAll('.notebook-card')
  expect(cards.map(card => card.text())).toEqual([expect.stringContaining('Jo'), expect.stringContaining('Ada')])
  expect(cards[0]?.text()).toContain('Help with my graph')
  expect(cards[1]?.text()).toContain('Leaf sketch')
  expect(cards[1]?.find('time').attributes('datetime')).toContain('2026-05-02')
  expect(cards.map(card => card.find('[data-pattern]').attributes('data-pattern'))).toEqual(['dotted','striped'])
  const toggle = page.get('label:has(input):last-child input')
  await toggle.setValue(true)
  expect(contrast.value).toBe(true)
  expect(cards.map(card => card.find('[data-accent]').attributes('data-accent'))).toEqual(['teal', 'teal'])
  expect(page.text()).not.toMatch(/missed work|sync now/i)
  await page.findAll('[role="tab"]')[1]!.trigger('click')
  expect(page.text()).toContain('Help with my graph')
  page.unmount()
})
