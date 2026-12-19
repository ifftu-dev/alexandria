import { mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import { buildSkillAtlas } from '@/utils/skillAtlas'
import { webGraphFromAtlas, webLayout } from '@/utils/webGeometry'
import type { SkillInfo, VerifiableCredential } from '@/types'
import type { AtlasViewState } from '@/composables/useSkillAtlas'
import type { SkillGraphView } from '@/composables/useSkillGraphView'
import SkillAtlasExplorer from './SkillAtlasExplorer.vue'

const skill = (id: string, name: string, field: string | null, overrides: Partial<SkillInfo> = {}): SkillInfo => ({
  id, name, description: `${name} description`, subject_id: 'subject', subject_name: 'Subject',
  subject_field_id: field, subject_field_name: field, bloom_level: 'create',
  prerequisite_count: 0, dependent_count: 0, created_at: null, ...overrides,
})
const credential = (skillId: string, level: unknown): VerifiableCredential => ({
  '@context': [], type: [], issuer: 'did:issuer', validFrom: '',
  credentialSubject: { id: 'did:me', skillId, level },
  proof: [{ type: '', cryptosuite: '', created: '', verificationMethod: '', proofPurpose: '', proofValue: '' }],
})
const model = buildSkillAtlas({
  skills: [skill('a', 'Algebra', 'Mathematics'), skill('b', 'Bridges', 'Engineering', { prerequisite_count: 2 }), skill('c', 'Craft', null)],
  edges: [
    { skill_id: 'b', skill_name: 'Bridges', skill_bloom: 'create', prerequisite_id: 'a', prerequisite_name: 'Algebra', prerequisite_bloom: 'create' },
    { skill_id: 'b', skill_name: 'Bridges', skill_bloom: 'create', prerequisite_id: 'missing', prerequisite_name: 'Unloaded foundation', prerequisite_bloom: 'apply' },
  ],
  activeCredentials: [credential('a', 3), credential('c', 'invalid')], subjectDid: 'did:me',
})
const initialView = (): AtlasViewState => ({ selectedSkillId: null, focusedFieldId: null, unassignedFocused: false, query: '', bloomEmphasis: null, neighborhood: 'none', neighborhoodDepth: 1, camera: null, inspectorCollapsed: false, webCamera: null, webNames: false, webArrows: false, webRelated: true, webNarrowed: false })
const BRIDGES = 'Bridges, not yet earned, Ready, learning-outcome Bloom level 6 Create'
const ALGEBRA = 'Algebra, earned, Bloom level 4 Analyze'
const CRAFT = 'Craft, earned, earned level unavailable'
const mounted: VueWrapper[] = []
// Detailed unless a test asks otherwise: most tests exercise the Detailed map. `null` leaves the prop unset.
function setup(view = initialView(), reducedMotion = false, feedback: { revision: number; earnedIds: string[]; improvedIds: string[] } | null = null, attachTo?: HTMLElement, viewMode: SkillGraphView | null = 'detailed') {
  const wrapper = mount(SkillAtlasExplorer, {
    attachTo,
    props: { model, view, reducedMotion, feedback, ...(viewMode === null ? {} : { viewMode }),
      'onUpdate:view': (next: AtlasViewState) => { void wrapper.setProps({ view: next }) },
      'onUpdate:viewMode': (next: SkillGraphView) => { void wrapper.setProps({ viewMode: next }) } },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  mounted.push(wrapper)
  return wrapper
}
function button(wrapper: VueWrapper, name: string) {
  const found = wrapper.findAll('button').find(item => (item.attributes('aria-label') ?? item.text()) === name)
  if (!found) throw new Error(`Missing button: ${name}`)
  return found
}
afterEach(() => { mounted.splice(0).forEach(w => w.unmount()); vi.useRealTimers(); vi.unstubAllGlobals() })
const simple = (view = initialView(), reducedMotion = true) => setup(view, reducedMotion, null, undefined, 'simple')
const mapNames = (wrapper: VueWrapper) => wrapper.findAll('.map-node').map(item => item.attributes('aria-label'))
const pressed = (wrapper: VueWrapper, name: string) => button(wrapper, name).attributes('aria-pressed')

describe('Simple and Detailed views', () => {
  it('opens in the Simple view by default: every skill a dot named as in Detailed, with two views to choose from', () => {
    const wrapper = setup(initialView(), true, null, undefined, null)
    expect(pressed(wrapper, 'Simple')).toBe('true')
    expect(pressed(wrapper, 'Detailed')).toBe('false')
    // Simple and Detailed in that order, each with its glyph.
    const views = wrapper.get('[role="toolbar"][aria-label="Graph view"]').findAll('button')
    expect(views.map(item => item.text())).toEqual(['Simple', 'Detailed'])
    expect(views.every(item => item.find('svg[aria-hidden="true"]').exists())).toBe(true)
    expect([...mapNames(wrapper)].sort()).toEqual([ALGEBRA, BRIDGES, CRAFT].sort())
    expect(wrapper.findAll('.map-node .web-dot')).toHaveLength(3)
    expect(wrapper.find('.node-evidence').exists()).toBe(false)
  })

  it('emits the view from the switch, follows the prop, and keeps node count and names across a round trip', async () => {
    const focused = { ...initialView(), focusedFieldId: 'Engineering', camera: { x: 400, y: 300, zoom: 1.2 } }
    const wrapper = simple(focused)
    const before = [...mapNames(wrapper)].sort()
    await button(wrapper, 'Simple').trigger('click')
    expect(wrapper.emitted('update:viewMode')).toBeUndefined()
    await button(wrapper, 'Detailed').trigger('click')
    expect(wrapper.emitted('update:viewMode')).toEqual([['detailed']])
    expect(pressed(wrapper, 'Detailed')).toBe('true')
    expect(wrapper.find('.web-dot').exists()).toBe(false)
    await wrapper.setProps({ viewMode: 'simple' })
    expect(pressed(wrapper, 'Simple')).toBe('true')
    expect([...mapNames(wrapper)].sort()).toEqual(before)
    expect(before).toHaveLength(3)
    expect(wrapper.props('view')).toEqual(focused)
  })

  it('takes a view change made elsewhere at once and in silence, saving travel and the announcement for its own switch', async () => {
    vi.useFakeTimers()
    // Another surface switched, or the remembered view arrived after mounting.
    const wrapper = simple({ ...initialView(), focusedFieldId: 'Engineering', camera: { x: 400, y: 300, zoom: 1 } }, false)
    await wrapper.setProps({ viewMode: 'detailed' })
    expect(wrapper.get('.atlas-map').classes()).not.toContain('is-switching')
    expect(wrapper.get('.atlas-feedback[role="status"]').text()).toBe('')
    await button(wrapper, 'Simple').trigger('click')
    expect(wrapper.get('.atlas-map').classes()).toContain('is-switching')
    expect(wrapper.get('.atlas-feedback[role="status"]').text()).toBe('Showing the Simple view')
  })

  it('hides the edges while nodes travel on a switch, and switches synchronously under reduced motion', async () => {
    vi.useFakeTimers()
    const focused = { ...initialView(), focusedFieldId: 'Engineering', camera: { x: 400, y: 300, zoom: 1 } }
    const full = simple(focused, false)
    await button(full, 'Detailed').trigger('click')
    expect(full.get('.atlas-map').classes()).toContain('is-switching')
    await vi.advanceTimersByTimeAsync(250)
    expect(full.get('.atlas-map').classes()).not.toContain('is-switching')
    full.unmount()
    const reduced = simple(focused, true)
    // jsdom queues a toggle event for the open list; the switch must add nothing.
    const pending = vi.getTimerCount()
    await button(reduced, 'Detailed').trigger('click')
    expect(reduced.get('.atlas-map').classes()).not.toContain('is-switching')
    expect(reduced.findAll('.map-node .node-evidence').length).toBeGreaterThan(0)
    // Leaving Simple may drop its own pending timer; the switch adds none.
    expect(vi.getTimerCount()).toBeLessThanOrEqual(pending)
  })

  it('fades the edges as drawn before a switch out while the nodes travel, in both directions', async () => {
    vi.useFakeTimers()
    const wrapper = setup({ ...initialView(), focusedFieldId: 'Engineering', camera: { x: 400, y: 300, zoom: 1 } }, false)
    const leaving = () => wrapper.findAll('.atlas-map .atlas-canvas-leaving')
    const before = wrapper.get('.atlas-canvas .map-edge:not(.map-edge-active)').attributes('d')
    expect(leaving()).toHaveLength(0)
    await button(wrapper, 'Simple').trigger('click')
    // The old curves stay where they were, out of reach of pointers and assistive technology.
    expect(leaving()).toHaveLength(1)
    expect(leaving()[0]!.attributes('aria-hidden')).toBe('true')
    expect(leaving()[0]!.get('.map-edge:not(.map-edge-active)').attributes('d')).toBe(before)
    expect(wrapper.find('.atlas-canvas:not(.atlas-canvas-leaving) .map-edge').exists()).toBe(false)
    await vi.advanceTimersByTimeAsync(1000)
    expect(leaving()).toHaveLength(0)
    expect(wrapper.get('.atlas-map').classes()).not.toContain('is-switching')
    await button(wrapper, 'Detailed').trigger('click')
    expect(leaving()).toHaveLength(1)
    expect(leaving()[0]!.find('.map-edge').exists()).toBe(false)
    await vi.advanceTimersByTimeAsync(1000)
    expect(leaving()).toHaveLength(0)
    expect(wrapper.get('.atlas-canvas .map-edge:not(.map-edge-active)').attributes('d')).toBe(before)
  })

  it('highlights new evidence on Simple dots and announces a switch in the status region', async () => {
    const wrapper = simple()
    await wrapper.setProps({ feedback: { revision: 2, earnedIds: ['b'], improvedIds: [] } })
    expect(button(wrapper, BRIDGES).classes()).toContain('is-updated')
    expect(wrapper.get('[role="status"]').text()).toContain('New evidence highlighted: Bridges')
    await wrapper.setProps({ feedback: null })
    const status = () => wrapper.get('.atlas-feedback[role="status"]').text()
    await button(wrapper, 'Detailed').trigger('click')
    expect(status()).toBe('Showing the Detailed view')
    await button(wrapper, 'Simple').trigger('click')
    expect(status()).toBe('Showing the Simple view')
  })
})

describe('personal atlas explorer public interactions', () => {
  it('selects a Ready skill despite unmet prerequisites and only opens or learns on explicit action', async () => {
    const wrapper = setup()
    await button(wrapper, BRIDGES).trigger('click')
    expect(wrapper.get('[aria-label="Skill inspector"]').text()).toContain('Bridges')
    expect(wrapper.text()).toContain('Unloaded foundation')
    expect(wrapper.emitted('open-skill')).toBeUndefined()
    await button(wrapper, 'Open skill').trigger('click')
    await button(wrapper, 'Find learning opportunities').trigger('click')
    expect(wrapper.emitted('open-skill')).toEqual([['b']])
    expect(wrapper.emitted('learn-skill')).toEqual([['b']])
  })
  it('shows credential Bloom separately from intrinsic Bloom, preserves malformed earned status, and offers further learning', async () => {
    const wrapper = setup()
    await button(wrapper, ALGEBRA).trigger('click')
    const inspector = wrapper.get('[aria-label="Skill inspector"]')
    const level = inspector.get('.inspector-bloom [data-bloom-steps]')
    expect(level.attributes('aria-label')).toContain('Analyze, step 4 of 6')
    expect(level.attributes('aria-label')).toContain('This skill aims for Create')
    expect(inspector.text()).toContain('Earned')
    await button(wrapper, 'Find learning opportunities').trigger('click')
    expect(wrapper.emitted('learn-skill')).toEqual([['a']])
    await button(wrapper, CRAFT).trigger('click')
    expect(inspector.text()).toContain('Earned level unavailable')
    expect(inspector.text()).not.toContain('Remember')
    expect(inspector.text()).toContain('Unassigned')
  })

  it('names every skill by earned state and Bloom level in previews, the list and the map, with a decorative checkmark', async () => {
    const wrapper = setup()
    const names = (selector: string) => wrapper.findAll(selector).map(item => item.attributes('aria-label'))
    expect(names('.field-earned')).toEqual(expect.arrayContaining([ALGEBRA, CRAFT]))
    expect(names('.atlas-list li button')).toEqual([ALGEBRA, BRIDGES, CRAFT])
    await button(wrapper, 'Explore Engineering').trigger('click')
    expect(names('.map-node')).toContain(BRIDGES)
    // Field focus buttons carry the field's earned count.
    await button(wrapper, 'Mathematics 1/1 earned').trigger('click')
    expect(names('.map-node')).toContain(ALGEBRA)
    const checks = wrapper.findAll('span').filter(item => item.element.childNodes.length === 1 && item.text().startsWith('✓'))
    expect(checks.length).toBeGreaterThan(0)
    expect(checks.every(item => item.attributes('aria-hidden') === 'true' && item.attributes('aria-label') === undefined)).toBe(true)
  })

  it('keeps a relationship focus visible on the map with the inspector collapsed, and clears it from there', async () => {
    const wrapper = setup()
    const indicator = () => wrapper.findAll('[role="status"]').find(item => item.text().startsWith('Showing'))
    await button(wrapper, BRIDGES).trigger('click')
    expect(indicator()).toBeUndefined()
    await button(wrapper, 'Focus prerequisites').trigger('click')
    await button(wrapper, 'Collapse inspector').trigger('click')
    expect(indicator()?.isVisible()).toBe(true)
    expect(indicator()?.text()).toContain('Showing prerequisites of Bridges · 1 step')
    await wrapper.setProps({ view: { ...wrapper.props('view'), neighborhood: 'dependents', neighborhoodDepth: 2 } })
    expect(indicator()?.text()).toContain('Showing dependents of Bridges · 2 steps')
    await button(wrapper, 'Clear focus').trigger('click')
    expect(wrapper.props('view')).toMatchObject({ neighborhood: 'none', selectedSkillId: 'b', inspectorCollapsed: true })
    expect(indicator()).toBeUndefined()
    expect(wrapper.findAll('.map-node.is-dimmed')).toHaveLength(0)
  })

  it('says a skill with no prerequisites has none instead of claiming prerequisite evidence', async () => {
    const wrapper = setup()
    await button(wrapper, ALGEBRA).trigger('click')
    const inspector = wrapper.get('[aria-label="Skill inspector"]')
    expect(inspector.text()).toContain('No prerequisites')
    expect(inspector.text()).not.toContain('Prerequisite evidence available')
  })

  it('emphasizes earned Bloom in overview previews and the full-label list without removing Ready or prerequisite context', async () => {
    const wrapper = setup()
    await wrapper.get('select').setValue('3')
    expect(wrapper.find('.atlas-overview').exists()).toBe(true)
    expect(wrapper.text()).toContain('Emphasizing 4 Analyze · Matches in the list: 1. Other skills remain available.')
    expect(wrapper.get('.field-earned.is-bloom-match').text()).toContain('Algebra')
    expect(wrapper.get('.field-earned.is-bloom-match').text()).toContain('✓ 4 Analyze')
    expect(wrapper.get('.atlas-list .is-bloom-match').text()).toContain('Algebra')
    expect(wrapper.findAll('.atlas-list button')).toHaveLength(3)
    await wrapper.get('select').setValue('5')
    expect(wrapper.text()).toContain('Emphasizing 6 Create · Matches in the list: 0.')
    expect(wrapper.findAll('.is-bloom-match')).toHaveLength(0)
    expect(wrapper.text()).toContain('2 earned · 1 Ready · 3 loaded skills')
    await button(wrapper, BRIDGES).trigger('click')
    expect(wrapper.get('[aria-label="Skill inspector"]').text()).toContain('Unloaded foundation')
    expect(wrapper.get('[aria-label="Skill inspector"]').text()).toContain('Algebra')
    await button(wrapper, 'Find learning opportunities').trigger('click')
    expect(wrapper.emitted('learn-skill')).toEqual([['b']])
    await wrapper.get('select').setValue('')
    expect(wrapper.text()).not.toContain('Emphasizing')
  })

  it('brings a matching earned skill into a capped field preview while keeping loaded and search counts truthful', async () => {
    const wrapper = setup()
    await wrapper.setProps({ model: buildSkillAtlas({
      skills: [skill('a', 'Algebra', 'Mathematics'), skill('b', 'Basic geometry', 'Mathematics'), skill('c', 'Calculus', 'Mathematics')],
      edges: [], activeCredentials: [credential('a', 1), credential('b', 2), credential('c', 5)], subjectDid: 'did:me',
    }) })
    expect(wrapper.findAll('.field-earned').map(node => node.text())).not.toContain(expect.stringContaining('Calculus'))
    await wrapper.get('select').setValue('5')
    expect(wrapper.get('.field-earned.is-bloom-match').text()).toContain('Calculus')
    expect(wrapper.get('.field-earned.is-bloom-match').text()).toContain('✓ 6 Create')
    expect(wrapper.text()).toContain('3 earned · 0 Ready · 3 loaded skills')
    expect(wrapper.findAll('.field-earned')).toHaveLength(2)
    await wrapper.get('input[type="search"]').setValue('Algebra')
    expect(wrapper.get('.bloom-summary').text()).toContain('Matches in the list: 0.')
    expect(wrapper.findAll('.atlas-list button')).toHaveLength(1)
    expect(wrapper.text()).toContain('3 earned · 0 Ready · 3 loaded skills')
  })

  it('searches across fields, retains cross-field context, and reverses prerequisite focus without losing selection', async () => {
    const wrapper = setup()
    await wrapper.get('input[type="search"]').setValue('bridg')
    await button(wrapper, BRIDGES).trigger('click')
    await button(wrapper, 'Focus prerequisites').trigger('click')
    expect(wrapper.props('view')).toMatchObject({ query: 'bridg', selectedSkillId: 'b', neighborhood: 'prerequisites' })
    expect(wrapper.get('[aria-label="Skill inspector"]').text()).toContain('Mathematics')
    await button(wrapper, 'Show all connections').trigger('click')
    expect(wrapper.props('view')).toMatchObject({ selectedSkillId: 'b', neighborhood: 'none' })
    await button(wrapper, 'Inspect Algebra, earned').trigger('click')
    expect(wrapper.props('view')).toMatchObject({ selectedSkillId: 'a', focusedFieldId: 'Mathematics' })
    expect(wrapper.emitted('open-skill')).toBeUndefined()
  })

  it('names each inspector relation with its earned state, as its visible text shows', async () => {
    const wrapper = setup({ ...initialView(), selectedSkillId: 'b' })
    const inspector = wrapper.get('[aria-label="Skill inspector"]')
    expect(inspector.findAll('.inspector-relations button').map(item => item.attributes('aria-label'))).toEqual(['Inspect Algebra, earned'])
    await button(wrapper, 'Inspect Algebra, earned').trigger('click')
    expect(inspector.findAll('.inspector-relations button').map(item => item.attributes('aria-label'))).toEqual(['Inspect Bridges, not yet earned, Ready'])
  })

  it.each(['detailed', 'simple'] as const)('lists related, complementary and alternative skills after the dependents in %s, and choosing one selects it', async (viewMode) => {
    const related = buildSkillAtlas({
      skills: [skill('a', 'Algebra', 'Mathematics'), skill('b', 'Bridges', 'Engineering'), skill('c', 'Craft', null), skill('d', 'Drafting', 'Engineering')],
      edges: [{ skill_id: 'b', skill_name: 'Bridges', skill_bloom: 'create', prerequisite_id: 'a', prerequisite_name: 'Algebra', prerequisite_bloom: 'create' }],
      relations: [
        { skill_id: 'c', related_skill_id: 'a', relation_type: 'alternative' },
        { skill_id: 'a', related_skill_id: 'd', relation_type: 'complementary' },
        { skill_id: 'b', related_skill_id: 'a', relation_type: 'related' },
        { skill_id: 'a', related_skill_id: 'gone', relation_type: 'related' },
      ],
      activeCredentials: [credential('a', 3), credential('c', 'invalid')], subjectDid: 'did:me',
    })
    const wrapper = setup({ ...initialView(), selectedSkillId: 'a' }, true, null, undefined, viewMode)
    await wrapper.setProps({ model: related })
    const groups = () => wrapper.get('[aria-label="Skill inspector"]').findAll('.inspector-relations')
    expect(groups().map(group => group.get('h3').text())).toEqual(['Prerequisites 0', 'Dependents 1', 'Related skills 4'])
    const relatedGroup = groups()[2]!
    expect(relatedGroup.findAll('button').map(item => item.attributes('aria-label'))).toEqual([
      'Inspect Bridges, not yet earned, Ready, related',
      'Inspect Craft, earned, an alternative to this',
      'Inspect Drafting, not yet earned, Ready, goes well with this',
    ])
    expect(relatedGroup.text()).toContain('gone · Not loaded')
    await button(wrapper, 'Inspect Craft, earned, an alternative to this').trigger('click')
    expect(wrapper.props('view')).toMatchObject({ selectedSkillId: 'c' })
    await nextTick()
    expect(groups()[2]!.findAll('button').map(item => item.attributes('aria-label'))).toEqual(['Inspect Algebra, earned, an alternative to this'])
    expect(wrapper.emitted('open-skill')).toBeUndefined()
  })

  it('restores view props across remount and resets all exploration controls through the public event', async () => {
    const wrapper = setup()
    await button(wrapper, 'Explore Engineering').trigger('click')
    await button(wrapper, BRIDGES).trigger('click')
    // The map's own keys: plus zooms a step, an arrow pans.
    await wrapper.get('[role="group"][aria-label="Skill map"]').trigger('keydown', { key: '+' })
    await wrapper.get('[role="group"][aria-label="Skill map"]').trigger('keydown', { key: 'ArrowRight' })
    await wrapper.get('select').setValue('3')
    await button(wrapper, 'Focus dependents').trigger('click')
    await button(wrapper, 'Collapse inspector').trigger('click')
    const saved = wrapper.props('view')
    expect(saved).toMatchObject({ selectedSkillId: 'b', focusedFieldId: 'Engineering', bloomEmphasis: 3, neighborhood: 'dependents', inspectorCollapsed: true, camera: { zoom: 1.2 } })
    wrapper.unmount()
    const restored = setup(saved)
    expect(restored.props('view')).toEqual(saved)
    expect(button(restored, 'Expand inspector').attributes('aria-expanded')).toBe('false')
    await button(restored, 'Expand inspector').trigger('click')
    expect(restored.get('[aria-label="Skill inspector"]').text()).toContain('Bridges')
    await button(restored, 'Reset exploration').trigger('click')
    expect(restored.props('view')).toEqual(initialView())
  })

  it('consumes stale feedback silently and bounds new evidence feedback with reduced motion requested', async () => {
    vi.useFakeTimers()
    const wrapper = setup(initialView(), true, { revision: 1, earnedIds: ['a'], improvedIds: [] })
    expect(wrapper.get('[role="status"]').text()).toBe('')
    expect(wrapper.emitted('feedback-consumed')).toEqual([[1]])
    await wrapper.setProps({ feedback: { revision: 2, earnedIds: ['b'], improvedIds: [] } })
    expect(wrapper.get('[role="status"]').text()).toContain('New evidence highlighted')
    expect(wrapper.get('[role="status"]').text()).toContain('Bridges')
    await vi.advanceTimersByTimeAsync(1600)
    expect(wrapper.emitted('feedback-consumed')).toEqual([[1], [2]])
    expect(wrapper.find('[role="status"]').text()).toBe('')
    expect(vi.getTimerCount()).toBe(0)
  })

  it('keeps new evidence highlighted for exactly as long as its reveal animation', async () => {
    vi.useFakeTimers()
    document.documentElement.style.setProperty('--duration-reveal', '900ms')
    const wrapper = setup()
    await wrapper.setProps({ feedback: { revision: 6, earnedIds: ['b'], improvedIds: [] } })
    await vi.advanceTimersByTimeAsync(850)
    expect(wrapper.get('[role="status"]').text()).toContain('Bridges')
    await vi.advanceTimersByTimeAsync(100)
    expect(wrapper.get('[role="status"]').text()).toBe('')
    document.documentElement.style.removeProperty('--duration-reveal')
  })

  it('moves the map with arrow keys and exits relationship focus with Escape without routing', async () => {
    const wrapper = setup()
    await button(wrapper, BRIDGES).trigger('click')
    await button(wrapper, 'Focus prerequisites').trigger('click')
    const before = wrapper.props('view').camera
    await wrapper.get('[role="group"][aria-label="Skill map"]').trigger('keydown', { key: 'ArrowRight' })
    expect(wrapper.props('view').camera?.x).toBeGreaterThan(before?.x ?? 0)
    await button(wrapper, 'Focus prerequisites').trigger('keydown', { key: 'Escape' })
    expect(wrapper.props('view').neighborhood).toBe('none')
    expect(wrapper.props('view').selectedSkillId).toBe('b')
    expect(wrapper.emitted('open-skill')).toBeUndefined()
  })

  it('does not replay a consumed revision and discards pending feedback when hidden or unmounted', async () => {
    vi.useFakeTimers()
    const wrapper = setup()
    await wrapper.setProps({ feedback: { revision: 3, earnedIds: ['b'], improvedIds: [] } })
    await vi.advanceTimersByTimeAsync(1600)
    await wrapper.setProps({ feedback: { revision: 3, earnedIds: ['b'], improvedIds: [] } })
    expect(wrapper.get('[role="status"]').text()).toBe('')
    expect(vi.getTimerCount()).toBe(0)
    await wrapper.setProps({ feedback: { revision: 4, earnedIds: [], improvedIds: ['a'] } })
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    document.dispatchEvent(new Event('visibilitychange'))
    await nextTick()
    expect(wrapper.get('[role="status"]').text()).toBe('')
    expect(wrapper.emitted('feedback-consumed')).toEqual([[3], [4]])
    visibility.mockRestore()
    await wrapper.setProps({ feedback: { revision: 5, earnedIds: [], improvedIds: ['a'] } })
    wrapper.unmount()
    expect(vi.getTimerCount()).toBe(0)
    expect(wrapper.emitted('feedback-consumed')).toContainEqual([5])
  })

})

it('drags the public map camera without selecting the node under a drag, while preserving tap and keyboard selection', async () => {
  const wrapper = setup()
  await button(wrapper, 'Explore Engineering').trigger('click')
  const map = wrapper.get('.atlas-map')
  const before = wrapper.props('view').camera!
  const pointer = async (name: string, x: number, y: number) => {
    const event = new MouseEvent(name, { bubbles: true, button: 0, clientX: x, clientY: y })
    Object.defineProperties(event, { pointerId: { value: 1 }, pointerType: { value: 'mouse' } })
    map.element.dispatchEvent(event)
    await nextTick()
  }
  await pointer('pointerdown', 200, 200)
  await pointer('pointermove', 120, 160)
  await pointer('pointerup', 120, 160)
  expect(wrapper.props('view').camera).toEqual({ ...before, x: before.x + 80, y: before.y + 40 })
  const node = wrapper.findAll('.map-node').find(item => item.text().includes('Bridges'))!
  node.element.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })); await nextTick()
  expect(wrapper.props('view').selectedSkillId).toBeNull()
  node.element.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 0 })); await nextTick()
  expect(wrapper.props('view').selectedSkillId).toBe('b')
  await pointer('pointerdown', 100, 100)
  await pointer('pointerup', 100, 100)
  node.element.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })); await nextTick()
  expect(wrapper.props('view').selectedSkillId).toBe('b')
})

