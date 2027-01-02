<script setup lang="ts">
// Video element editor (shared by courses and tutorials):
// blob upload + duration probe + interactive preview scrubber with on-device
// hover thumbnails + YouTube-style chapter authoring (MM:SS, + Add at current
// time, bulk timestamp paste, auto-sort, live segmented preview bar).
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { convertFileSrc } from '@tauri-apps/api/core'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppBadge, AppButton } from '@/components/ui'
import VideoCaptions from './VideoCaptions.vue'
import {
  disposeVideoThumbnails,
  getCachedVideoThumbnail,
  requestVideoThumbnail,
} from '@/utils/videoThumbnails'
import type { Element, VideoChapterInput } from '@/types'

interface EditableChapter {
  title: string
  start_seconds: number
  timeText: string
}

const props = defineProps<{ element: Element }>()
const emit = defineEmits<{ updated: [Element]; dirty: [boolean] }>()

const { invoke } = useLocalApi()
const { t } = useI18n()

const uploading = ref(false)
const progress = ref('')
const error = ref('')

// Preview video state
const previewVideoRef = ref<HTMLVideoElement | null>(null)
const previewScrubberRef = ref<HTMLElement | null>(null)
const previewUrl = ref<string | null>(null)
const previewLoading = ref(false)
const previewTime = ref(0)
const previewDuration = ref(props.element.duration_seconds ?? 0)
const previewPlaying = ref(false)
const hoverActive = ref(false)
const hoverPct = ref(0)
const hoverTime = ref(0)
const hoverThumbUrl = ref<string | null>(null)
let hoverReqId = 0

// Chapter markers
const markers = ref<EditableChapter[]>([])
const markersDirty = ref(false)
watch(markersDirty, value => emit('dirty', value), { flush: 'sync' })
const savingMarkers = ref(false)
const bulkPasteOpen = ref(false)
const bulkPasteText = ref('')

function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '0:00'
  const total = Math.floor(seconds)
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  return h > 0
    ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
    : `${m}:${String(s).padStart(2, '0')}`
}

function parseTimeInput(raw: string): number | null {
  const cleaned = raw.trim()
  if (!cleaned) return null
  if (/^\d+$/.test(cleaned)) {
    return Math.max(0, Number.parseInt(cleaned, 10))
  }
  const parts = cleaned.split(':').map((p) => p.trim())
  if (parts.length === 2 || parts.length === 3) {
    const nums = parts.map((p) => Number.parseInt(p, 10))
    if (nums.some((n) => !Number.isFinite(n) || n < 0)) return null
    if (nums.length === 2) return nums[0]! * 60 + nums[1]!
    return nums[0]! * 3600 + nums[1]! * 60 + nums[2]!
  }
  return null
}

function toEditable(input: VideoChapterInput): EditableChapter {
  const sec = Math.max(0, Math.floor(input.start_seconds || 0))
  return {
    title: input.title,
    start_seconds: sec,
    timeText: formatTime(sec),
  }
}

const effectiveDuration = computed(() =>
  previewDuration.value > 0 ? previewDuration.value : (props.element.duration_seconds ?? 0),
)

const previewSegments = computed(() => {
  const dur = effectiveDuration.value
  const valid = [...markers.value]
    .filter((m) => m.title.trim().length > 0 && m.start_seconds >= 0)
    .sort((a, b) => a.start_seconds - b.start_seconds)
  if (dur <= 0 || valid.length === 0) return []
  const segs: { title: string; start: number; widthPct: number }[] = []
  if (valid[0]!.start_seconds > 1) {
    segs.push({
      title: t('courses.video.chapterIntro'),
      start: 0,
      widthPct: (Math.min(dur, valid[0]!.start_seconds) / dur) * 100,
    })
  }
  for (let i = 0; i < valid.length; i++) {
    const cur = valid[i]!
    const start = i === 0 && segs.length === 0 ? 0 : Math.min(dur, cur.start_seconds)
    const end = Math.min(dur, valid[i + 1]?.start_seconds ?? dur)
    segs.push({
      title: cur.title,
      start,
      widthPct: Math.max(1, ((Math.max(start, end) - start) / dur) * 100),
    })
  }
  return segs
})

