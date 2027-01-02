<script setup lang="ts">
// Text lesson editor — markdown body stored in content_inline.
import { computed, onBeforeUnmount, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import TextContent from '@/components/course/TextContent.vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton, AppTabs } from '@/components/ui'
import type { Element } from '@/types'

const props = defineProps<{ element: Element }>()
const emit = defineEmits<{ updated: [Element]; dirty: [boolean] }>()

const { t } = useI18n()
const { invoke } = useLocalApi()

const body = ref(props.element.content_inline ?? '')
const dirty = ref(false)
watch(dirty, value => emit('dirty', value), { flush: 'sync' })
const saving = ref(false)
const error = ref('')

// The lesson as learners see it: beside the text where there is room, behind a
// tab where there is not. It follows a pause in typing, not every key.
const id = useId()
const view = ref('write')
const views = computed(() => ['write', 'preview'].map(key => ({ key, label: t(`instructor.editors.text.${key}`) })))
const preview = ref(body.value)
let timer: ReturnType<typeof setTimeout> | undefined
watch(body, value => {
  clearTimeout(timer)
  timer = setTimeout(() => { preview.value = value }, 250)
})
watch(view, () => { preview.value = body.value })
onBeforeUnmount(() => clearTimeout(timer))

watch(() => props.element.id, () => {
  body.value = props.element.content_inline ?? ''
  dirty.value = false
})

async function save() {
  saving.value = true
  error.value = ''
  try {
    const updated = await invoke<Element>('update_element', {
      elementId: props.element.id,
      req: { content_inline: body.value },
    })
    emit('updated', updated)
    dirty.value = false
  } catch (e) {
    error.value = String(e)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="text-editor space-y-3">
    <div class="flex items-center justify-between">
      <h3 class="text-sm font-semibold text-foreground">{{ $t('instructor.editors.text.heading') }}</h3>
      <AppButton v-if="dirty" size="xs" :loading="saving" @click="save">{{ $t('common.actions.save') }}</AppButton>
    </div>
    <p :id="`${id}-hint`" class="text-xs text-muted-foreground">{{ $t('instructor.editors.text.hint') }}</p>
    <div class="text-editor__tabs"><AppTabs v-model="view" :tabs="views" :id-prefix="id" /></div>
    <div class="text-editor__panes" :data-view="view">
      <textarea
        :id="`${id}-panel-write`"
        v-model="body"
        :aria-label="$t('instructor.editors.text.heading')"
        :aria-describedby="`${id}-hint`"
        rows="18"
        dir="auto"
        class="w-full rounded-md border border-border bg-background p-3 font-mono text-sm"
        :placeholder="$t('instructor.editors.text.placeholder')"
        @input="dirty = true"
      />
      <section
        :id="`${id}-panel-preview`"
        :aria-label="$t('instructor.editors.text.preview')"
        class="text-editor__preview rounded-md border border-border bg-card p-4"
        tabindex="0"
        dir="auto"
        data-lesson-preview
      >
        <TextContent v-if="preview.trim()" :content-cid="null" :content-inline="preview" />
        <p v-else class="text-sm text-muted-foreground">{{ $t('instructor.editors.text.previewEmpty') }}</p>
      </section>
    </div>
    <p v-if="error" class="text-sm text-error">{{ error }}</p>
  </div>
</template>

<style scoped>
.text-editor { container-type: inline-size; }
.text-editor__panes { display: grid; gap: 0.75rem; }
.text-editor__preview { min-width: 0; min-height: 12rem; }
@container (max-width: 43.99rem) {
  .text-editor__panes[data-view='write'] .text-editor__preview,
  .text-editor__panes[data-view='preview'] textarea { display: none; }
}
@container (min-width: 44rem) {
  .text-editor__tabs { display: none; }
  /* The preview is as tall as the text, and scrolls by itself. */
  .text-editor__panes { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .text-editor__preview { height: 0; min-height: 100%; overflow-y: auto; }
}
</style>
