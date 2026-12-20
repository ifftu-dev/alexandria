<script setup lang="ts">
// A round's timed agenda as one compact list: each item with its minutes as
// text and, for an item that probes a skill, the level the panel probes on
// the shared Bloom steps. The candidate's own question time closes the list,
// tinted. Competencies are named; the panel's questions never are.
// `live`: in the call's side panel, where the item under way is marked.
import { computed } from 'vue'
import type { InterviewAgenda } from '@/types'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import { AppButton } from '@/components/ui'
import { currentItem } from '@/utils/interviewBooking'

const props = defineProps<{
  agenda: InterviewAgenda | null
  loading?: boolean
  error?: boolean
  live?: boolean
  /** Minutes since the call started, for the item under way. */
  elapsedMinutes?: number | null
}>()
const emit = defineEmits<{ retry: [] }>()

const now = computed(() => props.live && props.agenda && props.elapsedMinutes != null
  ? currentItem(props.agenda.items.map(item => item.minutes), props.elapsedMinutes)
  : null)
</script>

<template>
  <section :class="live ? 'p-3' : ''" data-agenda aria-labelledby="interview-agenda-title">
    <div class="mb-2 flex items-baseline justify-between gap-2">
      <h2 id="interview-agenda-title" class="text-sm font-semibold text-foreground">{{ $t('interviewBooking.agenda.title') }}</h2>
      <span v-if="agenda?.items.length" class="text-xs tabular-nums text-muted-foreground">{{ $t('interviewBooking.agenda.minutes', { minutes: agenda.total_minutes }) }}</span>
    </div>
    <p v-if="loading && !agenda" class="text-sm text-muted-foreground" role="status">{{ $t('common.actions.loading') }}</p>
    <div v-else-if="error && !agenda" class="flex flex-wrap items-center gap-2">
      <p class="min-w-0 flex-1 text-sm text-muted-foreground" role="status">{{ $t('interviewBooking.agenda.loadError') }}</p>
      <AppButton class="max-md:min-h-11" size="sm" variant="ghost" @click="emit('retry')">{{ $t('common.actions.retry') }}</AppButton>
    </div>
    <p v-else-if="agenda && !agenda.items.length" class="text-sm text-muted-foreground">{{ $t('interviewBooking.agenda.notSet') }}</p>
    <template v-else-if="agenda">
      <ol class="space-y-1">
        <li v-for="(item, index) in agenda.items" :key="index" class="agenda-item rounded-lg px-2.5 py-2"
          :class="{ 'is-now': now?.index === index, 'is-yours': item.kind === 'candidate_questions' }"
          :aria-current="now?.index === index ? 'step' : undefined">
          <div class="flex items-center gap-2">
            <span class="agenda-title min-w-0 flex-1 truncate text-sm text-foreground">
              {{ item.kind === 'candidate_questions' ? $t('interviewBooking.agenda.yourQuestions') : item.title || $t('interviewBooking.agenda.untitled') }}
            </span>
            <span class="agenda-minutes shrink-0 text-xs tabular-nums text-muted-foreground">
              {{ now?.index === index ? $t('interviewBooking.agenda.current', { elapsed: now.into, minutes: item.minutes }) : $t('interviewBooking.agenda.minutes', { minutes: item.minutes }) }}
            </span>
          </div>
          <BloomSteps v-if="item.probe_bloom !== null" class="mt-1" :earned="item.probe_bloom" size="sm" probe />
        </li>
      </ol>
      <p class="mt-2 text-xs text-muted-foreground">{{ $t('interviewBooking.agenda.note') }}</p>
    </template>
  </section>
</template>

<style scoped>
.is-yours { background: color-mix(in srgb, var(--app-success) 8%, transparent); }
.is-now { background: color-mix(in srgb, var(--app-primary) 10%, transparent); }
.is-now .agenda-title { font-weight: 600; color: var(--app-primary-text); }
.is-now .agenda-minutes { font-weight: 500; color: var(--app-primary-text); }
</style>