it('moves the canvas live while dragging and publishes the camera once, when the drag ends', async () => {
  const wrapper = setup()
  await button(wrapper, 'Explore Engineering').trigger('click')
  const map = wrapper.get('.atlas-map')
  const canvas = wrapper.get('.atlas-canvas').element as SVGSVGElement
  const emitted = () => wrapper.emitted('update:view')?.length ?? 0
  const offset = () => (canvas.style.transform.match(/-?[\d.]+(?=px)/g) ?? []).map(Number).slice(0, 2)
  const pointer = async (name: string, x: number, y: number) => {
    const event = new MouseEvent(name, { bubbles: true, button: 0, clientX: x, clientY: y })
    Object.defineProperties(event, { pointerId: { value: 1 }, pointerType: { value: 'mouse' } })
    map.element.dispatchEvent(event)
    await nextTick()
  }
  const before = wrapper.props('view').camera!
  const start = offset()
  expect(start).toHaveLength(2)
  const published = emitted()
  await pointer('pointerdown', 200, 200)
  await pointer('pointermove', 150, 180)
  await pointer('pointermove', 100, 160)
  // Only the canvas moves: the camera and the shared view wait for the drag to end.
  expect(offset()).toEqual([start[0]! - 100, start[1]! - 40])
  expect(map.attributes('data-camera')).toBe(`${before.x} ${before.y} ${before.zoom}`)
  expect(emitted()).toBe(published)
  await pointer('pointerup', 100, 160)
  expect(emitted()).toBe(published + 1)
  expect(wrapper.props('view').camera).toEqual({ ...before, x: before.x + 100, y: before.y + 40 })
  await nextTick()
  expect(map.attributes('data-camera')).toBe(`${before.x + 100} ${before.y + 40} ${before.zoom}`)
  expect(offset()).toEqual([start[0]! - 100, start[1]! - 40])
})

