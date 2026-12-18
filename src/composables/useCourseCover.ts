import { useLocalApi } from '@/composables/useLocalApi'
import type { SkillInfo, SubjectFieldInfo } from '@/types'

/**
 * The subject field a course draws its cover colour from: the field most of
 * its skills belong to, as an atlas slot (`--atlas-field-<slot>`). Null when
 * the course has no skills in a placed field yet.
 */
export function useCourseCover() {
  const { invoke } = useLocalApi()

  async function fieldSlot(skillIds: readonly string[]): Promise<number | null> {
    if (!skillIds.length) return null
    const [skills, fields] = await Promise.all([
      invoke<SkillInfo[]>('list_skills', {}),
      invoke<SubjectFieldInfo[]>('list_subject_fields'),
    ])
    const wanted = new Set(skillIds)
    const counts = new Map<string, number>()
    for (const skill of skills) {
      if (wanted.has(skill.id) && skill.subject_field_id) counts.set(skill.subject_field_id, (counts.get(skill.subject_field_id) ?? 0) + 1)
    }
    const ranked = [...counts].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))
    for (const [fieldId] of ranked) {
      const slot = fields.find(field => field.id === fieldId)?.atlas_slot
      if (typeof slot === 'number') return slot
    }
    return null
  }

  return { fieldSlot }
}
