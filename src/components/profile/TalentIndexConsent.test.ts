import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import TalentIndexConsent from './TalentIndexConsent.vue'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), setSetting: vi.fn(), sync: 'false', enabled: 'true', cloud: 'https://example.test' as string | null, push: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/composables/useSettings', () => {
  const value = ref('false')
  return {
    useSettings: () => {
      value.value = mocks.sync
      return {
        ready: ref(true),
        byKey: computed(() => new Map([['organisations.enabled', { key: 'organisations.enabled', current_value: mocks.enabled }], ['talent_index.sync', { key: 'talent_index.sync', current_value: value.value }]])),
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
    record: consented.length ? { skills: consented } : null,
  }
}

function arm(consented: string[], publish: () => unknown = () => null) {
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'org_cloud') return mocks.cloud
    if (command === 'get_talent_index_preview') return preview(consented)
    if (command === 'set_talent_index_consent') return preview(['skill_big_o'])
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
  mocks.enabled = 'true'
  mocks.cloud = 'https://example.test'
  mocks.push.mockReset()
})

describe('TalentIndexConsent publishing', () => {
  it('separates disabled organisation consent from a missing directory', async () => {
    mocks.enabled = 'false'
    arm(['skill_big_o'])
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    expect(wrapper.text()).toContain('organisations.settings.off')
    expect(mocks.invoke).not.toHaveBeenCalledWith('org_cloud')
    expect(publishButton(wrapper)).toBeUndefined()
    await wrapper.get('[data-testid=listing-availability] button').trigger('click')
    expect(mocks.push).toHaveBeenCalledWith('/settings/organisations')
  })

  it('saves locally without Cloud and lets a user turn existing sync off', async () => {
    mocks.cloud = null
    mocks.sync = 'true'
    arm([])
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    expect(wrapper.text()).toContain('organisations.settings.noCloud')
    expect(publishButton(wrapper)).toBeUndefined()
    await wrapper.get('input').setValue(true)
    await wrapper.findAll('button').find(b => b.text() === 'profile.talentIndex.save')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('profile.talentIndex.saved')
    expect(wrapper.get('pre').text()).toContain('skill_big_o')
    await wrapper.get('[role=switch]').trigger('click')
    expect(mocks.setSetting).toHaveBeenCalledWith('talent_index.sync', 'false')
    expect(mocks.invoke).not.toHaveBeenCalledWith('publish_listing')
  })

  it('never offers stale consent after a skill or identity change', async () => {
    arm(['skill_big_o'])
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    for (const input of wrapper.findAll('input')) {
      const original = input.element.checked
      await input.setValue(!original)
      expect(wrapper.find('pre').exists()).toBe(false)
      expect(publishButton(wrapper).attributes('disabled')).toBeDefined()
      expect(wrapper.get('[role=switch]').attributes('disabled')).toBeDefined()
      await input.setValue(original)
      expect(publishButton(wrapper).attributes('disabled')).toBeUndefined()
    }
  })

  it('retries a failed local availability check without publishing', async () => {
    arm(['skill_big_o'])
    mocks.invoke.mockRejectedValueOnce(new Error('unavailable'))
    const wrapper = mount(TalentIndexConsent); await flushPromises()
    expect(wrapper.text()).toContain('profile.talentIndex.checkFailed')
    await wrapper.get('[data-testid=listing-availability] button').trigger('click')
    await flushPromises()
    expect(publishButton(wrapper).attributes('disabled')).toBeUndefined()
    expect(mocks.invoke).not.toHaveBeenCalledWith('publish_listing')
  })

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