async function loadPreviewVideo(cid: string | null) {
  hoverThumbUrl.value = null
  if (!cid) {
    if (previewUrl.value?.startsWith('blob:')) URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = null
    return
  }
  previewLoading.value = true
  try {
    const filePath = await invoke<string>('content_cache_file', { identifier: cid })
    if (props.element.content_cid !== cid) return
    const assetUrl = convertFileSrc(filePath)
    const resp = await fetch(assetUrl)
    if (!resp.ok) throw new Error(`fetch ${resp.status}`)
    const blob = await resp.blob()
    if (props.element.content_cid !== cid) return
    if (previewUrl.value?.startsWith('blob:')) URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = URL.createObjectURL(blob)
  } catch {
    previewUrl.value = null
  } finally {
    previewLoading.value = false
  }
}

function togglePreviewPlay() {
  const v = previewVideoRef.value
  if (!v) return
  if (v.paused || v.ended) {
    void v.play().catch(() => {})
  } else {
    v.pause()
  }
}

function seekPreview(seconds: number) {
  const v = previewVideoRef.value
  const dur = effectiveDuration.value
  const target = dur > 0 ? Math.max(0, Math.min(dur, seconds)) : Math.max(0, seconds)
  previewTime.value = target
  if (v) v.currentTime = target
}

function updateScrubberHover(clientX: number) {
  const el = previewScrubberRef.value
  const dur = effectiveDuration.value
  if (!el || dur <= 0) return
  const rect = el.getBoundingClientRect()
  if (rect.width <= 0) return
  const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width))
  const nextTime = ratio * dur
  hoverPct.value = ratio * 100
  hoverTime.value = nextTime

  const cid = props.element.content_cid
  const url = previewUrl.value
  if (!cid || !url) return
  const cached = getCachedVideoThumbnail(cid, url, nextTime, dur)
  if (cached) hoverThumbUrl.value = cached
  const reqId = ++hoverReqId
  void requestVideoThumbnail(cid, url, nextTime, dur).then((dataUrl) => {
    if (reqId === hoverReqId && dataUrl) hoverThumbUrl.value = dataUrl
  })
}

function onScrubberClick(event: MouseEvent) {
  updateScrubberHover(event.clientX)
  seekPreview(hoverTime.value)
}

onMounted(async () => {
  const loaded = await invoke<VideoChapterInput[]>('list_video_chapters', {
    elementId: props.element.id,
  }).catch(() => [])
  markers.value = loaded
    .map(toEditable)
    .sort((a, b) => a.start_seconds - b.start_seconds)
  if (props.element.content_cid) {
    void loadPreviewVideo(props.element.content_cid)
  }
})

watch(() => props.element.content_cid, (next, prev) => {
  if (prev) disposeVideoThumbnails(prev)
  void loadPreviewVideo(next)
})

onUnmounted(() => {
  if (props.element.content_cid) disposeVideoThumbnails(props.element.content_cid)
  if (previewUrl.value?.startsWith('blob:')) URL.revokeObjectURL(previewUrl.value)
})

