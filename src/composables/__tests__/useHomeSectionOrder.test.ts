import { describe, expect, it } from 'vitest'
import { defaultHomeSectionOrder, resolveHomeSectionOrder } from '../useHomeSectionOrder'

describe('Home section order', () => {
  const defaults = defaultHomeSectionOrder(['continue_learning', 'upcoming_deadlines', 'skill_progress'])

  it('pairs the highlights and retains the original section order afterwards', () => {
    expect(defaults).toEqual([
      'metrics', 'hero', 'interviews', 'goals', 'courses', 'tutorials', 'skill_graph',
      'review_inbox', 'family_planner', 'automation_reminders',
    ])
    expect(resolveHomeSectionOrder([], defaults)).toEqual(defaults)
  })

  it('prioritizes resume and courses on mobile without removing tutorials or overriding saved layouts', () => {
    const mobile = defaultHomeSectionOrder(['continue_learning', 'upcoming_deadlines', 'skill_progress'], true)
    expect(mobile.slice(0, 4)).toEqual(['interviews', 'hero', 'courses', 'tutorials'])
    expect([...mobile].sort()).toEqual([...defaults].sort())
    expect(resolveHomeSectionOrder(['tutorials', 'metrics'], mobile).slice(0, 2)).toEqual(['tutorials', 'metrics'])
  })

  it('keeps saved hidden sections in place, de-duplicates entries, and appends absent sections', () => {
    const saved = ['tutorials', 'review_inbox', 'retired_section', 'tutorials', 'hero']
    expect(resolveHomeSectionOrder(saved, defaults)).toEqual([
      'tutorials', 'review_inbox', 'hero', 'metrics', 'interviews', 'goals', 'courses',
      'skill_graph', 'family_planner', 'automation_reminders',
    ])
    expect(resolveHomeSectionOrder({}, defaults)).toEqual(defaults)
  })
})
