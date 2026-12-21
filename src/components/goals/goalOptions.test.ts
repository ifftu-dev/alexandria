import { describe, expect, it } from 'vitest'
import type { Goal, GoalTemplate, SubjectInfo } from '@/types'
import { ageFromBirthdate, filtersFor, goalOptions, isYoungAge, matchOptions, optionForGoal, suggestedOptions, topicSourceKey } from './goalOptions'

const template = (kind: GoalTemplate['kind'], key: string, label: string, grade?: string): GoalTemplate => ({
  id: `gt_${key}`, kind, key, label, grade, board: grade ? 'CBSE' : undefined, skill_ids: ['a', 'b'], ratified: true,
})
const subject = (id: string, name: string, skillCount = 4): SubjectInfo => ({
  id, name, description: null, subject_field_id: null, subject_field_name: null, skill_count: skillCount, created_at: null,
})

const options = goalOptions(
  [
    template('job_role', 'frontend_engineer', 'Frontend Engineer'),
    template('job_role', 'backend_engineer', 'Backend Engineer'),
    template('exam', 'gate_cse', 'GATE — Computer Science'),
    template('curriculum', 'cbse.grade12', 'CBSE — Grade 12', '12'),
    template('curriculum', 'cbse.grade10', 'CBSE — Grade 10', '10'),
  ],
  [subject('sub_algebra', 'Algebra'), subject('sub_empty', 'Empty', 0)],
)

describe('goal options', () => {
  it('lists templates and the subjects that hold skills', () => {
    expect(options.map((option) => option.id)).toEqual([
      'job_role:frontend_engineer', 'job_role:backend_engineer', 'exam:gate_cse',
      'curriculum:cbse.grade12', 'curriculum:cbse.grade10', 'topic:sub_algebra',
    ])
  })

  it('keeps job roles away from young learners', () => {
    expect(filtersFor(true)).not.toContain('job_role')
    expect(matchOptions(options, 'all', 'engineer', true)).toEqual([])
    expect(matchOptions(options, 'all', 'engineer', false).map((option) => option.label)).toEqual(['Frontend Engineer', 'Backend Engineer'])
  })

  it('matches by name within the chosen type, prefix matches first', () => {
    expect(matchOptions(options, 'curriculum', 'cbse', false)).toHaveLength(2)
    expect(matchOptions(options, 'exam', 'cbse', false)).toEqual([])
    expect(matchOptions(options, 'all', 'alg', false).map((option) => option.kind)).toEqual(['topic'])
    expect(matchOptions(options, 'all', '  ', false)).toEqual([])
  })

  it('suggests one of each kind in turn', () => {
    expect(suggestedOptions(options, 'all', false, 30, 4).map((option) => option.kind)).toEqual(['job_role', 'exam', 'curriculum', 'topic'])
  })

  it('suggests the curriculum nearest a young learner’s grade first', () => {
    // Fifteen is about Grade 10.
    expect(suggestedOptions(options, 'curriculum', true, 15)[0]?.label).toBe('CBSE — Grade 10')
  })

  it('finds the option a saved goal came from', () => {
    const goal = (kind: Goal['kind'], sourceKey: string): Goal => ({ id: 'g', label: 'x', goal_skill_ids: ['a'], created_at: '', kind, source_key: sourceKey })
    expect(optionForGoal(goal('exam', 'gate_cse'), options)?.id).toBe('exam:gate_cse')
    expect(optionForGoal(goal('learning_goal', topicSourceKey('sub_algebra')), options)?.id).toBe('topic:sub_algebra')
    expect(optionForGoal(goal('job_role', 'gate_cse'), options)).toBeUndefined()
  })

  it('reads an age from a stored birthdate and marks under-13s young', () => {
    const now = new Date('2026-03-08T12:00:00Z')
    expect(ageFromBirthdate('2014-03-08', now)).toBe(12)
    expect(ageFromBirthdate('2013-03-08', now)).toBe(13)
    expect(ageFromBirthdate('2013-03-09', now)).toBe(12)
    expect(ageFromBirthdate(null, now)).toBeNull()
    expect(ageFromBirthdate('03/08/2013', now)).toBeNull()
    expect(isYoungAge(12)).toBe(true)
    expect(isYoungAge(13)).toBe(false)
    expect(isYoungAge(null)).toBe(false)
  })
})