async function onFileChange(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (!file) return
  uploading.value = true
  error.value = ''
  progress.value = t('instructor.editors.video.reading', { size: Math.round(file.size / 1024 / 1024) })
  try {
    const buf = await file.arrayBuffer()
    progress.value = t('instructor.editors.video.saving')
    const result = await invoke<{ hash: string; size: number }>('content_add', {
      data: Array.from(new Uint8Array(buf)),
    })

    let duration: number | null = null
    const probe = document.createElement('video')
    probe.preload = 'metadata'
    probe.src = URL.createObjectURL(file)
    await new Promise<void>((resolve) => {
      probe.onloadedmetadata = () => resolve()
      probe.onerror = () => resolve()
    })
    if (Number.isFinite(probe.duration) && probe.duration > 0) {
      duration = Math.round(probe.duration)
      previewDuration.value = duration
    }
    URL.revokeObjectURL(probe.src)

    const updated = await invoke<Element>('update_element', {
      elementId: props.element.id,
      req: { content_hash: result.hash, duration_seconds: duration },
    })
    emit('updated', updated)
    progress.value = ''
  } catch (err) {
    error.value = t('instructor.editors.video.uploadFailed', { error: String(err) })
  } finally {
    uploading.value = false
  }
}

function addMarker(startSeconds = 0) {
  const sec = Math.max(0, Math.floor(startSeconds))
  markers.value.push({ title: '', start_seconds: sec, timeText: formatTime(sec) })
  markersDirty.value = true
}

function addMarkerAtCurrentTime() {
  addMarker(Math.floor(previewTime.value))
}

function onTimeBlur(marker: EditableChapter) {
  const parsed = parseTimeInput(marker.timeText)
  if (parsed !== null) {
    marker.start_seconds = parsed
    marker.timeText = formatTime(parsed)
    markersDirty.value = true
  } else {
    marker.timeText = formatTime(marker.start_seconds)
  }
}

function sortMarkers() {
  markers.value.sort((a, b) => a.start_seconds - b.start_seconds)
  markersDirty.value = true
}

function applyBulkPaste() {
  const lines = bulkPasteText.value.split(/\r?\n/)
  const parsed: EditableChapter[] = []
  const pattern = /^\s*(\d{1,2}:\d{2}(?::\d{2})?)\s*[-–—|]?\s*(.+?)\s*$/
  for (const line of lines) {
    const match = line.match(pattern)
    if (!match) continue
    const sec = parseTimeInput(match[1]!)
    const title = match[2]!.trim()
    if (sec === null || !title) continue
    parsed.push({ title, start_seconds: sec, timeText: formatTime(sec) })
  }
  if (parsed.length > 0) {
    markers.value = [...markers.value.filter(m => m.title.trim()), ...parsed]
      .sort((a, b) => a.start_seconds - b.start_seconds)
    markersDirty.value = true
    bulkPasteText.value = ''
    bulkPasteOpen.value = false
  }
}

function removeMarker(i: number) {
  markers.value.splice(i, 1)
  markersDirty.value = true
}

async function saveMarkers() {
  savingMarkers.value = true
  error.value = ''
  try {
    for (const m of markers.value) {
      const parsed = parseTimeInput(m.timeText)
      if (parsed !== null) m.start_seconds = parsed
    }
    const clean = markers.value
      .filter(m => m.title.trim().length > 0)
      .map(m => ({ title: m.title.trim(), start_seconds: Math.max(0, Math.floor(m.start_seconds)) }))
      .sort((a, b) => a.start_seconds - b.start_seconds)
    await invoke('set_video_chapters', { elementId: props.element.id, chapters: clean })
    markers.value = clean.map(toEditable)
    markersDirty.value = false
  } catch (err) {
    error.value = String(err)
  } finally {
    savingMarkers.value = false
  }
}
</script>

