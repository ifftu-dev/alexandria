<script setup lang="ts">
// The body of a practice quiz draft in the review panel: read-only while the
// author reviews it, editable fields after Edit.
import { nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppTextarea } from '@/components/ui'
import type { DraftQuiz } from '@/types'

const props = defineProps<{ value: DraftQuiz; editing: boolean }>()
const emit = defineEmits<{ 'update:value': [value: DraftQuiz] }>()
const { t } = useI18n()
const MAX_QUESTIONS = 10
const MIN_OPTIONS = 2
const MAX_OPTIONS = 6
const root = ref<HTMLElement | null>(null)

function update(change: (next: DraftQuiz) => void) {
  const next: DraftQuiz = {
    questions: props.value.questions.map(q => ({
      question: q.question,
      options: [...q.options],
      correct_index: q.correct_index,
    })),
  }
  change(next)
  emit('update:value', next)
}

function removeOption(qIndex: number, oIndex: number) {
  update(next => {
    const q = next.questions[qIndex]
    if (!q || q.options.length <= MIN_OPTIONS) return
    q.options.splice(oIndex, 1)
    if (q.correct_index >= q.options.length) q.correct_index = q.options.length - 1
    else if (q.correct_index > oIndex) q.correct_index -= 1
  })
}

watch(() => props.editing, async (editing) => {
  if (!editing) return
  await nextTick()
  root.value?.querySelector<HTMLTextAreaElement>('textarea')?.focus()
})
</script>

<template>
  <div ref="root" class="space-y-4" data-draft-body="quiz">
    <template v-if="!editing">
      <ol class="space-y-3">
        <li
          v-for="(item, qIndex) in value.questions"
          :key="qIndex"
          class="rounded-lg border border-border p-3 space-y-2"
          data-draft-question
        >
          <p class="text-sm font-medium break-words">
            <span class="me-1.5 text-muted-foreground">{{ qIndex + 1 }}.</span>
            <span>{{ item.question }}</span>
          </p>
          <ul class="space-y-1.5 text-sm">
            <li
              v-for="(option, oIndex) in item.options"
              :key="oIndex"
              class="flex flex-wrap items-center gap-2 rounded-md px-2.5 py-1.5"
              :class="oIndex === item.correct_index ? 'bg-success/10 text-foreground font-medium' : 'text-muted-foreground'"
              :data-draft-option-correct="oIndex === item.correct_index ? 'true' : undefined"
            >
              <span class="break-words min-w-0 flex-1">{{ option }}</span>
              <span
                v-if="oIndex === item.correct_index"
                class="rounded-full bg-success/15 px-2 py-0.5 text-xs font-medium text-success-text shrink-0"
              >
                {{ t('instructor.studio.drafts.correctOption') }}
              </span>
            </li>
          </ul>
        </li>
      </ol>
    </template>
    <template v-else>
      <div class="space-y-4">
        <fieldset
          v-for="(item, qIndex) in value.questions"
          :key="qIndex"
          class="space-y-3 rounded-lg border border-border p-3"
          data-draft-question-edit
        >
          <div class="flex items-center justify-between gap-2">
            <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
              {{ t('instructor.studio.drafts.questionNumber', { number: qIndex + 1 }) }}
            </legend>
            <AppButton
              type="button"
              variant="ghost"
              size="sm"
              :disabled="value.questions.length <= 1"
              :aria-label="t('instructor.studio.drafts.removeQuestion', { number: qIndex + 1 })"
              @click="update(next => { next.questions.splice(qIndex, 1) })"
            >
              {{ t('common.actions.remove') }}
            </AppButton>
          </div>
          <AppTextarea
            :model-value="item.question"
            :label="t('instructor.studio.drafts.question')"
            :rows="2"
            :maxlength="1000"
            @update:model-value="text => update(next => { next.questions[qIndex]!.question = text })"
          />
          <div class="space-y-2">
            <div
              v-for="(option, oIndex) in item.options"
              :key="oIndex"
              class="grid gap-2 sm:grid-cols-[auto_minmax(0,1fr)_auto] sm:items-end"
              data-draft-option-edit
            >
              <label class="flex items-center gap-1.5 text-xs text-muted-foreground sm:pb-2.5">
                <input
                  type="radio"
                  :name="`draft-quiz-correct-${qIndex}`"
                  :checked="item.correct_index === oIndex"
                  @change="update(next => { next.questions[qIndex]!.correct_index = oIndex })"
                >
                <span>{{ t('instructor.studio.drafts.correctOption') }}</span>
              </label>
              <AppInput
                :model-value="option"
                :label="t('instructor.studio.drafts.optionNumber', { number: oIndex + 1 })"
                :maxlength="300"
                @update:model-value="text => update(next => { next.questions[qIndex]!.options[oIndex] = text })"
              />
              <AppButton
                type="button"
                variant="ghost"
                size="sm"
                :disabled="item.options.length <= MIN_OPTIONS"
                :aria-label="t('instructor.studio.drafts.removeOption', { number: oIndex + 1 })"
                @click="removeOption(qIndex, oIndex)"
              >
                {{ t('common.actions.remove') }}
              </AppButton>
            </div>
            <AppButton
              type="button"
              variant="secondary"
              size="sm"
              :disabled="item.options.length >= MAX_OPTIONS"
              @click="update(next => { next.questions[qIndex]!.options.push('') })"
            >
              {{ t('instructor.studio.drafts.addOption') }}
            </AppButton>
          </div>
        </fieldset>
        <AppButton
          type="button"
          variant="secondary"
          size="sm"
          :disabled="value.questions.length >= MAX_QUESTIONS"
          @click="update(next => { next.questions.push({ question: '', options: ['', ''], correct_index: 0 }) })"
        >
          {{ t('instructor.studio.drafts.addQuestion') }}
        </AppButton>
      </div>
    </template>
  </div>
</template>
