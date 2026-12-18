import { afterEach, describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import CoverPicker from '../CoverPicker.vue'
import en from '@/locales/en'
import { COVER_MOTIFS, COVER_PALETTE_IDS, generateCourseCover, shuffleCover, type CourseCoverOptions } from '@/utils/courseCover'

const START: CourseCoverOptions = { seed: 3, palette: 'blue', motif: 'tiles-lock', play: false }
const mounted: ReturnType<typeof mount>[] = []

function render(props: Partial<{ initial: CourseCoverOptions, hasCover: boolean, saving: boolean }> = {}) {
  const wrapper = mount(CoverPicker, {
    props: { initial: START, ...props },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  mounted.push(wrapper)
  return wrapper
}

const previewBackground = (wrapper: ReturnType<typeof render>) =>
  wrapper.get('[data-cover-preview] rect').attributes('fill')

afterEach(() => { for (const wrapper of mounted.splice(0)) wrapper.unmount() })

describe('CoverPicker', () => {
  it('previews the starting cover and offers every picture and colour as a labelled radio', () => {
    const wrapper = render()
    const preview = wrapper.get('[data-cover-preview]')
    expect(preview.attributes('role')).toBe('img')
    expect(preview.attributes('aria-label')).toBe('Cover preview: Padlock on tiles, Blue')
    expect(preview.findAll('rect').length).toBeGreaterThan(25)
    expect(previewBackground(wrapper)).toBe('#284b76')
    expect(wrapper.findAll('[data-cover-motif] input[type="radio"]')).toHaveLength(COVER_MOTIFS.length)
    expect(wrapper.findAll('[data-cover-palette] input[type="radio"]')).toHaveLength(COVER_PALETTE_IDS.length)
    expect(wrapper.get('[data-cover-motif="tiles-lock"] input').element).toHaveProperty('checked', true)
    expect(wrapper.get('[data-cover-motif="bars"]').text()).toBe('Bar chart')
    expect(wrapper.find('[data-cover-remove]').exists()).toBe(false)
  })

  it('changes colour and picture at once, and uses exactly what is shown', async () => {
    const wrapper = render()
    await wrapper.get('[data-cover-palette="ember"] input').setValue(true)
    await wrapper.get('[data-cover-motif="bars"] input').setValue(true)
    await wrapper.get('[data-cover-play]').setValue(true)
    expect(previewBackground(wrapper)).toBe('#6d432f')
    expect(wrapper.get('[data-cover-preview]').attributes('aria-label')).toBe('Cover preview: Bar chart, Ember')
    // Every motif thumbnail follows the chosen colour.
    expect(wrapper.get('[data-cover-motif="tree"] rect').attributes('fill')).toBe('#6d432f')
    await wrapper.get('[data-cover-use]').trigger('click')
    const chosen = wrapper.emitted('use')?.[0]?.[0] as CourseCoverOptions
    expect(chosen).toEqual({ seed: 3, palette: 'ember', motif: 'bars', play: true })
    const shown = wrapper.get('[data-cover-preview]').element.innerHTML
    const rendered = document.createElement('div')
    rendered.innerHTML = generateCourseCover(chosen)
    expect(shown).toBe(rendered.innerHTML)
  })

  it('shuffles deterministically to a different picture in the same colour', async () => {
    const wrapper = render()
    await wrapper.get('[data-cover-shuffle]').trigger('click')
    await wrapper.get('[data-cover-use]').trigger('click')
    expect(wrapper.emitted('use')?.[0]?.[0]).toEqual(shuffleCover(START))
    expect(previewBackground(wrapper)).toBe('#284b76')
  })

  it('offers removal only for an existing cover, and cancels without choosing', async () => {
    const wrapper = render({ hasCover: true })
    await wrapper.get('[data-cover-remove]').trigger('click')
    expect(wrapper.emitted('remove')).toHaveLength(1)
    const cancel = wrapper.findAll('button').find(button => button.text() === 'Cancel')!
    await cancel.trigger('click')
    expect(wrapper.emitted('cancel')).toHaveLength(1)
    expect(wrapper.emitted('use')).toBeUndefined()
  })

  it('holds the buttons while saving', () => {
    const wrapper = render({ hasCover: true, saving: true })
    expect(wrapper.get('[data-cover-use]').attributes('aria-busy')).toBe('true')
    expect(wrapper.get('[data-cover-remove]').attributes('disabled')).toBeDefined()
  })
})
