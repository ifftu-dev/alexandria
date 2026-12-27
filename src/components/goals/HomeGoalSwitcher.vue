<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import GoalBadge from '@/components/goals/GoalBadge.vue'
import { resolveGoalBadge } from '@/utils/goalBadge'
import type { Goal } from '@/types'

const props = defineProps<{ goals: readonly Goal[]; stacked?: boolean }>()
const emit = defineEmits<{ add: []; chosen: [] }>()
/** The chosen goal, or null for every goal. */
const selected = defineModel<string | null>({ required: true })
const { t } = useI18n()

function moveFocus(event: KeyboardEvent) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
  const strip = event.currentTarget as HTMLElement
  const buttons = [...strip.querySelectorAll<HTMLButtonElement>('button')]
  const at = buttons.findIndex(button => button === document.activeElement)
  if (at < 0) return
  const forward = getComputedStyle(strip).direction === 'rtl' ? 'ArrowLeft' : 'ArrowRight'
  let to: number
  if (event.key === 'Home') to = 0
  else if (event.key === 'End') to = buttons.length - 1
  else if (props.stacked && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
    to = at + (event.key === 'ArrowDown' ? 1 : -1)
  }
  else if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') to = at + (event.key === forward ? 1 : -1)
  else return
  event.preventDefault()
  buttons[to]?.focus()
}
</script>

<template>
  <div class="goal-switcher scrollbar-thin" :class="{ 'goal-switcher--stacked': stacked }" role="group" :aria-label="t('dashboard.home.goals.choose')" data-testid="home-goal-switcher" @keydown="moveFocus">
    <button type="button" class="goal-choice pressable" :aria-pressed="selected === null" data-testid="home-goal-all" @click="selected = null; emit('chosen')">
      {{ t('dashboard.home.goals.all') }}
    </button>
    <button
      v-for="goal in goals"
      :key="goal.id"
      type="button"
      class="goal-choice pressable *:pointer-events-none"
      :aria-pressed="selected === goal.id"
      :title="goal.label"
      :data-testid="`home-goal-${goal.id}`"
      @click="selected = goal.id; emit('chosen')"
    >
      <GoalBadge :badge="resolveGoalBadge(goal.id, goal.badge)" class="size-6 shrink-0" />
      <span class="truncate">{{ goal.label }}</span>
    </button>
    <button type="button" class="goal-choice goal-choice--add pressable" @click="emit('add')">
      <span aria-hidden="true">+</span>{{ t('dashboard.home.goals.add') }}
    </button>
  </div>
</template>

<style scoped>
.goal-switcher {
  display: flex;
  gap: 0.5rem;
  overflow-x: auto;
  margin-inline: -1rem;
  margin-block-end: 0.75rem;
  padding: 0.25rem 1rem;
  scroll-padding-inline: 1rem;
}
@media (max-width: 767px) {
  .goal-switcher { scrollbar-width: none; }
}
@media (min-width: 640px) {
  .goal-switcher { margin-inline: -0.25rem; padding-inline: 0.25rem; scroll-padding-inline: 0.25rem; }
}
.goal-choice {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 0.5rem;
  max-width: min(16rem, 70vw);
  min-height: 2.75rem;
  padding-inline: 0.875rem;
  border: 1px solid var(--app-border);
  border-radius: 0.75rem;
  background: var(--app-card);
  color: var(--app-muted-foreground);
  font-size: 0.8125rem;
  font-weight: 550;
  white-space: nowrap;
}
.goal-choice:hover { color: var(--app-foreground); background: var(--app-muted); }
.goal-choice[aria-pressed="true"] {
  border-color: var(--app-primary);
  background: color-mix(in srgb, var(--app-primary) 12%, var(--app-card));
  color: var(--app-primary-text);
}
.goal-choice--add { border-style: dashed; background: transparent; }
.goal-choice:focus-visible {
  outline: 2px solid var(--app-ring, var(--app-primary));
  outline-offset: 1px;
}
.goal-switcher--stacked { flex-direction: column; align-items: stretch; margin: 0; }
.goal-switcher--stacked .goal-choice { justify-content: flex-start; max-width: 100%; width: 100%; min-height: 44px; }
</style>