it('draws every prerequisite edge whole, highlights the selected skill\'s, and leaves them alone while panning', async () => {
  // Zero-padded so ID order is row order: three skills per row, ten rows.
  const id = (index: number) => `s${String(index).padStart(2, '0')}`
  const many = Array.from({ length: 30 }, (_, index) => skill(id(index), `Skill ${index}`, 'Long field'))
  const edge = (from: number, to: number) => ({ skill_id: id(to), skill_name: `Skill ${to}`, skill_bloom: 'create',
    prerequisite_id: id(from), prerequisite_name: `Skill ${from}`, prerequisite_bloom: 'create' })
  const wrapper = setup()
  await wrapper.setProps({ model: buildSkillAtlas({ skills: many, edges: [edge(0, 1), edge(27, 28)], activeCredentials: [], subjectDid: 'did:me' }) })
  await button(wrapper, 'Explore Long field').trigger('click')
  const curves = (selector: string) => wrapper.get(selector).attributes('d')?.match(/M /g)?.length ?? 0
  expect(curves('.map-edge:not(.map-edge-active)')).toBe(2)
  expect(curves('.map-edge-head:not(.map-edge-active)')).toBe(2)
  expect(curves('.map-edge.map-edge-active')).toBe(0)
  await wrapper.setProps({ view: { ...wrapper.props('view'), selectedSkillId: id(28) } })
  expect(curves('.map-edge:not(.map-edge-active)')).toBe(1)
  expect(curves('.map-edge.map-edge-active')).toBe(1)
  expect(curves('.map-edge-head.map-edge-active')).toBe(1)
  const plain = wrapper.get('.map-edge:not(.map-edge-active)').attributes('d')
  for (let step = 0; step < 8; step++) await wrapper.get('.atlas-map').trigger('keydown', { key: 'ArrowDown' })
  expect(wrapper.get('.map-edge:not(.map-edge-active)').attributes('d')).toBe(plain)
})

