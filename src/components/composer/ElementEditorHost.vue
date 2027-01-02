<script setup lang="ts">
// Hosts the per-type editor plus the fields every element shares:
// title, duration, skill tags and credits.
import { computed, ref, watch, type Component } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton, StatusBadge, ConfirmDialog } from '@/components/ui'
import SkillTagPicker from './SkillTagPicker.vue'
import LessonCreditsEditor from './LessonCreditsEditor.vue'
import VideoEditor from './editors/VideoEditor.vue'
import TextEditor from './editors/TextEditor.vue'
import FileEditor from './editors/FileEditor.vue'
import QuizEditor from './editors/QuizEditor.vue'
import EssayEditor from './editors/EssayEditor.vue'
import JsonEditor from './editors/JsonEditor.vue'
import PluginEditor from './editors/PluginEditor.vue'
import PackageEditor from './editors/PackageEditor.vue'
import { packageErrorMessage } from './packageMessages'
import type { Element } from '@/types'

const props = defineProps<{ element: Element }>()
const emit = defineEmits<{ updated: [Element]; deleted: [string]; dirty: [boolean]; 'preview-verified': [] }>()

const { invoke } = useLocalApi()
const { t } = useI18n()

const isPackage = computed(() => props.element.element_type === 'package')

/** A refusal with a known package code reads as its explanation; anything else as it came. */
function describe(e: unknown): string {
  const message = packageErrorMessage(e)
  return message.code ? t(message.key, message.params) : String(e)
}

const editorFor = computed<Component>(() => {
  switch (props.element.element_type) {
    case 'video': return VideoEditor
    case 'text': return TextEditor
    case 'pdf':
    case 'downloadable': return FileEditor
    case 'quiz':
    case 'objective_single_mcq':
    case 'objective_multi_mcq':
    case 'subjective_mcq': return QuizEditor
    case 'essay': return EssayEditor
    case 'plugin': return PluginEditor
    case 'package': return PackageEditor
    default: return JsonEditor // interactive, assessment, future types
  }
})

const title = ref(props.element.title)
const titleDirty = ref(false)
const contentDirty = ref(false)
watch([titleDirty, contentDirty], () => emit('dirty', titleDirty.value || contentDirty.value), { flush: 'sync' })
const savingTitle = ref(false)
const showDelete = ref(false)
const deleting = ref(false)
const error = ref('')

watch(() => props.element.id, () => {
  title.value = props.element.title
  titleDirty.value = false
  error.value = ''
})

async function saveTitle() {
  if (!title.value.trim()) return
  savingTitle.value = true
  try {
    const updated = await invoke<Element>('update_element', {
      elementId: props.element.id,
      req: { title: title.value.trim() },
    })
    emit('updated', updated)
    titleDirty.value = false
  } catch (e) {
    error.value = describe(e)
  } finally {
    savingTitle.value = false
  }
}

async function deleteElement() {
  deleting.value = true
  try {
    await invoke('delete_element', { elementId: props.element.id })
    emit('deleted', props.element.id)
  } catch (e) {
    error.value = describe(e)
  } finally {
    deleting.value = false
    showDelete.value = false
  }
}
</script>

<template>
  <div class="space-y-6">
    <!-- Shared header -->
    <div class="space-y-3">
      <div class="flex items-center gap-2">
        <StatusBadge :status="element.element_type" />
        <span class="text-xs text-muted-foreground font-mono truncate">{{ element.id.slice(0, 12) }}…</span>
        <AppButton variant="danger" size="xs" class="ml-auto" @click="showDelete = true">
          {{ $t('instructor.elementEditor.deleteElement') }}
        </AppButton>
      </div>
      <div class="flex items-center gap-2">
        <input
          v-model="title"
          type="text"
          class="flex-1 rounded-md border border-border bg-background px-3 py-2 text-base font-semibold"
          :placeholder="$t('instructor.elementEditor.titlePlaceholder')"
          :aria-label="$t('instructor.elementEditor.titlePlaceholder')"
          @input="titleDirty = true"
          @keydown.enter="saveTitle"
        >
        <AppButton v-if="titleDirty" size="sm" :loading="savingTitle" @click="saveTitle">{{ $t('common.actions.save') }}</AppButton>
      </div>
      <!-- A package element's results are self-reported: no skill tags (the database refuses them too). -->
      <SkillTagPicker v-if="!isPackage" :key="element.id" :element-id="element.id" />
      <LessonCreditsEditor :element="element" @updated="(el: Element) => emit('updated', el)" />
    </div>

    <div class="border-t border-border pt-5">
      <component
        :is="editorFor"
        :key="element.id"
        :element="element"
        @updated="(el: Element) => emit('updated', el)"
        @dirty="contentDirty = $event"
        @preview-verified="emit('preview-verified')"
      />
    </div>

    <p v-if="error" class="text-sm text-error">{{ error }}</p>

    <ConfirmDialog
      :open="showDelete"
      :title="$t('instructor.elementEditor.confirmDeleteTitle')"
      :message="$t('instructor.elementEditor.confirmDeleteMessage')"
      :confirm-label="$t('common.actions.delete')"
      confirm-variant="danger"
      :loading="deleting"
      @confirm="deleteElement"
      @cancel="showDelete = false"
    />
  </div>
</template>
