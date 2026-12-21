import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import onboarding from '@/locales/en/onboarding.json'
import skills from '@/locales/en/skills.json'
import common from '@/locales/en/common.json'
import KnownSkillsSection from './KnownSkillsSection.vue'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  confirm: vi.fn<(ids: string[], docType: string, hash?: string) => Promise<number>>(),
  extract: vi.fn(),
  pickFile: vi.fn(),
  readFile: vi.fn(),
  lock: [] as (() => void)[],
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/useSkillBootstrap', () => ({
  useSkillBootstrap: () => ({ pickFile: mocks.pickFile, readFile: mocks.readFile, extract: mocks.extract, confirm: mocks.confirm }),
}))
vi.mock('@/composables/useGoals', () => ({ useGoals: () => ({ goals: ref([]) }) }))
vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: (callback: () => void) => { mocks.lock.push(callback); return () => {} },
}))

const SKILLS = [
  { id: 'skill_python', name: 'Python', prerequisite_count: 0, dependent_count: 9 },
  { id: 'skill_logic', name: 'Logic', prerequisite_count: 0, dependent_count: 8 },
  { id: 'skill_sql', name: 'SQL', prerequisite_count: 0, dependent_count: 7 },
]
let held: string[] = []
const credential = (skillId: string) => ({ credentialSubject: { id: 'did:me', skillId } })

function render(young = false) {
  const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: { onboarding, skills, common } } })
  return mount(KnownSkillsSection, { props: { young }, global: { plugins: [i18n] } })
}

const chip = (wrapper: ReturnType<typeof render>, name: string) =>
  wrapper.findAll('button.ogs-chip').find((button) => button.text().includes(name))!

beforeEach(() => {
  held = ['skill_logic']
  mocks.lock.length = 0
  mocks.confirm.mockReset().mockImplementation(async (ids) => {
    held.push(...ids)
    return ids.length
  })
  mocks.invoke.mockReset().mockImplementation(async (cmd) => {
    if (cmd === 'get_local_did') return 'did:me'
    if (cmd === 'list_credentials') return held.map(credential)
    if (cmd === 'list_skills') return SKILLS
    return null
  })
})

describe('KnownSkillsSection', () => {
  it('shows held skills as held and never claims them again', async () => {
    const wrapper = render(true)
    await flushPromises()
    const logic = chip(wrapper, 'Logic')
    expect(logic.classes()).toContain('ogs-chip--held')
    expect(logic.attributes('disabled')).toBeDefined()
    expect(logic.attributes('aria-label')).toBe('Logic, already in your skills')

    await chip(wrapper, 'Python').trigger('click')
    await logic.trigger('click')
    const section = wrapper.vm as unknown as { skillCount: number; claim: () => Promise<number | null> }
    expect(section.skillCount).toBe(1)
    expect(await section.claim()).toBe(1)
    expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith(['skill_python'], 'self_declared')

    // The claimed skill now reads as held; a second save claims nothing.
    await flushPromises()
    expect(chip(wrapper, 'Python').classes()).toContain('ogs-chip--held')
    expect(section.skillCount).toBe(0)
    expect(await section.claim()).toBe(0)
    expect(mocks.confirm).toHaveBeenCalledOnce()
  })

  it('keeps the choice and reports the error when a claim fails', async () => {
    mocks.confirm.mockRejectedValueOnce(new Error('vault locked'))
    const wrapper = render(true)
    await flushPromises()
    await chip(wrapper, 'SQL').trigger('click')
    const section = wrapper.vm as unknown as { skillCount: number; claim: () => Promise<number | null> }
    expect(await section.claim()).toBeNull()
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toContain('vault locked')
    expect(section.skillCount).toBe(1)
  })

  it('claims a read document with its type and stored evidence, leaving held matches out', async () => {
    mocks.pickFile.mockResolvedValue('/docs/Asha resume.pdf')
    mocks.readFile.mockResolvedValue({ path: '/docs/Asha resume.pdf', hash: 'hash-1', size: 10, text: 'Work experience: Python, logic.' })
    mocks.extract.mockResolvedValue([
      { skill_id: 'skill_python', name: 'Python', matched: 'Python', score: 0.9 },
      { skill_id: 'skill_logic', name: 'Logic', matched: 'logic', score: 0.9 },
    ])
    const wrapper = render()
    await flushPromises()
    await wrapper.findAll('button').find((button) => button.text() === 'Choose file')!.trigger('click')
    await flushPromises()
    expect(wrapper.findAll('input[type="checkbox"]')).toHaveLength(1)
    expect(wrapper.get('[data-held-matches]').text()).toContain('Logic')
    const section = wrapper.vm as unknown as { claim: () => Promise<number | null> }
    expect(await section.claim()).toBe(1)
    expect(mocks.confirm).toHaveBeenCalledExactlyOnceWith(['skill_python'], 'resume', 'hash-1')
  })

  it('drops a late claim result after the profile locks', async () => {
    let release: (count: number) => void = () => {}
    mocks.confirm.mockImplementationOnce(() => new Promise((resolve) => { release = resolve }))
    const wrapper = render(true)
    await flushPromises()
    await chip(wrapper, 'Python').trigger('click')
    const section = wrapper.vm as unknown as { claiming: boolean; claim: () => Promise<number | null> }
    const pending = section.claim()
    for (const callback of mocks.lock) callback()
    release(1)
    expect(await pending).toBeNull()
    expect(section.claiming).toBe(false)
  })
})
