<script setup lang="ts">
// The credits of one lesson: what it builds on and how. Every change is
// saved at once, like the lesson's skills.
import { ref } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton } from '@/components/ui'
import { creditLine } from '@/utils/credits'
import AddCreditModal from './AddCreditModal.vue'
import type { Element, LessonSource, SourceUse } from '@/types'

const props = defineProps<{ element: Element }>()
const emit = defineEmits<{ updated: [Element] }>()

const USES: readonly SourceUse[] = ['adapted', 'quoted', 'permission']

const { invoke } = useLocalApi()
const adding = ref(false)
const saving = ref(false)
const error = ref('')

async function save(sources: LessonSource[]): Promise<boolean> {
  saving.value = true
  error.value = ''
  try {
    emit('updated', await invoke<Element>('update_element', { elementId: props.element.id, req: { sources } }))
    return true
  } catch (e) {
    error.value = String(e)
    return false
  } finally {
    saving.value = false
  }
}

const current = () => props.element.sources ?? []
const setUse = (index: number, use: SourceUse) =>
  save(current().map((source, i) => i === index ? { ...source, use } : source))
const remove = (index: number) => save(current().filter((_, i) => i !== index))

async function add(source: LessonSource) {
  if (await save([...current(), source])) adding.value = false
}
</script>

<template>
  <section class="rounded-lg border border-border p-4" data-lesson-credits-editor>
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h3 class="text-sm font-semibold">{{ $t('credits.heading') }}</h3>
        <p class="mt-0.5 text-xs text-muted-foreground">{{ $t('credits.editorHelp') }}</p>
      </div>
      <AppButton variant="outline" size="sm" @click="error = ''; adding = true">{{ $t('credits.add') }}</AppButton>
    </div>
    <ul v-if="element.sources?.length" class="mt-3 divide-y divide-border/60">
      <li v-for="(source, index) in element.sources" :key="index" class="flex flex-wrap items-center gap-x-4 gap-y-2 py-2.5">
        <div class="min-w-0 flex-1 basis-48">
          <p class="break-words text-sm font-medium">{{ source.title }}</p>
          <p class="break-words text-xs text-muted-foreground">{{ creditLine(source, $t) }}</p>
        </div>
        <select
          class="input credit-use"
          :value="source.use"
          :disabled="saving"
          :aria-label="$t('credits.useOf', { title: source.title })"
          @change="setUse(index, ($event.target as HTMLSelectElement).value as SourceUse)"
        >
          <option v-for="use in USES" :key="use" :value="use">{{ $t(`credits.use.${use}`) }}</option>
        </select>
        <button
          type="button"
          class="p-1 text-xs font-medium text-muted-foreground hover:text-foreground"
          :disabled="saving"
          :aria-label="$t('credits.removeNamed', { title: source.title })"
          @click="remove(index)"
        >
          {{ $t('common.actions.remove') }}
        </button>
      </li>
    </ul>
    <p v-if="error && !adding" role="alert" class="mt-2 text-sm text-error">{{ error }}</p>
    <AddCreditModal v-if="adding" :saving="saving" :error="error" @close="adding = false" @add="add" />
  </section>
</template>

<style scoped>
.credit-use {
  width: auto;
  font-size: 0.8125rem;
  padding-block: 0.4rem;
}
</style>