it('leaves no canvas upkeep scheduled once it unmounts', async () => {
  vi.useFakeTimers()
  const id = (index: number) => `s${String(index).padStart(2, '0')}`
  const many = Array.from({ length: 60 }, (_, index) => skill(id(index), `Skill ${index}`, 'Long field'))
  const wrapper = setup()
  await wrapper.setProps({ model: buildSkillAtlas({ skills: many, edges: [], activeCredentials: [], subjectDid: 'did:me' }) })
  // jsdom queues a toggle event for the open <details>; let it go first.
  await vi.runOnlyPendingTimersAsync()
  await button(wrapper, 'Explore Long field').trigger('click')
  // Nodes past the screen edge are still waiting to join the canvas.
  expect(vi.getTimerCount()).toBeGreaterThan(0)
  wrapper.unmount()
  expect(vi.getTimerCount()).toBe(0)
})

it('draws nodes past the screen edge without letting them take focus, and follows the screen as it moves', async () => {
  const id = (index: number) => `s${String(index).padStart(2, '0')}`
  const many = Array.from({ length: 60 }, (_, index) => skill(id(index), `Skill ${index}`, 'Long field'))
  const wrapper = setup()
  await wrapper.setProps({ model: buildSkillAtlas({ skills: many, edges: [], activeCredentials: [], subjectDid: 'did:me' }) })
  await button(wrapper, 'Explore Long field').trigger('click')
  const nodes = () => wrapper.findAll('.map-node')
  const focusable = () => nodes().filter(node => node.attributes('inert') === undefined).map(node => node.find('.skill-name').text())
  const drawnOnly = () => nodes().filter(node => node.attributes('inert') !== undefined).map(node => node.find('.skill-name').text())
  expect(focusable()).toContain('Skill 0')
  expect(focusable()).not.toContain('Skill 59')
  // Nodes past the edge join one at a time when idle.
  for (let frame = 0; frame < 60 && drawnOnly().length === 0; frame++) await new Promise(resolve => setTimeout(resolve, 20))
  expect(drawnOnly().length).toBeGreaterThan(0)
  expect(nodes().map(node => node.find('.skill-name').text())).not.toContain('Skill 59')
  for (let step = 0; step < 40; step++) await wrapper.get('.atlas-map').trigger('keydown', { key: 'ArrowDown' })
  expect(focusable()).toContain('Skill 59')
  expect(nodes().map(node => node.find('.skill-name').text())).not.toContain('Skill 0')
})

it('renders a long match list a window at a time, keeping the full count and the window while selecting', async () => {
  const id = (index: number) => `s${String(index).padStart(3, '0')}`
  const many = Array.from({ length: 120 }, (_, index) => skill(id(index), `Skill ${index}`, 'Big field'))
  const wrapper = setup(initialView(), false, null, document.body.appendChild(document.createElement('div')))
  await wrapper.setProps({ model: buildSkillAtlas({ skills: many, edges: [], activeCredentials: [], subjectDid: 'did:me' }) })
  const rows = () => wrapper.findAll('.atlas-list li button')
  expect(wrapper.get('.atlas-list summary').text()).toContain('120 matching skills')
  expect(rows()).toHaveLength(50)
  await button(wrapper, 'Show 50 more skills').trigger('click')
  expect(rows()).toHaveLength(100)
  expect(document.activeElement).toBe(rows()[50]!.element)
  await rows()[99]!.trigger('click')
  expect(wrapper.props('view').selectedSkillId).toBe('s099')
  expect(rows()).toHaveLength(100)
  await button(wrapper, 'Show 20 more skills').trigger('click')
  expect(rows()).toHaveLength(120)
  expect(wrapper.findAll('button').some(item => item.text().startsWith('Show '))).toBe(false)
  await wrapper.get('input[type="search"]').setValue('Skill 1')
  // "Skill 1", "Skill 10"–"Skill 19" and "Skill 100"–"Skill 119".
  expect(wrapper.get('.atlas-list summary').text()).toContain('31 matching skills')
  expect(rows()).toHaveLength(31)
  await wrapper.get('input[type="search"]').setValue('')
  expect(rows()).toHaveLength(50)
})

