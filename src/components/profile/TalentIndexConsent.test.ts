import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import TalentIndexConsent from './TalentIndexConsent.vue'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), setSetting: vi.fn(), sync: 'false' }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/composables/useSettings', () => {
  const value = ref('false')
  return {
    useSettings: () => {
      value.value = mocks.sync
      return {
        byKey: computed(() => new Map([['talent_index.sync', { key: 'talent_index.sync', current_value: value.value }]])),
        initialize: async () => {},
        setSetting: async (key: string, next: string) => {
          await mocks.setSetting(key, next)
          value.value = next
        },
      }
    },
  }
})

function preview(consented: string[]) {
  return {
    candidates: [{ skillId: 'skill_big_o', name: 'Big-O Analysis', level: 5, issuerClusters: 0, bloomLevel: 0, consented: consented.length > 0 }],
    consent: { skills: consented, displayName: false, bio: false },
    record: null,
  }
}

function arm(consented: string[], publish: () => unknown = () => null) {
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'get_talent_index_preview') return preview(consented)
    if (command === 'publish_listing') return publish()
    throw new Error(command)
  })
}

const publishButton = (wrapper: ReturnType<typeof mount>) =>
  wrapper.findAll('button').find((b) => b.text() === 'organisations.listing.publishNow')!

beforeEach(() => {
  mocks.invoke.mockReset()
  mocks.setSetting.mockReset()
  mocks.sync = 'false'
})

describe('TalentIndexConsent publishing', () => {
  it('cannot publish until a skill has been saved', async () => {
    arm([])
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    expect(publishButton(wrapper).attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain('organisations.listing.nothingToPublish')
  })

  it('publishes now to the built-in Cloud, with no address to choose', async () => {
    arm(['skill_big_o'])
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    await publishButton(wrapper).trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('publish_listing')
    expect(wrapper.text()).toContain('organisations.listing.published')
  })

  it('shows why publishing failed', async () => {
    arm(['skill_big_o'], () => { throw new Error('no Alexandria Cloud is set') })
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    await publishButton(wrapper).trigger('click'); await flushPromises()
    expect(wrapper.find('[data-testid=talent-index-publish] [role=alert]').text()).toBe('organisations.listing.publishFailed')
  })

  it('keeps the listing up to date through the talent_index.sync setting', async () => {
    arm(['skill_big_o'])
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    const toggle = wrapper.find('[data-testid=talent-index-publish] [role=switch]')
    expect(toggle.attributes('aria-checked')).toBe('false')
    await toggle.trigger('click'); await flushPromises()
    expect(mocks.setSetting).toHaveBeenCalledWith('talent_index.sync', 'true')
    expect(wrapper.find('[data-testid=talent-index-publish] [role=switch]').attributes('aria-checked')).toBe('true')
  })

  it('shows the switch on when the setting already is', async () => {
    mocks.sync = 'true'
    arm(['skill_big_o'])
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    expect(wrapper.find('[data-testid=talent-index-publish] [role=switch]').attributes('aria-checked')).toBe('true')
  })
})

describe('TalentIndexConsent loading', () => {
  it('builds the skill summaries once when none exist, then lists the skills', async () => {
    let built = false
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'get_talent_index_preview') return built ? preview([]) : { ...preview([]), candidates: [] }
      if (command === 'recompute_all') { built = true; return 1 }
      throw new Error(command)
    })
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('recompute_all')
    expect(wrapper.text()).toContain('Big-O Analysis')
    expect(wrapper.text()).not.toContain('profile.talentIndex.noSkills')
  })

  it('says the skills could not be read instead of claiming there are none, and retries', async () => {
    let failing = true
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'get_talent_index_preview') {
        if (failing) throw new Error('database is locked')
        return preview([])
      }
      throw new Error(command)
    })
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    expect(wrapper.find('[role=alert]').text()).toContain('profile.talentIndex.loadFailed')
    expect(wrapper.text()).not.toContain('profile.talentIndex.noSkills')
    failing = false
    await wrapper.findAll('button').find((b) => b.text() === 'common.actions.retry')!.trigger('click'); await flushPromises()
    expect(wrapper.text()).toContain('Big-O Analysis')
  })
})
