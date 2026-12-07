import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { expect, it, vi } from 'vitest'
import guardian from '@/locales/en/guardian.json'
import SafetyInbox from './SafetyInbox.vue'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))

it('keeps opened words with the selected route when two receipts have the same id and arrive out of order', async () => {
  const items = ['family:A', 'family:B'].map(route => ({ route, id: '1', sender: route }))
  let finishFirst!: (value: string) => void
  invoke.mockResolvedValueOnce(items)
    .mockImplementationOnce(() => new Promise<string>(resolve => { finishFirst = resolve }))
    .mockResolvedValueOnce('second message')
  const inbox = mount(SafetyInbox, { global: { plugins: [
    createI18n({ legacy: false, locale: 'en', messages: { en: { guardian } } }),
  ] } })
  await flushPromises()
  const [first, second] = inbox.findAll('li')
  await first!.get('button').trigger('click')
  await second!.get('button').trigger('click')
  await flushPromises()
  finishFirst('first message')
  await flushPromises()
  expect(first!.find('p').exists()).toBe(false)
  expect(second!.get('p').text()).toBe('second message')
})