it('keeps every existing field in its colour and map region when a new field is added', async () => {
  const fields = [{ id: 'sf_math', name: 'Mathematics', atlas_slot: 0 }, { id: 'sf_eng', name: 'Engineering', atlas_slot: 1 }]
  const skills = [skill('a', 'Algebra', 'sf_math'), skill('b', 'Bridges', 'sf_eng'), skill('e', 'Engines', 'sf_eng')]
  const atlas = (subjectFields: typeof fields, extra: SkillInfo[] = []) =>
    buildSkillAtlas({ skills: [...skills, ...extra], edges: [], activeCredentials: [], subjectDid: 'did:me', subjectFields })
  const wrapper = setup()
  await wrapper.setProps({ model: atlas(fields) })
  await button(wrapper, 'Explore Mathematics').trigger('click')
  const regions = () => Object.fromEntries(wrapper.findAll('.atlas-canvas > g:not(.map-edges)').map(region => [
    region.get('.region-heading strong').text(),
    { x: region.get('rect').attributes('x'), y: region.get('rect').attributes('y'), colour: region.attributes('style') },
  ]))
  const before = regions()
  expect(before.Mathematics?.colour).toContain('var(--atlas-field-0)')
  expect(before.Engineering?.colour).toContain('var(--atlas-field-1)')
  // Sorts first by ID and by name, and takes the next unused slot.
  await wrapper.setProps({ model: atlas([...fields, { id: 'sf_agri', name: 'Agriculture', atlas_slot: 2 }], [skill('f', 'Farming', 'sf_agri')]) })
  const after = regions()
  expect(after.Mathematics).toEqual(before.Mathematics)
  expect(after.Engineering).toEqual(before.Engineering)
  expect(after.Agriculture?.colour).toContain('var(--atlas-field-2)')
})


it('emphasises as ready next only unearned skills whose counted prerequisites are all loaded and earned', async () => {
  const edge = (skillId: string, prerequisiteId: string) => ({ skill_id: skillId, skill_name: skillId, skill_bloom: 'create',
    prerequisite_id: prerequisiteId, prerequisite_name: prerequisiteId, prerequisite_bloom: 'create' })
  const atlas = (earned: VerifiableCredential[]) => buildSkillAtlas({
    skills: [skill('a', 'Algebra', 'Mathematics'), skill('g', 'Geometry', 'Mathematics', { prerequisite_count: 1, bloom_level: 'apply' }),
      skill('b', 'Bridges', 'Mathematics', { prerequisite_count: 2 }), skill('p', 'Proofs', 'Mathematics')],
    edges: [edge('g', 'a'), edge('b', 'a'), edge('b', 'missing')],
    activeCredentials: earned, subjectDid: 'did:me' })
  const GEOMETRY_NEXT = 'Geometry, not yet earned, ready next, learning-outcome Bloom level 3 Apply'
  const wrapper = setup()
  await wrapper.setProps({ model: atlas([credential('a', 3), credential('missing', 2)]) })
  const emphasised = (selector: string) => wrapper.findAll(`${selector}.is-ready-next`).map(item => item.attributes('aria-label'))
  // The list: only Geometry, whose one prerequisite is earned. Bridges waits on an
  // unloaded prerequisite and Proofs has none.
  expect(emphasised('.atlas-list li button')).toEqual([GEOMETRY_NEXT])
  expect(wrapper.get('.atlas-list .is-ready-next').text()).toContain('Ready next')
  expect(button(wrapper, 'Bridges, not yet earned, Ready, learning-outcome Bloom level 6 Create').classes()).not.toContain('is-ready-next')
  await button(wrapper, 'Explore Mathematics').trigger('click')
  expect(emphasised('.map-node')).toEqual([GEOMETRY_NEXT])
  expect(wrapper.get('.map-node.is-ready-next').text()).toContain('Ready next')
  expect(wrapper.findAll('.map-node').map(node => node.attributes('aria-label'))).toEqual(expect.arrayContaining([
    'Bridges, not yet earned, Ready, learning-outcome Bloom level 6 Create', 'Proofs, not yet earned, Ready, learning-outcome Bloom level 6 Create']))
  // The inspector says it, and so do relations that point at it.
  await wrapper.get('.map-node.is-ready-next').trigger('click')
  const inspector = wrapper.get('[aria-label="Skill inspector"]')
  expect(inspector.get('.inspector-status').text()).toBe('◎ Ready next')
  expect(inspector.get('.inspector-status [aria-hidden="true"]').text()).toBe('◎')
  expect(inspector.text()).toContain('Prerequisite evidence available')
  await button(wrapper, 'Inspect Algebra, earned').trigger('click')
  expect(inspector.findAll('.inspector-relations button').map(item => item.attributes('aria-label')))
    .toEqual(['Inspect Bridges, not yet earned, Ready', 'Inspect Geometry, not yet earned, ready next'])
  // A memoised node follows the model: without Algebra, Geometry is no longer next.
  await wrapper.setProps({ model: atlas([]) })
  expect(wrapper.findAll('.is-ready-next')).toHaveLength(0)
  expect(wrapper.findAll('.map-node').map(node => node.attributes('aria-label'))).toContain('Geometry, not yet earned, Ready, learning-outcome Bloom level 3 Apply')
  await wrapper.setProps({ model: atlas([credential('a', 1)]) })
  expect(emphasised('.map-node')).toEqual([GEOMETRY_NEXT])
})

