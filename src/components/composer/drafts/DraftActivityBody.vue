<script setup lang="ts">
// A plugin activity waiting for review: what learners get, then the sample
// answers the plugin's own check was run on.
import { AppInput } from '@/components/ui'
import { useI18n } from 'vue-i18n'
import ActivityFields from './ActivityFields.vue'
import type { FieldSchema, FieldValue, WriteBrief } from './activityFields'
import type { DraftActivity } from '@/types'

const props = defineProps<{ value: DraftActivity; brief: WriteBrief; editing: boolean }>()
const emit = defineEmits<{ 'update:value': [value: DraftActivity] }>()
const { t } = useI18n()
const schema = props.brief.guide.content_schema as FieldSchema
const answer = props.brief.guide.answer_schema as FieldSchema | undefined
const change = (part: Partial<DraftActivity>) => emit('update:value', { ...props.value, ...part })
</script>

<template>
  <div class="space-y-4" data-draft-body="activity">
    <AppInput v-if="editing" :model-value="value.title" :label="t('instructor.studio.drafts.activity.fields.title')" :maxlength="120" @update:model-value="title => change({ title: String(title) })" />
    <h3 v-else class="text-sm font-semibold">{{ value.title }}</h3>
    <ActivityFields name="content" :schema="schema" :value="value.content as FieldValue" :editing="editing" @update:value="content => change({ content })" />
    <template v-if="answer && value.right !== undefined && value.wrong !== undefined">
      <p v-if="!editing" class="rounded-lg bg-success/10 p-3 text-sm" data-activity-checked>{{ t('instructor.studio.drafts.activity.checked') }}</p>
      <details :open="editing" class="rounded-lg border border-border p-3">
        <summary class="cursor-pointer text-sm">{{ t('instructor.studio.drafts.activity.samples') }}</summary>
        <div class="mt-3 grid gap-4 sm:grid-cols-2">
          <section v-for="side in (['right', 'wrong'] as const)" :key="side" class="min-w-0 space-y-2">
            <h4 class="text-xs font-semibold">{{ t(`instructor.studio.drafts.activity.${side}`) }}</h4>
            <ActivityFields name="answer" :schema="answer" :value="value[side] as FieldValue" :editing="editing" @update:value="next => change({ [side]: next })" />
          </section>
        </div>
      </details>
    </template>
  </div>
</template>
