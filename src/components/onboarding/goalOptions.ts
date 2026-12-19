// The goal catalogue the onboarding goals step searches: curated templates
// (exams, job roles, school curricula) and taxonomy subjects ("topics").
import type { Goal, GoalTemplate, SubjectInfo } from '@/types'

export type GoalOptionKind = 'exam' | 'job_role' | 'curriculum' | 'topic'
export type GoalFilter = 'all' | GoalOptionKind

export interface GoalOption {
  id: string
  kind: GoalOptionKind
  label: string
  skillCount: number
  template?: GoalTemplate
  subject?: SubjectInfo
}

/** The `source_key` a topic goal is stored under. */
export function topicSourceKey(subjectId: string): string {
  return `subject:${subjectId}`
}

export function goalOptions(templates: GoalTemplate[], subjects: SubjectInfo[]): GoalOption[] {
  return [
    ...templates.map((template) => ({
      id: `${template.kind}:${template.key}`,
      kind: template.kind,
      label: template.label,
      skillCount: template.skill_ids.length,
      template,
    })),
    ...subjects
      .filter((subject) => subject.skill_count > 0)
      .map((subject) => ({
        id: `topic:${subject.id}`,
        kind: 'topic' as const,
        label: subject.name,
        skillCount: subject.skill_count,
        subject,
      })),
  ]
}

/** Young learners choose school work, exams and topics; job roles are left out. */
export function filtersFor(young: boolean): GoalFilter[] {
  return young ? ['all', 'curriculum', 'exam', 'topic'] : ['all', 'exam', 'job_role', 'curriculum', 'topic']
}

function allowed(option: GoalOption, filter: GoalFilter, young: boolean): boolean {
  if (young && option.kind === 'job_role') return false
  return filter === 'all' || option.kind === filter
}

export function matchOptions(options: GoalOption[], filter: GoalFilter, query: string, young: boolean, limit = 8): GoalOption[] {
  const needle = query.trim().toLocaleLowerCase()
  if (!needle) return []
  return options
    .filter((option) => allowed(option, filter, young) && option.label.toLocaleLowerCase().includes(needle))
    .sort((a, b) => Number(!a.label.toLocaleLowerCase().startsWith(needle)) - Number(!b.label.toLocaleLowerCase().startsWith(needle)))
    .slice(0, limit)
}

/** School grade a learner of this age is usually in (Grade 1 at six). */
function gradeFor(age: number | null): number | null {
  return age === null ? null : Math.min(12, Math.max(1, age - 5))
}

/**
 * A short starting list: one of each kind in turn, so no one kind crowds the
 * rest. Young learners see curricula nearest their grade first.
 */
export function suggestedOptions(options: GoalOption[], filter: GoalFilter, young: boolean, age: number | null, limit = 6): GoalOption[] {
  const order: GoalOptionKind[] = young ? ['curriculum', 'topic', 'exam'] : ['job_role', 'exam', 'curriculum', 'topic']
  const grade = gradeFor(age)
  const byKind = new Map(order.map((kind) => {
    const pool = options.filter((option) => option.kind === kind && allowed(option, filter, young))
    if (kind === 'curriculum' && young && grade !== null) {
      const distance = (option: GoalOption) => Math.abs(Number(option.template?.grade ?? 99) - grade)
      pool.sort((a, b) => distance(a) - distance(b))
    }
    pool.sort((a, b) => Number(b.template?.ratified ?? true) - Number(a.template?.ratified ?? true))
    return [kind, pool] as const
  }))
  const picked: GoalOption[] = []
  for (let round = 0; picked.length < limit; round++) {
    const before = picked.length
    for (const kind of order) {
      const next = byKind.get(kind)?.[round]
      if (next && picked.length < limit) picked.push(next)
    }
    if (picked.length === before) break
  }
  return picked
}

/** The catalogue entry a saved goal was made from, if any. */
export function optionForGoal(goal: Goal, options: GoalOption[]): GoalOption | undefined {
  if (!goal.source_key) return undefined
  return options.find((option) =>
    option.kind === 'topic'
      ? goal.kind === 'learning_goal' && option.subject && goal.source_key === topicSourceKey(option.subject.id)
      : goal.kind === option.kind && option.template?.key === goal.source_key)
}
