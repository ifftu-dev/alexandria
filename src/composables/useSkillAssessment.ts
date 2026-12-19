import { computed, ref, watch } from 'vue'
import { useAssessment } from '@/composables/useAssessment'
import type { GoalAssessmentStep } from '@/types'

/**
 * Whether a skill has an assessment the learner could take, so a call to
 * action can offer the assessment itself or fall back to finding a course.
 * An earned skill can still be assessed again to move up a level.
 */
export function useSkillAssessment(skillId: () => string | null | undefined) {
  const step = ref<GoalAssessmentStep | null>(null)
  watch(skillId, async (id, _old, onCleanup) => {
    let stale = false
    onCleanup(() => { stale = true })
    step.value = null
    if (!id) return
    try {
      const plan = await useAssessment().planGoal([id])
      if (!stale) step.value = plan.steps.find(entry => entry.skill_id === id) ?? null
    } catch { /* No plan reads as no assessment: the course route still works. */ }
  }, { immediate: true })
  return {
    canAssess: computed(() => !!step.value?.has_assessment && !step.value.cooldown_until),
  }
}
