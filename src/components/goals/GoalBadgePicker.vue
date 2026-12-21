<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { AppButton, AppModal } from '@/components/ui'
import GoalBadge from './GoalBadge.vue'
import { useGoals } from '@/composables/useGoals'
import { useSettings } from '@/composables/useSettings'
import { generateGoalBadges, goalBadgeFamilies, resolveGoalBadge } from '@/utils/goalBadge'
import type { GoalBadgeChoice } from '@/types'

const props = defineProps<{ goalId: string }>()
const { goals, updateGoal } = useGoals()
const { cacheGeneration } = useSettings()
const goal = computed(() => goals.value.find(({ id }) => id === props.goalId))
const draft = ref<GoalBadgeChoice | null>(null)
const variants = ref<GoalBadgeChoice[]>([])
const saving = ref(false)
const saveFailed = ref(false)
let session = 0

function isSelected(choice: GoalBadgeChoice) {
  return draft.value?.family === choice.family && draft.value.seed === choice.seed
}

function shuffle() {
  variants.value = generateGoalBadges()
}

function open() {
  if (!goal.value || saving.value) return
  saveFailed.value = false
  draft.value = resolveGoalBadge(goal.value.id, goal.value.badge)
  shuffle()
}

function reset() {
  session++
  draft.value = null
  saving.value = false
  saveFailed.value = false
}

function close() {
  if (!saving.value) reset()
}

watch([cacheGeneration, () => goal.value?.id], reset, { flush: 'sync' })

async function save() {
  if (!draft.value || saving.value || !goal.value) return
  const currentSession = session
  saving.value = true
  saveFailed.value = false
  try {
    if (!await updateGoal(goal.value.id, { badge: draft.value })) throw new Error('Goal unavailable')
    if (session === currentSession) reset()
  } catch {
    if (session === currentSession) saveFailed.value = true
  } finally {
    if (session === currentSession) saving.value = false
  }
}
</script>

<template>
  <slot v-if="goal" name="trigger" :open="open">
    <AppButton variant="outline" size="sm" class="min-h-11" @click="open">
      {{ $t('goals.badge.choose') }}
    </AppButton>
  </slot>
  <AppModal :open="draft !== null" :title="$t('goals.badge.choose')" max-width="28rem" phone-sheet @close="close">
    <div v-if="draft" class="flex items-center justify-between gap-2 border-b border-border pb-2">
      <div class="flex min-w-0 items-center gap-2" aria-live="polite" data-testid="goal-badge-preview">
        <GoalBadge :badge="draft" class="size-14 shrink-0" />
        <div>
          <p class="text-xs text-muted-foreground">{{ $t('goals.badge.selected') }}</p>
          <p class="text-sm font-semibold">{{ $t(`goals.badge.${draft.family}`) }}</p>
        </div>
      </div>
      <AppButton variant="outline" size="sm" class="min-h-11" :disabled="saving" @click="shuffle">
        {{ $t('goals.badge.shuffle') }}
      </AppButton>
    </div>

    <fieldset v-for="family in goalBadgeFamilies" :key="family" class="mt-3 min-w-0">
      <legend class="text-sm font-semibold">{{ $t(`goals.badge.${family}`) }}</legend>
      <div class="grid grid-cols-3 justify-items-center gap-2">
        <button
          v-for="(variant, index) in variants.filter(choice => choice.family === family)"
          :key="index"
          type="button"
          class="pressable relative grid w-full max-w-20 place-items-center rounded-md focus-visible:outline-2 focus-visible:outline-primary *:pointer-events-none"
          :aria-label="$t('goals.badge.variant', { family: $t(`goals.badge.${family}`), number: index + 1 })"
          :aria-pressed="isSelected(variant)"
          :disabled="saving"
          @click="draft = variant"
        >
          <GoalBadge :badge="variant" class="size-16" />
          <svg v-if="isSelected(variant)" viewBox="0 0 18 18" class="absolute end-0 bottom-0 size-5" aria-hidden="true">
            <circle cx="9" cy="9" r="8" fill="#202133" />
            <path d="m5 9 3 3 5-6" fill="none" stroke="#fff8e7" stroke-width="2" />
          </svg>
        </button>
      </div>
    </fieldset>
    <p v-if="saveFailed" role="alert" class="mt-3 text-sm text-destructive">{{ $t('goals.badge.saveError') }}</p>

    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <AppButton variant="outline" size="sm" class="min-h-11" :disabled="saving" @click="close">
          {{ $t('common.actions.cancel') }}
        </AppButton>
        <AppButton size="sm" class="min-h-11" :disabled="saving" @click="save">
          {{ $t('common.actions.save') }}
        </AppButton>
      </div>
    </template>
  </AppModal>
</template>
