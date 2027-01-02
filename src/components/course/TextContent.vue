<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useLearningPersonalization } from '@/composables/useLearningPersonalization'
import { AppSpinner } from '@/components/ui'
import { drawFormulas } from '@/utils/formulas'
import { renderLesson } from '@/utils/markdown'

const props = defineProps<{
  contentCid: string | null
  contentInline?: string | null
}>()

const emit = defineEmits<{
  (e: 'complete'): void
  (e: 'ready'): void
}>()

const { t } = useI18n()
const { invoke } = useLocalApi()
const { readerCssVars } = useLearningPersonalization()
const content = ref('')
const body = ref<HTMLElement | null>(null)
const loading = ref(false)
const error = ref<string | null>(null)

async function loadContent() {
  // Prefer inline content (works on all platforms including mobile)
  if (props.contentInline) {
    content.value = renderLesson(props.contentInline)
    return
  }
  if (!props.contentCid) { content.value = ''; return }
  loading.value = true
  error.value = null
  try {
    const text = await invoke<string>('content_resolve_text', { identifier: props.contentCid })
    content.value = renderLesson(text)
  } catch (e: unknown) {
    error.value = t('courses.text.loadError', { error: String(e) })
    content.value = ''
  } finally {
    loading.value = false
  }
}

// A lesson is ready, and can be measured, once its formulas are drawn.
watch(body, async el => {
  if (!el) return
  await drawFormulas(el)
  if (body.value === el) emit('ready')
}, { flush: 'post' })
onMounted(loadContent)
watch(() => [props.contentCid, props.contentInline], loadContent)
</script>

<template>
  <div class="text-content">
    <AppSpinner v-if="loading" :label="t('courses.text.loading')" />

    <div v-else-if="error" class="text-sm text-destructive">
      {{ error }}
    </div>

    <div
      v-else-if="content"
      :key="content"
      ref="body"
      class="prose reader-prose mx-auto"
      :style="readerCssVars"
      v-html="content"
    />

    <div v-else class="text-sm text-muted-foreground italic">
      {{ $t('courses.text.noContent') }}
    </div>
  </div>
</template>

<style scoped>
.reader-prose {
  /* A long address must wrap, not widen a phone screen. */
  overflow-wrap: break-word;
  max-width: var(--reader-measure, 68ch);
  font-size: var(--reader-font-size, 1rem);
  line-height: var(--reader-line-height, 1.7);
  font-family: var(--reader-font-family, inherit);
}
</style>
