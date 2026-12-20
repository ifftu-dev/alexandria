<script setup lang="ts">
/**
 * The learning plan from received feedback (spec area 7), worked out on this
 * device: partly and not-shown criteria are proposed as skills to learn, met
 * ones are listed as strengths and propose nothing. The learner removes any
 * skill, picks the opening's goal (when one exists) or a new goal, and
 * nothing is added before they accept.
 */
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppModal, EmptyState } from '@/components/ui'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import { useApplications } from '@/composables/useApplications'
import { useGoals } from '@/composables/useGoals'
import { openingKey } from '@/composables/useOpportunities'
import { useSkillPortfolio } from '@/composables/useSkillPortfolio'
import type { Application, LearningPlan, LearningProposal } from '@/types'

const props = defineProps<{ open: boolean; application: Application }>()
const emit = defineEmits<{ close: []; made: [] }>()

const { t } = useI18n()
const api = useApplications()
const goals = useGoals()
const portfolio = useSkillPortfolio()

const plan = ref<LearningPlan | null>(null)
const removed = ref<Set<string>>(new Set())
const target = ref<'opening' | 'new'>('new')
const name = ref('')
const busy = ref(false)
const failed = ref(false)

const openingGoal = computed(() => goals.goalForOpening(openingKey(props.application)))
const toLearn = computed(() => (plan.value?.proposals ?? []).filter((p) => p.action === 'learn' && !removed.value.has(p.skill_id)))
const strengths = computed(() => (plan.value?.proposals ?? []).filter((p) => p.action === 'strength'))
const onlyStrengths = computed(() => !!plan.value && !plan.value.proposals.some((p) => p.action === 'learn'))

watch(() => props.open, async (open) => {
  if (!open) return
  plan.value = null
  removed.value = new Set()
  failed.value = false
  target.value = openingGoal.value ? 'opening' : 'new'
  name.value = t('hiring.plan.newGoalName', { role: props.application.title })
  try {
    plan.value = await api.learningPlan(props.application.id)
  } catch {
    failed.value = true
  }
}, { immediate: true })

const known = (id: string) => portfolio.skillName(id) !== id
const label = (p: LearningProposal) => (known(p.skill_id) ? portfolio.skillName(p.skill_id) : p.skill_id)
function held(id: string): number | null {
  const state = portfolio.derived.value.find((s) => s.skill_id === id)
  return state ? portfolio.earnedRank(state) : null
}

function remove(id: string) {
  removed.value = new Set([...removed.value, id])
}

