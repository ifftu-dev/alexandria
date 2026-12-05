<script setup lang="ts">
// The body of a summary draft in the review panel: read-only while the
// author reviews it, editable fields after Edit. One body per draft kind;
// `StudioDraftPanel` picks it by `draft.kind`.
import { nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppTextarea } from '@/components/ui'
import type { DraftSummary } from '@/types'

const props = defineProps<{ value: DraftSummary; editing: boolean }>()
const emit = defineEmits<{ 'update:value': [value: DraftSummary] }>()
const { t } = useI18n()
const MAX_TERMS = 12
const root = ref<HTMLElement | null>(null)

function update(change: (next: DraftSummary) => void) {
  const next: DraftSummary = { summary: props.value.summary, key_terms: props.value.key_terms.map(item => ({ ...item })) }
  change(next)
  emit('update:value', next)
}

// Editing starts in the summary field, so a keyboard user lands where the
// text is.
watch(() => props.editing, async (editing) => {
  if (!editing) return
  await nextTick()
  root.value?.querySelector<HTMLTextAreaElement>('textarea')?.focus()
})
</script>

<template>
  <div ref="root" class="space-y-4" data-draft-body="summary">
    <template v-if="!editing">
      <section>
        <h3 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">{{ t('instructor.studio.drafts.summary') }}</h3>
        <p class="mt-1 whitespace-pre-wrap text-sm leading-relaxed" data-draft-summary>{{ value.summary }}</p>
      </section>
      <section>
        <h3 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">{{ t('instructor.studio.drafts.keyTerms') }}</h3>
        <dl class="mt-1 divide-y divide-border text-sm">
          <div v-for="item in value.key_terms" :key="item.term" class="grid gap-1 py-2 sm:grid-cols-[minmax(0,12rem)_minmax(0,1fr)] sm:gap-4" data-draft-term>
            <dt class="font-medium break-words">{{ item.term }}</dt>
            <dd class="text-muted-foreground break-words">{{ item.definition }}</dd>
          </div>
        </dl>
      </section>
    </template>
    <template v-else>
      <AppTextarea
        :model-value="value.summary"
        :label="t('instructor.studio.drafts.summary')"
        :rows="5"
        :maxlength="4000"
        @update:model-value="text => update(next => { next.summary = text })"
      />
      <fieldset class="space-y-3">
        <legend class="label text-xs text-muted-foreground">{{ t('instructor.studio.drafts.keyTerms') }}</legend>
        <div v-for="(item, index) in value.key_terms" :key="index" class="grid gap-2 rounded-lg border border-border p-3 sm:grid-cols-[minmax(0,12rem)_minmax(0,1fr)_auto] sm:items-end" data-draft-term-edit>
          <AppInput :model-value="item.term" :label="t('instructor.studio.drafts.term')" @update:model-value="text => update(next => { next.key_terms[index]!.term = text })" />
          <AppInput :model-value="item.definition" :label="t('instructor.studio.drafts.definition')" @update:model-value="text => update(next => { next.key_terms[index]!.definition = text })" />
          <AppButton type="button" variant="ghost" size="sm" :disabled="value.key_terms.length <= 1" :aria-label="t('instructor.studio.drafts.removeTerm', { term: item.term })" @click="update(next => { next.key_terms.splice(index, 1) })">{{ t('common.actions.remove') }}</AppButton>
        </div>
        <AppButton type="button" variant="secondary" size="sm" :disabled="value.key_terms.length >= MAX_TERMS" @click="update(next => { next.key_terms.push({ term: '', definition: '' }) })">{{ t('instructor.studio.drafts.addTerm') }}</AppButton>
      </fieldset>
    </template>
  </div>
</template>