describe('Simple view: the web graph', () => {
  const link = (skillId: string, prerequisiteId: string) => ({ skill_id: skillId, skill_name: skillId, skill_bloom: 'apply',
    prerequisite_id: prerequisiteId, prerequisite_name: prerequisiteId, prerequisite_bloom: 'apply' })
  // Algebra (earned) → Bridges → Calculus → Dynamics; Essays goes well with Algebra; Fables stands alone in another field.
  const webModel = buildSkillAtlas({
    skills: [
      skill('a', 'Algebra', 'math', { bloom_level: 'apply' }), skill('b', 'Bridges', 'math', { prerequisite_count: 1, bloom_level: 'apply' }),
      skill('c', 'Calculus', 'math', { prerequisite_count: 1, bloom_level: 'apply' }), skill('d', 'Dynamics', 'math', { prerequisite_count: 1, bloom_level: 'apply' }),
      skill('e', 'Essays', 'writing', { bloom_level: 'apply' }), skill('f', 'Fables', 'writing', { bloom_level: 'apply' }),
    ],
    edges: [link('b', 'a'), link('c', 'b'), link('d', 'c')],
    relations: [{ skill_id: 'a', related_skill_id: 'e', relation_type: 'complementary' }],
    activeCredentials: [credential('a', 3)], subjectDid: 'did:me',
  })
  const W_ALGEBRA = 'Algebra, earned, Bloom level 4 Analyze'
  const W_BRIDGES = 'Bridges, not yet earned, ready next, learning-outcome Bloom level 3 Apply'
  const W_CALCULUS = 'Calculus, not yet earned, Ready, learning-outcome Bloom level 3 Apply'
  const W_ESSAYS = 'Essays, not yet earned, Ready, learning-outcome Bloom level 3 Apply'
  /**
   * A Simple camera at zoom 1. Six dots fit at a zoom past the names threshold,
   * so tests that read names hold the camera here.
   */
  const AT_REST = { webCamera: { x: 0, y: 0, zoom: 1 } }
  /** Mounts the explorer in Simple on the web model, attached so focus works. */
  async function web(view: AtlasViewState = { ...initialView(), ...AT_REST }, reducedMotion = true) {
    const wrapper = setup(view, reducedMotion, null, document.body, 'simple')
    await wrapper.setProps({ model: webModel })
    return wrapper
  }
  const node = (wrapper: VueWrapper, name: string) => {
    const found = wrapper.findAll('.map-node').find(item => item.attributes('aria-label') === name)
    if (!found) throw new Error(`Missing node: ${name}`)
    return found
  }
  const skillOf = (item: { element: Element }) => item.element.closest('[data-skill]')?.getAttribute('data-skill')
  const fadedSkills = (wrapper: VueWrapper) => wrapper.findAll('.map-node').filter(item => item.find('.web-skin.is-faded').exists()).map(skillOf).sort()
  const namedSkills = (wrapper: VueWrapper) => wrapper.findAll('.web-name-box').map(item => item.attributes('data-name-for')).sort()
  const shownSkills = (wrapper: VueWrapper) => wrapper.findAll('.map-node').map(skillOf).sort()

  it('draws every skill as a dot on the same node elements, named as in Detailed, behind one Tab stop, and keeps the selection across every switch', async () => {
    // A Detailed camera, so Detailed shows its map rather than the field overview.
    const wrapper = await web({ ...initialView(), camera: { x: 400, y: 300, zoom: 1 } })
    expect(pressed(wrapper, 'Simple')).toBe('true')
    const names = [...mapNames(wrapper)].sort()
    expect(names).toHaveLength(6)
    expect(wrapper.findAll('.map-node .web-dot')).toHaveLength(6)
    expect(wrapper.find('.node-evidence').exists()).toBe(false)
    // One stop in the Tab order: the roving dot.
    expect(wrapper.findAll('.map-node').filter(item => item.attributes('tabindex') === '0')).toHaveLength(1)
    expect(wrapper.get('.atlas-map').attributes('tabindex')).toBeUndefined()
    await node(wrapper, W_BRIDGES).trigger('click')
    expect(wrapper.props('view').selectedSkillId).toBe('b')
    expect(node(wrapper, W_BRIDGES).attributes('aria-pressed')).toBe('true')
    expect(node(wrapper, W_BRIDGES).attributes('tabindex')).toBe('0')
    const element = wrapper.find('[data-skill="b"]').element
    for (const [from, to] of [['Simple', 'Detailed'], ['Detailed', 'Simple'], ['Simple', 'Detailed'], ['Detailed', 'Simple']] as const) {
      expect(pressed(wrapper, from)).toBe('true')
      await button(wrapper, to).trigger('click')
      expect(pressed(wrapper, to)).toBe('true')
      // Detailed adds the nodes past the screen edge when idle.
      for (let task = 0; task < 8; task++) await new Promise(resolve => setTimeout(resolve, 0))
      expect([...mapNames(wrapper)].sort()).toEqual(names)
      expect(wrapper.props('view').selectedSkillId).toBe('b')
      expect(wrapper.get('[aria-label="Skill inspector"] h2').text()).toBe('Bridges')
    }
    // Still the same element after two trips through Detailed.
    expect(wrapper.find('[data-skill="b"]').element).toBe(element)
    expect(wrapper.findAll('.map-node').filter(item => item.attributes('tabindex') === '0')).toHaveLength(1)
  })

  it('lights the one-step neighbourhood on hover and keyboard focus while they last, keeps it for the selection, and names what is lit', async () => {
    const wrapper = await web()
    expect(fadedSkills(wrapper)).toEqual([])
    expect(namedSkills(wrapper)).toEqual([])
    await node(wrapper, W_BRIDGES).trigger('pointerenter')
    expect(fadedSkills(wrapper)).toEqual(['d', 'e', 'f'])
    expect(namedSkills(wrapper)).toEqual(['a', 'b', 'c'])
    await node(wrapper, W_BRIDGES).trigger('pointerleave')
    expect(fadedSkills(wrapper)).toEqual([])
    // Keyboard focus lights Essays and Algebra, which goes well with it.
    ;(node(wrapper, W_ESSAYS).element as HTMLElement).focus()
    await nextTick()
    expect(fadedSkills(wrapper)).toEqual(['b', 'c', 'd', 'f'])
    ;(node(wrapper, W_ESSAYS).element as HTMLElement).blur()
    await nextTick()
    expect(fadedSkills(wrapper)).toEqual([])
    await node(wrapper, W_CALCULUS).trigger('click')
    await node(wrapper, W_CALCULUS).trigger('pointerleave')
    expect(fadedSkills(wrapper)).toEqual(['a', 'e', 'f'])
    expect(namedSkills(wrapper)).toEqual(['b', 'c', 'd'])
    // The arrow keys move focus to another dot's button, which becomes the one Tab stop.
    const roving = () => wrapper.findAll('.map-node').find(item => item.attributes('tabindex') === '0')!.element as HTMLElement
    const first = roving()
    first.focus()
    for (const key of ['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp']) {
      if (document.activeElement !== first) break
      first.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
      await nextTick()
    }
    expect(document.activeElement).not.toBe(first)
    expect(document.activeElement?.classList.contains('map-node')).toBe(true)
    expect(document.activeElement).toBe(roving())
    ;(document.activeElement as HTMLElement).blur()
    await nextTick()
    // The inspector's dependent focus lights its own neighbourhood.
    await button(wrapper, 'Focus dependents').trigger('click')
    expect(fadedSkills(wrapper)).toEqual(['a', 'b', 'e', 'f'])
    // Escape on the graph clears the selection and all fading.
    node(wrapper, W_CALCULUS).element.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }))
    await nextTick()
    expect(wrapper.props('view').selectedSkillId).toBeNull()
    await button(wrapper, 'Reset exploration').trigger('click')
    expect(fadedSkills(wrapper)).toEqual([])
  })

  it('names every dot past the zoom threshold and with the Names toggle, and hides the dotted lines with Related without moving a dot', async () => {
    const wrapper = await web()
    const places = () => wrapper.findAll('[data-skill]').map(item => `${item.attributes('data-skill')} ${item.attributes('x')} ${item.attributes('y')}`)
    const segments = (selector: string) => wrapper.findAll(selector).reduce((sum, path) => sum + (path.attributes('d')?.match(/M/g)?.length ?? 0), 0)
    await wrapper.setProps({ view: { ...initialView(), webCamera: { x: 0, y: 0, zoom: 2.5 } } })
    expect(namedSkills(wrapper)).toEqual(['a', 'b', 'c', 'd', 'e', 'f'])
    await wrapper.setProps({ view: { ...initialView(), ...AT_REST } })
    expect(namedSkills(wrapper)).toEqual([])
    await button(wrapper, 'Names').trigger('click')
    expect(pressed(wrapper, 'Names')).toBe('true')
    expect(namedSkills(wrapper)).toEqual(['a', 'b', 'c', 'd', 'e', 'f'])
    const before = places()
    expect(segments('.web-relation')).toBe(1)
    expect(segments('.web-line')).toBe(3)
    expect(pressed(wrapper, 'Related')).toBe('true')
    await button(wrapper, 'Related').trigger('click')
    expect(segments('.web-relation')).toBe(0)
    expect(segments('.web-line')).toBe(3)
    expect(places()).toEqual(before)
    // Arrows put a head on every prerequisite line, lit or not.
    expect(segments('.web-head')).toBe(0)
    await button(wrapper, 'Arrows').trigger('click')
    expect(segments('.web-head')).toBe(3)
    expect(wrapper.props('view')).toMatchObject({ webNames: true, webArrows: true, webRelated: false })
  })

  it('narrows to the selection one to three steps out, naming everything it shows and re-centring on a new choice', async () => {
    const wrapper = await web()
    expect(button(wrapper, 'Around selection').attributes('disabled')).toBeDefined()
    expect(pressed(wrapper, 'Whole graph')).toBe('true')
    await node(wrapper, W_BRIDGES).trigger('click')
    await button(wrapper, 'Around selection').trigger('click')
    expect(pressed(wrapper, 'Around selection')).toBe('true')
    expect(shownSkills(wrapper)).toEqual(['a', 'b', 'c'])
    expect(namedSkills(wrapper)).toEqual(['a', 'b', 'c'])
    const depth = () => wrapper.get('.web-tools select')
    expect(depth().findAll('option').map(option => option.text())).toEqual(['1 step', '2 steps', '3 steps'])
    await depth().setValue('2')
    // Two steps reach Dynamics and, through Algebra's dotted line, Essays; nothing shown fades.
    expect(shownSkills(wrapper)).toEqual(['a', 'b', 'c', 'd', 'e'])
    expect(fadedSkills(wrapper)).toEqual([])
    await button(wrapper, 'Related').trigger('click')
    expect(shownSkills(wrapper)).toEqual(['a', 'b', 'c', 'd'])
    await depth().setValue('3')
    expect(shownSkills(wrapper)).toEqual(['a', 'b', 'c', 'd'])
    expect(wrapper.props('view')).toMatchObject({ webNarrowed: true, neighborhoodDepth: 3, webCamera: null })
    await depth().setValue('1')
    await node(wrapper, W_CALCULUS).trigger('click')
    expect(shownSkills(wrapper)).toEqual(['b', 'c', 'd'])
    expect(wrapper.props('view')).toMatchObject({ selectedSkillId: 'c', webCamera: null })
    await button(wrapper, 'Whole graph').trigger('click')
    expect(shownSkills(wrapper)).toEqual(['a', 'b', 'c', 'd', 'e', 'f'])
  })

  it('narrowed, fades nothing shown at rest, lights a hovered or roving dot\'s neighbourhood, and draws arrowheads by the usual rule', async () => {
    const wrapper = await web()
    const heads = () => wrapper.findAll('.web-head').reduce((sum, path) => sum + (path.attributes('d')?.match(/M/g)?.length ?? 0), 0)
    const litLines = () => wrapper.findAll('.web-line.is-lit').reduce((sum, path) => sum + (path.attributes('d')?.match(/M/g)?.length ?? 0), 0)
    await node(wrapper, W_BRIDGES).trigger('click')
    await node(wrapper, W_BRIDGES).trigger('pointerleave')
    await button(wrapper, 'Around selection').trigger('click')
    expect(shownSkills(wrapper)).toEqual(['a', 'b', 'c'])
    // At rest nothing shown fades, no line is lit, and with Arrows off no line has a head.
    expect(fadedSkills(wrapper)).toEqual([])
    expect(litLines()).toBe(0)
    expect(heads()).toBe(0)
    // Hovering Algebra lights it and Bridges, fades Calculus, and heads its lit line.
    await node(wrapper, W_ALGEBRA).trigger('pointerenter')
    expect(fadedSkills(wrapper)).toEqual(['c'])
    expect(litLines()).toBe(1)
    expect(heads()).toBe(1)
    await node(wrapper, W_ALGEBRA).trigger('pointerleave')
    expect(fadedSkills(wrapper)).toEqual([])
    // Keyboard roving lights the active dot's neighbourhood the same way.
    ;(node(wrapper, W_CALCULUS).element as HTMLElement).focus()
    await nextTick()
    expect(fadedSkills(wrapper)).toEqual(['a'])
    ;(node(wrapper, W_CALCULUS).element as HTMLElement).blur()
    await nextTick()
    expect(fadedSkills(wrapper)).toEqual([])
    // Arrows on: every shown prerequisite line has a head, lit or not.
    await button(wrapper, 'Arrows').trigger('click')
    expect(heads()).toBe(2)
  })

  it('fades skills outside a search or a focused field, fitting the camera to the field', async () => {
    const wrapper = await web({ ...initialView(), webCamera: { x: 10, y: 10, zoom: 3 } })
    await wrapper.get('input[type="search"]').setValue('ssays')
    expect(fadedSkills(wrapper)).toEqual(['a', 'b', 'c', 'd', 'f'])
    expect(wrapper.findAll('.atlas-list li button').map(item => item.attributes('aria-label'))).toEqual([W_ESSAYS])
    await wrapper.get('input[type="search"]').setValue('')
    await wrapper.findAll('.atlas-fields button').find(item => item.text().startsWith('writing'))!.trigger('click')
    expect(fadedSkills(wrapper)).toEqual(['a', 'b', 'c', 'd'])
    expect(wrapper.props('view')).toMatchObject({ focusedFieldId: 'writing', webCamera: null })
    expect(pressed(wrapper, 'All fields')).toBe('false')
    await button(wrapper, 'All fields').trigger('click')
    expect(fadedSkills(wrapper)).toEqual([])
  })

  it('hides Bloom emphasis in Simple and keeps it for Detailed, and lets the inspector walk to a related skill', async () => {
    const emphasised = { ...initialView(), bloomEmphasis: 3 as const, camera: { x: 400, y: 300, zoom: 1 } }
    const wrapper = await web(emphasised)
    expect(wrapper.findAll('select').some(item => item.findAll('option').some(option => option.text() === 'All earned levels'))).toBe(false)
    expect(wrapper.text()).not.toContain('Emphasizing')
    expect(wrapper.findAll('.is-bloom-match')).toHaveLength(0)
    await node(wrapper, W_ALGEBRA).trigger('click')
    const related = wrapper.findAll('.inspector-relations')[2]!
    expect(related.find('h3').text()).toContain('Related skills')
    await related.get('button').trigger('click')
    expect(wrapper.props('view').selectedSkillId).toBe('e')
    expect(node(wrapper, W_ESSAYS).attributes('aria-pressed')).toBe('true')
    await button(wrapper, 'Detailed').trigger('click')
    expect(wrapper.text()).toContain('Emphasizing')
    expect(wrapper.props('view').bloomEmphasis).toBe(3)
  })

  it('switches synchronously and drags only the held dot under reduced motion; Reset restores every dot and fits, keeping the toggles', async () => {
    vi.useFakeTimers()
    const wrapper = await web()
    const place = (skillId: string) => { const box = wrapper.get(`[data-skill="${skillId}"]`); return { x: Number(box.attributes('x')), y: Number(box.attributes('y')) } }
    const centre = (skillId: string) => { const box = wrapper.get(`[data-skill="${skillId}"]`); return { x: Number(box.attributes('x')) + Number(box.attributes('width')) / 2, y: Number(box.attributes('y')) + Number(box.attributes('height')) / 2 } }
    async function pointer(target: Element, name: string, x: number, y: number) {
      const event = new MouseEvent(name, { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: y })
      Object.defineProperties(event, { pointerId: { value: 1 }, pointerType: { value: 'mouse' } })
      target.dispatchEvent(event)
      await nextTick()
    }
    await button(wrapper, 'Names').trigger('click')
    // Hold the camera still, so screen places compare directly.
    await wrapper.setProps({ view: { ...wrapper.props('view'), webCamera: { x: 0, y: 0, zoom: 1 } } })
    vi.runAllTimers()
    const before = { b: place('b'), c: place('c') }
    const start = centre('b')
    const dot = wrapper.get('[data-skill="b"] .map-node').element
    await pointer(dot, 'pointerdown', start.x, start.y)
    await pointer(dot, 'pointermove', start.x + 20, start.y)
    await pointer(dot, 'pointermove', start.x + 40, start.y)
    await pointer(dot, 'pointerup', start.x + 40, start.y)
    expect(wrapper.emitted('web-drag')?.length).toBeGreaterThan(0)
    expect(place('b').x).toBeCloseTo(before.b.x + 40, 0)
    expect(place('c')).toEqual(before.c)
    // The drag ended without selecting the dot.
    expect(wrapper.props('view').selectedSkillId).toBeNull()
    await node(wrapper, W_BRIDGES).trigger('click')
    await button(wrapper, 'Around selection').trigger('click')
    await wrapper.get('input[type="search"]').setValue('bridg')
    await button(wrapper, 'Reset exploration').trigger('click')
    expect(wrapper.emitted('web-reset')).toHaveLength(1)
    expect(wrapper.props('view')).toEqual({ ...initialView(), webNames: true })
    // Fitted again, the dragged dot is back beside Calculus as laid out (its button moved once the zoom's batches ran).
    await wrapper.setProps({ view: { ...wrapper.props('view'), webCamera: { x: 0, y: 0, zoom: 1 } } })
    vi.runAllTimers()
    expect(place('b')).toEqual(before.b)
    const pending = vi.getTimerCount()
    await button(wrapper, 'Detailed').trigger('click')
    expect(pressed(wrapper, 'Detailed')).toBe('true')
    expect(wrapper.find('.is-switching').exists()).toBe(false)
    expect(vi.getTimerCount()).toBeLessThanOrEqual(pending)
  })

  it('pans the Simple graph live by dragging the background and publishes the camera once, when the drag ends', async () => {
    const wrapper = await web()
    const map = wrapper.get('.atlas-map').element
    const cameras = () => (wrapper.emitted('update:view') ?? []).map(([next]) => (next as AtlasViewState).webCamera)
    const before = cameras().length
    // The pan moves the canvas, not the nodes: its transform carries the camera.
    const place = () => wrapper.get('.atlas-canvas').attributes('style')?.match(/translate\(([-\d.]+)px/)?.[1]
    const start = place()
    for (const [name, x] of [['pointerdown', 400], ['pointermove', 420], ['pointermove', 460]] as const) {
      const event = new MouseEvent(name, { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: 5 })
      Object.defineProperties(event, { pointerId: { value: 7 }, pointerType: { value: 'mouse' } })
      map.dispatchEvent(event)
      await nextTick()
    }
    // The dots moved with the pointer, and the view has not heard of it yet.
    expect(Number(place())).toBeCloseTo(Number(start) + 60, 0)
    expect(cameras().length).toBe(before)
    const up = new MouseEvent('pointerup', { bubbles: true, cancelable: true, button: 0, clientX: 460, clientY: 5 })
    Object.defineProperties(up, { pointerId: { value: 7 }, pointerType: { value: 'mouse' } })
    map.dispatchEvent(up)
    await nextTick()
    expect(cameras().length).toBe(before + 1)
    expect(wrapper.props('view').webCamera).toEqual({ x: -60, y: 0, zoom: 1 })
    expect(Number(place())).toBeCloseTo(Number(start) + 60, 0)
  })

  it('travels between Simple and Detailed with the edges hidden, and announces the switch', async () => {
    vi.useFakeTimers()
    // A Detailed camera, so Detailed shows its map.
    const wrapper = await web({ ...initialView(), camera: { x: 400, y: 300, zoom: 1 } }, false)
    for (const target of ['Detailed', 'Simple', 'Detailed', 'Simple'] as const) {
      await button(wrapper, target).trigger('click')
      expect(wrapper.get('.atlas-map').classes()).toContain('is-switching')
      expect(wrapper.findAll('.atlas-map .atlas-canvas-leaving')).toHaveLength(1)
      expect(wrapper.get('.atlas-feedback[role="status"]').text()).toBe(`Showing the ${target} view`)
      await vi.advanceTimersByTimeAsync(1000)
      expect(wrapper.get('.atlas-map').classes()).not.toContain('is-switching')
      expect(wrapper.findAll('.atlas-map .atlas-canvas-leaving')).toHaveLength(0)
    }
  })

  it('names the Simple encoding: the three dot states, colour, size and the dotted line, and keeps the Detailed legend for Detailed', async () => {
    const wrapper = await web()
    for (const item of ['Filled: earned', 'Ringed: Ready next', 'Pale: Ready', 'Size: the Bloom level you have earned', 'Dotted line: related skills', 'Color means field']) {
      expect(wrapper.get('.map-legend').text()).toContain(item)
    }
    expect(wrapper.text()).not.toContain('Field color identifies membership')
    expect(wrapper.get('.atlas-map').attributes('aria-describedby')).toBe(wrapper.get('.map-help').attributes('id'))
    expect(wrapper.get('.map-help').text()).toContain('arrows move between skills')
    // Where a learner looks first: how the map moves, with no zoom or pan buttons.
    expect(wrapper.get('.map-hint').text()).toBe('Scroll to zoom · Drag to pan · / to search')
    for (const name of ['Zoom in', 'Zoom out', 'Fit', 'Move map left']) expect(() => button(wrapper, name)).toThrow()
    await wrapper.setProps({ view: { ...wrapper.props('view'), camera: { x: 400, y: 300, zoom: 1 } } })
    await button(wrapper, 'Detailed').trigger('click')
    expect(wrapper.text()).toContain('Field color identifies membership')
    expect(wrapper.text()).not.toContain('Ringed: Ready next')
    expect(wrapper.find('.map-legend').exists()).toBe(false)
  })

  it('finds a skill from the search: the popup lists matches, the arrow keys preview one, and Enter jumps to it', async () => {
    const wrapper = await web()
    const input = wrapper.get('input[type="search"]')
    expect(input.attributes('role')).toBe('combobox')
    expect(input.attributes('aria-expanded')).toBe('false')
    await input.trigger('focus')
    await input.setValue('br')
    // A name that starts with the query comes first; each row says its field and state.
    expect(input.attributes('aria-expanded')).toBe('true')
    const options = () => wrapper.findAll('[role="option"]')
    expect(options().map(item => item.find('.result-name').text())).toEqual(['Bridges', 'Algebra'])
    expect(options()[0]!.text()).toContain('math · Ready next')
    // Few matches: each is named on the graph, and none is hidden by fading.
    expect(namedSkills(wrapper)).toEqual(expect.arrayContaining(['a', 'b']))
    expect(fadedSkills(wrapper)).toEqual(['c', 'd', 'e', 'f'])
    await input.trigger('keydown', { key: 'ArrowDown' })
    await input.trigger('keydown', { key: 'ArrowDown' })
    expect(options()[1]!.attributes('aria-selected')).toBe('true')
    expect(input.attributes('aria-activedescendant')).toBe(options()[1]!.attributes('id'))
    // The match the popup rests on is lit like a hovered dot: Algebra with Bridges, and Essays, which goes well with it.
    expect(fadedSkills(wrapper)).toEqual(['c', 'd', 'f'])
    await input.trigger('keydown', { key: 'Enter' })
    await nextTick()
    await nextTick()
    await nextTick()
    const at = webLayout(webGraphFromAtlas(webModel)).get('a')!
    expect(wrapper.props('view')).toMatchObject({ selectedSkillId: 'a', query: '', inspectorCollapsed: false, webCamera: { x: at.x, y: at.y, zoom: 1 } })
    expect(wrapper.find('[role="option"]').exists() && wrapper.get('.search-popup').isVisible()).toBe(false)
    // Focus goes to the dot, so the arrow keys carry on from it.
    expect(document.activeElement).toBe(node(wrapper, W_ALGEBRA).element)
    // Enter on the selected dot opens the skill, as a double click does.
    await node(wrapper, W_ALGEBRA).trigger('keydown', { key: 'Enter' })
    await node(wrapper, W_BRIDGES).trigger('dblclick')
    expect(wrapper.emitted('open-skill')).toEqual([['a'], ['b']])
  })

  it('closes the search popup on Escape, clears the query on the next, and focuses the search on the slash key', async () => {
    const wrapper = await web()
    const input = wrapper.get('input[type="search"]')
    ;(node(wrapper, W_ALGEBRA).element as HTMLElement).focus()
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true }))
    expect(document.activeElement).toBe(input.element)
    await input.setValue('brid')
    expect(input.attributes('aria-expanded')).toBe('true')
    const outside = vi.fn()
    document.body.addEventListener('keydown', outside)
    await input.trigger('keydown', { key: 'Escape' })
    expect(input.attributes('aria-expanded')).toBe('false')
    expect(wrapper.props('view').query).toBe('brid')
    await input.trigger('keydown', { key: 'Escape' })
    expect(wrapper.props('view').query).toBe('')
    // Neither Escape reaches a dialog around the graph.
    expect(outside).not.toHaveBeenCalled()
    document.body.removeEventListener('keydown', outside)
    // A slash typed into the field is text.
    const slash = new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true })
    input.element.dispatchEvent(slash)
    expect(slash.defaultPrevented).toBe(false)
    // With focus outside the graph the key is not this search's: the app-wide search takes it.
    ;(document.activeElement as HTMLElement).blur()
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true }))
    expect(document.activeElement).not.toBe(input.element)
  })

  it('keeps each row of tools to one Tab stop, and puts the inspector straight after the map', async () => {
    const wrapper = await web({ ...initialView(), ...AT_REST, selectedSkillId: 'b' })
    const stops = (selector: string) => wrapper.findAll(`${selector} button`).filter(item => item.attributes('tabindex') === '0').map(item => item.text())
    expect(stops('.atlas-view-switch')).toEqual(['Simple'])
    expect(stops('.web-tools')).toEqual(['Whole graph'])
    expect(stops('.atlas-fields')).toEqual(['All fields'])
    expect(wrapper.get('.atlas-view-switch').attributes('role')).toBe('toolbar')
    // Right moves along the row and wraps; the row keeps the stop where focus was.
    const tools = wrapper.findAll('.web-tools button')
    ;(tools[0]!.element as HTMLElement).focus()
    for (const expected of ['Around selection', 'Names', 'Arrows', 'Related', 'Whole graph']) {
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }))
      expect((document.activeElement as HTMLElement).textContent).toBe(expected)
    }
    await tools[0]!.trigger('keydown', { key: 'End' })
    expect(stops('.web-tools')).toEqual(['Related'])
    // No zoom or pan buttons stand between the map and the inspector, and the full list comes after both.
    const order = [...wrapper.element.querySelectorAll('.atlas-map, .atlas-inspector, .atlas-list')].map(item => item.className.split(' ')[0])
    expect(order).toEqual(['atlas-map', 'atlas-inspector', 'atlas-list'])
    // A relation chosen in the inspector keeps focus there, on the new skill's name.
    const relation = wrapper.findAll('.inspector-relations button').find(item => item.text().startsWith('Calculus'))!
    ;(relation.element as HTMLElement).focus()
    await relation.trigger('click')
    await nextTick()
    expect(wrapper.props('view').selectedSkillId).toBe('c')
    expect(document.activeElement).toBe(wrapper.get('.inspector-content h2').element)
    expect(wrapper.get('.inspector-content h2').text()).toBe('Calculus')
  })
})

