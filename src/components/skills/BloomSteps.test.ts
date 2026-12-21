import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import BloomSteps from './BloomSteps.vue'

const render = (props: InstanceType<typeof BloomSteps>['$props']) =>
  mount(BloomSteps, { props, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
const steps = (wrapper: ReturnType<typeof render>) => wrapper.findAll('i')

describe('BloomSteps', () => {
  it('fills earned levels, rings the current one and names it with a capital', () => {
    const wrapper = render({ earned: 2, aim: 4 })
    expect(steps(wrapper).map(step => step.classes('on'))).toEqual([true, true, true, false, false, false])
    expect(steps(wrapper).findIndex(step => step.classes('current'))).toBe(2)
    expect(wrapper.text()).toContain('Apply')
    expect(wrapper.text()).toContain('3/6')
    expect(wrapper.attributes('aria-label')).toBe('Bloom level Apply, step 3 of 6. This skill aims for Evaluate')
  })

  it('dashes the aim only while the learner is below it', () => {
    expect(steps(render({ earned: 1, aim: 3 })).findIndex(step => step.classes('aim'))).toBe(3)
    expect(steps(render({ earned: 3, aim: 3 })).some(step => step.classes('aim'))).toBe(false)
    expect(steps(render({ earned: 4, aim: 2 })).some(step => step.classes('aim'))).toBe(false)
  })

  it('says when nothing is earned yet and still shows the aim', () => {
    const wrapper = render({ earned: null, aim: 2 })
    expect(steps(wrapper).some(step => step.classes('on'))).toBe(false)
    expect(wrapper.text()).toContain('Not yet earned')
    expect(wrapper.text()).toContain('aim Apply')
  })

  it('keeps the small size to the level and step, without the aim text', () => {
    const wrapper = render({ earned: 0, aim: 5, size: 'sm' })
    expect(wrapper.text()).toContain('Remember')
    expect(wrapper.text()).not.toContain('aim')
    expect(steps(wrapper).findIndex(step => step.classes('aim'))).toBe(5)
  })

  it('marks a goal aim with the solid highlight style only when asked, at both sizes', () => {
    expect(render({ earned: 1, aim: 3 }).classes()).not.toContain('bloom-steps--aim-highlight')
    for (const size of ['sm', 'md'] as const) {
      const wrapper = render({ earned: 1, aim: 3, size, aimMarker: 'highlight' })
      expect(wrapper.classes()).toContain('bloom-steps--aim-highlight')
      expect(steps(wrapper).findIndex(step => step.classes('aim'))).toBe(3)
      expect(steps(wrapper).findIndex(step => step.classes('current'))).toBe(1)
      expect(steps(wrapper)[3]!.classes('on')).toBe(false)
    }
  })

  it('names a probed level as the panel probe, with the same steps', () => {
    const wrapper = render({ earned: 3, size: 'sm', probe: true })
    expect(steps(wrapper).map(step => step.classes('on'))).toEqual([true, true, true, true, false, false])
    expect(steps(wrapper).findIndex(step => step.classes('current'))).toBe(3)
    expect(wrapper.text()).toContain('Probes')
    expect(wrapper.text()).toContain('Analyze')
    expect(wrapper.attributes('aria-label')).toBe('The panel probes Analyze, step 4 of 6')
  })
})
