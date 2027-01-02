<script setup lang="ts">
// Activities suggested for a lesson. Each can be reworded before it is written.
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppTextarea } from '@/components/ui'
import { activityKey } from './activityFields'
import type { DraftBrief, DraftPlan } from '@/types'

const props = defineProps<{ value: DraftPlan; brief: Extract<DraftBrief, { step: 'plan' }>; destination: string; writing: number | null }>()
const emit = defineEmits<{ write: [index: number, activity: string, goal: string] }>()
const { t, te } = useI18n()
const goals = ref<string[]>([])
watch(() => props.value, plan => { goals.value = plan.suggestions.map(item => item.tests) }, { immediate: true })

function name(activity: string): string {
  const key = `instructor.studio.drafts.activity.names.${activityKey(activity)}`
  if (te(key) || te(key, 'en')) return t(key)
  return props.brief.choices.find(choice => choice.activity === activity)?.name ?? activity
}
</script>

<template>
  <div class="space-y-3" data-draft-body="activity_plan">
    <ol class="space-y-3">
      <li v-for="(item, index) in value.suggestions" :key="index" class="space-y-3 rounded-lg border border-border p-3" data-plan-suggestion>
        <div>
          <h3 class="text-sm font-semibold">{{ name(item.activity) }}</h3>
          <p class="mt-1 text-sm text-muted-foreground">{{ item.why }}</p>
        </div>
        <AppTextarea :model-value="goals[index] ?? ''" :label="t('instructor.studio.drafts.activity.goal')" :rows="2" :maxlength="600" @update:model-value="text => { goals[index] = text }" />
        <AppButton type="button" size="sm" :loading="writing === index" :disabled="writing !== null || !goals[index]?.trim()" @click="emit('write', index, item.activity, goals[index]!)">
          {{ t('instructor.studio.drafts.activity.write') }}
        </AppButton>
      </li>
    </ol>
    <p class="text-xs text-muted-foreground" data-draft-destination>{{ destination }}</p>
  </div>
</template>