describe('Detailed map without zoom or pan buttons', () => {
  it('zooms with the wheel about the pointer and with plus and minus, opens the selected card on Enter, and opens any card on a double click', async () => {
    const wrapper = setup(initialView(), true, null, document.body)
    await button(wrapper, 'Explore Engineering').trigger('click')
    const map = wrapper.get('[role="group"][aria-label="Skill map"]')
    const before = wrapper.props('view').camera!
    const wheel = new WheelEvent('wheel', { bubbles: true, cancelable: true, deltaY: -100 })
    map.element.dispatchEvent(wheel)
    await nextTick()
    // The wheel zooms the map instead of scrolling the page.
    expect(wheel.defaultPrevented).toBe(true)
    expect(wrapper.props('view').camera!.zoom).toBeCloseTo(before.zoom * Math.exp(0.2))
    await map.trigger('keydown', { key: '-' })
    await map.trigger('keydown', { key: '-' })
    expect(wrapper.props('view').camera!.zoom).toBe(1)
    await map.trigger('keydown', { key: '+' })
    expect(wrapper.props('view').camera!.zoom).toBeCloseTo(1.2)
    for (const name of ['Zoom in', 'Zoom out', 'Move map left']) expect(() => button(wrapper, name)).toThrow()
    await button(wrapper, BRIDGES).trigger('click')
    expect(wrapper.emitted('open-skill')).toBeUndefined()
    await button(wrapper, BRIDGES).trigger('keydown', { key: 'Enter' })
    await button(wrapper, BRIDGES).trigger('dblclick')
    expect(wrapper.emitted('open-skill')).toEqual([['b'], ['b']])
  })
})
