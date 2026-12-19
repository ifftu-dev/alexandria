import { mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick, ref } from 'vue'
import SentinelIntro from './SentinelIntro.vue'

const stored = ref<unknown>(null)
const set = vi.fn(async (value: unknown) => { stored.value = value })
vi.mock('@/composables/useSettings', () => ({ useSetting: () => ({ ref: stored, set }) }))

const mountIntro = () => mount(SentinelIntro, { global: { mocks: { $t: (key: string) => key } } })

beforeEach(() => {
  stored.value = null
  set.mockClear()
})

describe('SentinelIntro', () => {
  it('waits for settings, shows once, and records the dismissal next to the tours', async () => {
    const wrapper = mountIntro()
    expect(wrapper.find('[data-testid="sentinel-intro"]').exists()).toBe(false)
    stored.value = ['learner']
    await nextTick()
    expect(wrapper.text()).toContain('common.tour.sentinel.title')
    await wrapper.get('[data-testid="sentinel-intro-dismiss"]').trigger('click')
    expect(set).toHaveBeenCalledWith(['learner', 'sentinel'])
    await nextTick()
    expect(wrapper.find('[data-testid="sentinel-intro"]').exists()).toBe(false)
  })

  it('stays hidden once seen', () => {
    stored.value = ['sentinel']
    expect(mountIntro().find('[data-testid="sentinel-intro"]').exists()).toBe(false)
  })
})