async function accept() {
  if (busy.value || !toLearn.value.length) return
  busy.value = true
  failed.value = false
  const skills = toLearn.value.map((p) => p.skill_id)
  try {
    const goal = openingGoal.value
    if (target.value === 'opening' && goal) {
      await goals.updateGoal(goal.id, { goalSkillIds: [...new Set([...goal.goal_skill_ids, ...skills])] })
    } else {
      await goals.addGoal({ label: name.value.trim() || t('hiring.plan.newGoalName', { role: props.application.title }), goalSkillIds: skills, kind: 'learning_goal' })
    }
    await api.learningPlanMade(props.application.id)
    emit('made')
    emit('close')
  } catch {
    failed.value = true
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <AppModal :open="open" phone-sheet max-width="32rem" :title="t('hiring.plan.title')" @close="emit('close')">
    <div class="space-y-4" data-testid="learning-plan">
      <p v-if="!plan && !failed" class="text-sm text-muted-foreground">{{ t('common.actions.loading') }}</p>
      <EmptyState v-else-if="onlyStrengths" illustration="award" :title="t('hiring.plan.allMet')" :description="t('hiring.plan.allMetBody')" />
      <section v-else-if="plan" class="space-y-2">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('hiring.plan.toLearn', { count: toLearn.length }) }}</h3>
        <ul v-if="toLearn.length" class="plan-list divide-y divide-border rounded-lg border border-border">
          <li v-for="p in toLearn" :key="p.skill_id" class="flex items-center gap-3 ps-3" data-testid="plan-skill">
            <span class="min-w-0 flex-1 py-2.5">
              <span class="block text-sm font-medium text-foreground" dir="auto">{{ label(p) }}</span>
              <span class="block text-xs text-muted-foreground">{{ t(`hiring.plan.inInterview.${p.result}`) }}</span>
              <BloomSteps class="mt-1" :earned="held(p.skill_id)" :aim="p.asked_level" size="sm" />
            </span>
            <button type="button" class="grid h-11 w-11 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-muted/50" :aria-label="t('hiring.plan.remove', { skill: label(p) })" @click="remove(p.skill_id)">
              <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" /></svg>
            </button>
          </li>
        </ul>
        <p v-else class="text-sm text-muted-foreground">{{ t('hiring.plan.allRemoved') }}</p>
      </section>

      <section v-if="strengths.length" class="space-y-2">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('hiring.plan.strengths') }}</h3>
        <div class="flex flex-wrap gap-1.5">
          <span v-for="p in strengths" :key="p.skill_id" class="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-1 text-xs font-medium text-success-text" dir="auto">✓ {{ label(p) }}</span>
        </div>
      </section>

      <fieldset v-if="plan && !onlyStrengths && toLearn.length" class="min-w-0 space-y-2 max-md:space-y-0">
        <legend class="mb-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('hiring.plan.addTo') }}</legend>
        <label v-if="openingGoal" class="plan-choice flex min-h-11 cursor-pointer items-start gap-3 rounded-lg border px-3 py-2.5" :class="target === 'opening' ? 'border-primary bg-primary/5' : 'border-border'">
          <input v-model="target" type="radio" value="opening" name="plan-target" class="mt-1 h-4 w-4 accent-[var(--app-primary)]">
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-medium text-foreground">{{ t('hiring.plan.openingGoal') }}</span>
            <span class="block truncate text-xs text-muted-foreground" dir="auto">{{ openingGoal.label }}</span>
          </span>
        </label>
        <label class="plan-choice flex min-h-11 cursor-pointer items-start gap-3 rounded-lg border px-3 py-2.5" :class="target === 'new' ? 'border-primary bg-primary/5' : 'border-border'">
          <input v-model="target" type="radio" value="new" name="plan-target" class="mt-1 h-4 w-4 accent-[var(--app-primary)]">
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-medium text-foreground">{{ t('hiring.plan.newGoal') }}</span>
            <AppInput v-if="target === 'new'" v-model="name" class="mt-2" :label="t('hiring.plan.goalName')" :maxlength="120" />
            <span v-else class="block text-xs text-muted-foreground" dir="auto">“{{ name }}”</span>
          </span>
        </label>
      </fieldset>
      <p class="text-xs text-muted-foreground">{{ t('hiring.plan.private', { org: application.organisation }) }}</p>
      <p v-if="failed" role="alert" class="text-sm text-error">{{ t('hiring.plan.failed') }}</p>
    </div>
    <template #footer>
      <div class="sheet-actions flex justify-end gap-2">
        <AppButton v-if="onlyStrengths || failed && !plan" class="max-md:min-h-11" @click="emit('close')">{{ t('hiring.plan.done') }}</AppButton>
        <template v-else>
          <AppButton class="max-md:min-h-11" variant="ghost" @click="emit('close')">{{ t('hiring.plan.discard') }}</AppButton>
          <AppButton class="max-md:min-h-11" :disabled="!toLearn.length" :loading="busy" data-testid="plan-accept" @click="accept">{{ t('hiring.plan.add', { count: toLearn.length }, toLearn.length) }}</AppButton>
        </template>
      </div>
    </template>
  </AppModal>
</template>

<style scoped>
@media (max-width: 767px) {
  .plan-list { border-width: 0; border-radius: 0; }
  .plan-list > li { padding-inline-start: 0; }
  .plan-choice { border-width: 0; border-radius: 0; background: transparent; padding-inline: 0; }
  .sheet-actions { flex-direction: column-reverse; }
  .sheet-actions > * { width: 100%; min-height: 44px; }
}
</style>