<template>
  <div class="space-y-5">
    <div>
      <h3 class="text-sm font-semibold text-foreground mb-2">{{ $t('instructor.editors.video.fileHeading') }}</h3>
      <div v-if="element.content_cid" class="flex items-center gap-2 text-sm mb-2">
        <AppBadge variant="success">{{ $t('instructor.editors.shared.uploaded') }}</AppBadge>
        <code class="text-xs text-muted-foreground truncate">{{ element.content_cid.slice(0, 24) }}…</code>
        <span v-if="effectiveDuration > 0" class="text-xs text-muted-foreground font-mono">
          · {{ formatTime(effectiveDuration) }}
        </span>
      </div>
      <input
        type="file"
        accept="video/*"
        class="block w-full text-sm text-muted-foreground file:me-4 file:rounded-md file:border-0 file:bg-primary/10 file:px-4 file:py-2 file:text-sm file:font-semibold file:text-primary hover:file:bg-primary/15 cursor-pointer"
        :disabled="uploading"
        @change="onFileChange"
      >
      <p v-if="uploading" class="mt-1 text-sm text-muted-foreground">{{ progress }}</p>
    </div>

    <!-- Interactive Video Preview with Hover Thumbnails & Live Chapter Segments -->
    <div v-if="previewUrl" class="overflow-hidden rounded-xl border border-border bg-black">
      <div class="relative aspect-video w-full bg-black cursor-pointer" @click="togglePreviewPlay">
        <video
          ref="previewVideoRef"
          :src="previewUrl"
          class="h-full w-full object-contain"
          playsinline
          preload="metadata"
          @loadedmetadata="previewDuration = previewVideoRef?.duration || previewDuration"
          @timeupdate="previewTime = previewVideoRef?.currentTime || 0"
          @play="previewPlaying = true"
          @pause="previewPlaying = false"
        />
      </div>

      <div class="bg-card/95 px-3 py-2.5 space-y-2 border-t border-border">
        <!-- Segmented scrubber with on-device hover thumbnail -->
        <div
          ref="previewScrubberRef"
          class="relative cursor-pointer py-2 select-none"
          @pointermove="hoverActive = true; updateScrubberHover($event.clientX)"
          @pointerleave="hoverActive = false"
          @click="onScrubberClick"
        >
          <div
            v-if="hoverActive && effectiveDuration > 0"
            class="pointer-events-none absolute bottom-full mb-1.5 z-20 -translate-x-1/2"
            :style="{ left: `${Math.max(12, Math.min(88, hoverPct))}%` }"
          >
            <div class="w-36 overflow-hidden rounded-md border border-border bg-black shadow-xl">
              <div class="relative aspect-video w-full bg-zinc-900">
                <img v-if="hoverThumbUrl" :src="hoverThumbUrl" alt="" class="h-full w-full object-cover">
                <span class="absolute bottom-1 right-1 rounded bg-black/80 px-1 py-0.5 font-mono text-[10px] text-white">
                  {{ formatTime(hoverTime) }}
                </span>
              </div>
            </div>
          </div>

          <div class="relative flex h-2 w-full items-center gap-[3px]">
            <template v-if="previewSegments.length">
              <div
                v-for="(seg, idx) in previewSegments"
                :key="idx"
                class="h-1.5 rounded-full bg-muted overflow-hidden"
                :style="{ flexGrow: seg.widthPct }"
                :title="`${formatTime(seg.start)} · ${seg.title}`"
              >
                <div
                  class="h-full bg-primary"
                  :style="{
                    width: `${effectiveDuration > 0
                      ? Math.max(0, Math.min(100, ((previewTime - seg.start) / Math.max(0.1, (seg.widthPct / 100) * effectiveDuration)) * 100))
                      : 0}%`,
                  }"
                />
              </div>
            </template>
            <div v-else class="h-1.5 w-full rounded-full bg-muted overflow-hidden">
              <div
                class="h-full bg-primary"
                :style="{ width: `${effectiveDuration > 0 ? (previewTime / effectiveDuration) * 100 : 0}%` }"
              />
            </div>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
          <div class="flex items-center gap-2">
            <AppButton variant="secondary" size="xs" @click="togglePreviewPlay">
              {{ previewPlaying ? t('courses.video.pause') : t('courses.video.play') }}
            </AppButton>
            <span class="font-mono text-muted-foreground">
              {{ formatTime(previewTime) }} / {{ formatTime(effectiveDuration) }}
            </span>
          </div>
          <AppButton size="xs" @click="addMarkerAtCurrentTime">
            + {{ t('instructor.editors.video.addAtCurrentTime', { time: formatTime(previewTime) }) }}
          </AppButton>
        </div>
      </div>
    </div>

    <VideoCaptions v-if="element.content_cid" :element="element" @updated="emit('updated', $event)" />

    <!-- Chapters Authoring -->
    <div class="space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h3 class="text-sm font-semibold text-foreground">{{ $t('instructor.editors.video.markersHeading') }}</h3>
        <div class="flex flex-wrap items-center gap-1.5">
          <AppButton variant="ghost" size="xs" @click="bulkPasteOpen = !bulkPasteOpen">
            {{ t('instructor.editors.video.pasteTimestamps') }}
          </AppButton>
          <AppButton v-if="markers.length > 1" variant="ghost" size="xs" @click="sortMarkers">
            {{ t('instructor.editors.video.sortChapters') }}
          </AppButton>
          <AppButton variant="ghost" size="xs" @click="addMarker(0)">
            {{ $t('instructor.editors.video.addMarker') }}
          </AppButton>
          <AppButton v-if="markersDirty" size="xs" :loading="savingMarkers" @click="saveMarkers">
            {{ $t('instructor.editors.video.saveMarkers') }}
          </AppButton>
        </div>
      </div>

      <!-- YouTube-style bulk paste box -->
      <div v-if="bulkPasteOpen" class="space-y-2 rounded-lg border border-border bg-muted/20 p-3">
        <p class="text-xs text-muted-foreground">{{ t('instructor.editors.video.pasteTimestampsHint') }}</p>
        <textarea
          v-model="bulkPasteText"
          rows="4"
          class="w-full rounded-md border border-border bg-background p-2 font-mono text-xs text-foreground"
          :placeholder="t('instructor.editors.video.pasteTimestampsPlaceholder')"
        />
        <div class="flex justify-end gap-2">
          <AppButton variant="ghost" size="xs" @click="bulkPasteOpen = false">{{ t('common.actions.cancel') }}</AppButton>
          <AppButton size="xs" :disabled="!bulkPasteText.trim()" @click="applyBulkPaste">
            {{ t('instructor.editors.video.applyPaste') }}
          </AppButton>
        </div>
      </div>

      <p v-if="!markers.length" class="text-xs text-muted-foreground">
        {{ $t('instructor.editors.video.markersHint') }}
      </p>

      <div v-for="(m, i) in markers" :key="i" class="flex items-center gap-2">
        <button
          v-if="previewUrl"
          type="button"
          class="shrink-0 rounded-md border border-border bg-muted/50 px-2 py-2 font-mono text-xs text-primary hover:bg-muted"
          :title="t('instructor.editors.video.jumpToMarker')"
          @click="seekPreview(m.start_seconds)"
        >
          ▶
        </button>
        <input
          v-model="m.timeText"
          type="text"
          class="w-24 rounded-md border border-border bg-background px-2 py-2 text-center font-mono text-sm"
          :placeholder="'0:00'"
          :title="$t('instructor.editors.video.startTimeFormat')"
          @input="markersDirty = true"
          @blur="onTimeBlur(m)"
        >
        <input
          v-model="m.title"
          type="text"
          :placeholder="$t('instructor.editors.video.markerTitlePlaceholder')"
          class="flex-1 rounded-md border border-border bg-background px-3 py-2 text-sm"
          @input="markersDirty = true"
        >
        <button
          type="button"
          class="rounded-md p-2 text-muted-foreground hover:bg-muted hover:text-foreground"
          :aria-label="t('common.actions.delete')"
          @click="removeMarker(i)"
        >
          <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
          </svg>
        </button>
      </div>
    </div>

    <p v-if="error" class="text-sm text-error">{{ error }}</p>
  </div>
</template>
