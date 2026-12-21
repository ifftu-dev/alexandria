<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { LearningPath, LearningStepStatus, GoalAssessmentStep } from '@/types'
import { useSkillBloom } from '@/composables/useSkillBloom'
import { bloomRank } from '@/utils/bloom'
import BloomSteps from './BloomSteps.vue'

const props = defineProps<{
  path: LearningPath
  /** Per-skill assessability, keyed by skill_id. When present, an "Assess"
   *  affordance appears on skills that can be assessed right now, driving the
   *  standalone assessment runner. Absent → no assessment UI (the view's
   *  original behaviour, still used where assessment isn't in scope). */
  assess?: Record<string, GoalAssessmentStep>
}>()

const { t } = useI18n()
const bloom = useSkillBloom()

/** Short, locale-agnostic "in Nd"/"in Nh" until an attempt reopens. */
function cooldownLabel(untilIso: string): string {
  const ms = new Date(untilIso).getTime() - Date.now()
  if (!Number.isFinite(ms) || ms <= 0) return ''
  const hours = Math.ceil(ms / 3_600_000)
  const when = hours >= 24 ? `${Math.ceil(hours / 24)}d` : `${hours}h`
  return t('skills.path.cooldownUntil', { when })
}

function assessFor(skillId: string): GoalAssessmentStep | undefined {
  return props.assess?.[skillId]
}

const statusMeta: Record<LearningStepStatus, { dot: string; label: string; cls: string }> = {
  earned: { dot: '✓', label: t('skills.path.statusEarned'), cls: 'step--earned' },
  available: { dot: '▶', label: t('skills.path.statusAvailable'), cls: 'step--available' },
  locked: { dot: '○', label: t('skills.path.statusLocked'), cls: 'step--locked' },
}
</script>

<template>
  <div>
    <div v-if="path.steps.length === 0" class="text-sm text-muted-foreground">
      {{ $t('skills.path.empty') }}
    </div>

    <ol v-else class="space-y-1.5">
      <li
        v-for="step in path.steps"
        :key="step.skill_id"
        class="step relative isolate"
        :class="statusMeta[step.status].cls"
      >
        <span class="step-dot">{{ statusMeta[step.status].dot }}</span>
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <RouterLink
              class="step-link truncate text-sm font-medium text-foreground"
              :to="`/skills/${encodeURIComponent(step.skill_id)}`"
            >
              {{ step.name }}
            </RouterLink>
            <span v-if="step.is_goal" class="goal-badge">{{ $t('skills.path.goalBadge') }}</span>

            <!-- Assessment affordance, only when the parent supplied a plan. -->
            <RouterLink
              v-if="assessFor(step.skill_id)?.assessable_now"
              class="assess-btn relative z-10 ms-auto"
              :to="`/assessment/${encodeURIComponent(step.skill_id)}`"
            >
              {{ $t('skills.path.assess') }}
            </RouterLink>
            <span
              v-else-if="assessFor(step.skill_id)?.cooldown_until"
              class="ms-auto shrink-0 text-[0.65rem] text-muted-foreground"
            >
              {{ cooldownLabel(assessFor(step.skill_id)!.cooldown_until!) }}
            </span>
            <span
              v-else
              class="ms-auto shrink-0 text-[0.65rem] uppercase tracking-wide text-muted-foreground"
            >
              {{ statusMeta[step.status].label }}
            </span>
          </div>

          <BloomSteps class="mt-1" size="sm" :earned="bloom.earned(step.skill_id)" :aim="bloomRank(step.bloom_level)" />

          <!-- Course recommendations for unproven, unlocked skills -->
          <div
            v-if="step.status === 'available' && step.course_recs.length > 0"
            class="mt-1 flex flex-wrap gap-1.5"
          >
            <RouterLink
              v-for="c in step.course_recs"
              :key="c.id"
              class="course-pill relative z-10"
              :to="`/learn/${encodeURIComponent(c.id)}`"
            >
              {{ c.title }}
            </RouterLink>
          </div>
          <p
            v-else-if="step.status === 'available' && step.course_recs.length === 0"
            class="mt-0.5 text-[0.7rem] text-muted-foreground"
          >
            {{ $t('skills.path.noCourse') }}
          </p>
        </div>
      </li>
    </ol>
  </div>
</template>

<style scoped>
.step {
  display: flex;
  align-items: flex-start;
  gap: 0.6rem;
  padding: 0.4rem 0.5rem;
  border-radius: 0.5rem;
}
.step-link::after {
  content: '';
  position: absolute;
  inset: 0;
  border-radius: 0.5rem;
}
.step-link:hover {
  color: var(--app-primary-ink);
}
.step-link:focus-visible::after {
  outline: 2px solid var(--color-ring);
}
.step--available {
  background: color-mix(in srgb, var(--app-primary) 8%, transparent);
}
.step-dot {
  width: 1.1rem;
  text-align: center;
  font-size: 0.8rem;
  line-height: 1.4;
  flex-shrink: 0;
}
.step--earned .step-dot {
  color: var(--app-success);
}
.step--available .step-dot {
  color: var(--app-primary-ink);
}
.step--locked .step-dot {
  color: var(--app-muted-foreground);
}
.step--locked {
  opacity: 0.6;
}
.goal-badge {
  font-size: 0.6rem;
  font-weight: 600;
  color: var(--app-primary-ink);
  background: color-mix(in srgb, var(--app-primary) 14%, transparent);
  padding: 0.05rem 0.35rem;
  border-radius: 999px;
  flex-shrink: 0;
}
.course-pill {
  font-size: 0.7rem;
  padding: 0.1rem 0.5rem;
  border-radius: 999px;
  background: var(--app-muted);
  color: var(--app-foreground);
  transition: background var(--duration-fast);
}
.course-pill:hover {
  background: color-mix(in srgb, var(--app-primary) 18%, var(--app-muted));
}
.assess-btn {
  flex-shrink: 0;
  font-size: 0.65rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  padding: 0.12rem 0.55rem;
  border-radius: 999px;
  color: var(--app-primary-foreground, #fff);
  background: var(--app-primary);
  transition: filter var(--duration-fast);
}
.assess-btn:hover {
  filter: brightness(1.08);
}
</style>
