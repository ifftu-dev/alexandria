<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { AppButton, AppModal } from '@/components/ui'
import { useLocalApi } from '@/composables/useLocalApi'
import type { IrlEvidenceRevision } from '@/types'

const props = defineProps<{ courseId: string; attemptId: string; evidence: IrlEvidenceRevision }>()
const viewport = defineModel<Record<string, unknown>>({ required: true })
const { invoke } = useLocalApi()
const imageBox = ref<HTMLElement>()
const url = ref('')
const text = ref('')
const error = ref('')
const loading = ref(false)
const position = computed(() => viewport.value.evidenceRevision === props.evidence.number && viewport.value.inspecting && typeof viewport.value.file === 'number' ? viewport.value.file : -1)
const file = computed(() => props.evidence.files[position.value])
const zoom = computed(() => typeof viewport.value.zoom === 'number' ? Math.max(1, Math.min(4, viewport.value.zoom)) : 1)
const kind = computed(() => {
  const mime = file.value?.mime ?? ''
  if (/^image\/(png|jpeg|webp|gif|avif|bmp)$/i.test(mime)) return 'image'
  if (/^audio\//.test(mime)) return 'audio'
  if (/^video\//.test(mime)) return 'video'
  if (/^text\//.test(mime) || mime === 'application/json') return 'text'
  return 'file'
})
function patch(change: Record<string, unknown>) { viewport.value = { ...viewport.value, ...change } }
function inspect(index: number) {
  const same = viewport.value.file === index && viewport.value.evidenceRevision === props.evidence.number
  patch({ inspecting: true, evidenceRevision: props.evidence.number, file: index, ...(same ? {} : { zoom: 1, left: 0, top: 0 }) })
}
function remember() {
  const box = imageBox.value
  if (file.value && box) patch({ left: box.scrollLeft, top: box.scrollTop })
}
function restore() {
  imageBox.value?.scrollTo(Number(viewport.value.left) || 0, Number(viewport.value.top) || 0)
}
watch([position, () => props.evidence.number], async ([index], _, invalidate) => {
  let current = true
  let objectUrl = ''
  invalidate(() => { current = false; if (objectUrl) URL.revokeObjectURL(objectUrl) })
  url.value = ''
  text.value = ''
  error.value = ''
  if (!file.value) return
  const mime = file.value.mime
  loading.value = true
  try {
    const data = await invoke<string>('irl_review_attachment', { courseId: props.courseId, attemptId: props.attemptId, revision: props.evidence.number, position: index })
    if (!current) return
    const bytes = Uint8Array.from(atob(data), char => char.charCodeAt(0))
    if (kind.value === 'text') text.value = new TextDecoder().decode(bytes)
    objectUrl = URL.createObjectURL(new Blob([bytes], { type: ['image', 'audio', 'video'].includes(kind.value) ? mime : 'application/octet-stream' }))
    url.value = objectUrl
    await nextTick()
    if (kind.value === 'text') restore()
  } catch (cause) { if (current) error.value = String(cause) }
  finally { if (current) loading.value = false }
}, { immediate: true })
</script>

<template>
  <ul class="grid gap-2">
    <li v-for="(attachment, index) in evidence.files" :key="index">
      <button class="w-full break-all rounded-lg border border-border bg-background p-3 text-start" @click="inspect(index)">
        <strong class="block text-primary">{{ $t('instructor.workspace.inspect', { file: attachment.name }) }}</strong>
        <small>{{ attachment.mime }} · {{ $t('instructor.workspace.bytes', { size: attachment.size }) }}</small>
      </button>
    </li>
  </ul>
  <AppModal :open="!!file" :title="file?.name" mobile-fullscreen max-width="64rem" @close="patch({ inspecting: false })">
    <p v-if="error" role="alert">{{ error }}</p>
    <p v-if="loading" role="status">{{ $t('common.actions.loading') }}</p>
    <template v-if="url && file">
      <div v-if="kind === 'image'" class="space-y-2">
        <div class="flex flex-wrap items-center gap-2">
          <AppButton variant="outline" :disabled="zoom <= 1" @click="patch({ zoom: zoom - 0.5 })">{{ $t('instructor.workspace.zoomOut') }}</AppButton>
          <span>{{ zoom * 100 }}%</span>
          <AppButton variant="outline" :disabled="zoom >= 4" @click="patch({ zoom: zoom + 0.5 })">{{ $t('instructor.workspace.zoomIn') }}</AppButton>
        </div>
        <div ref="imageBox" role="region" :aria-label="$t('instructor.workspace.viewport')" tabindex="0" class="max-h-[60dvh] overflow-auto rounded-lg bg-muted" @scroll="remember">
          <img :src="url" :alt="file.name" class="block max-w-none" :style="{ width: zoom * 100 + '%' }" @load="restore">
        </div>
      </div>
      <audio v-else-if="kind === 'audio'" controls :src="url" class="w-full" />
      <video v-else-if="kind === 'video'" playsinline controls :src="url" class="max-h-[65dvh] w-full" />
      <pre v-else-if="kind === 'text'" ref="imageBox" class="max-h-[60dvh] overflow-auto whitespace-pre-wrap break-words" @scroll="remember">{{ text }}</pre>
      <a :href="url" :download="file.name" class="mt-3 block break-all text-primary underline">{{ $t('instructor.workspace.download', { file: file.name }) }}</a>
    </template>
  </AppModal>
</template>
