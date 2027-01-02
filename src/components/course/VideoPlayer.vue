<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { convertFileSrc } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useSetting } from '@/composables/useSettings'
import { languageName, useVideoCaptions } from '@/composables/useVideoCaptions'
import { AppSpinner } from '@/components/ui'
import VideoDownloadState, { type VideoDownload } from './VideoDownloadState.vue'
import { parseDownloadError } from '@/utils/pluginDownload'
import {
  disposeVideoThumbnails,
  getCachedVideoThumbnail,
  requestVideoThumbnail,
} from '@/utils/videoThumbnails'
import type { CaptionTrack, CourseNote, VideoChapterRecord, VideoSignalsSummary } from '@/types'

const { t, locale } = useI18n()

type QualityOption = {
  id: string
  label: string
  needsTranscoding: boolean
}

interface ChapterSegment {
  id: string
  title: string
  start: number
  end: number
  startPct: number
  endPct: number
}

const props = defineProps<{
  contentCid: string | null
  title?: string
  titleInPhoneHeader?: boolean
  /** Fit inside a flex parent (course player) so controls never clip behind the footer. */
  fitContainer?: boolean
  courseId?: string | null
  elementId?: string | null
  initialTimestamp?: number | null
  seekRequest?: { seconds: number; nonce: number } | null
  notes?: CourseNote[]
  canTakeNotes?: boolean
  captions?: CaptionTrack[]
}>()

const emit = defineEmits<{
  (e: 'complete'): void
  (e: 'timeupdate', seconds: number, duration: number, chapterTitle: string | null): void
  (e: 'add-note', payload: { seconds: number; duration: number; chapterTitle: string | null }): void
}>()

const { invoke } = useLocalApi()

const wrapperRef = ref<HTMLElement | null>(null)
const videoRef = ref<HTMLVideoElement | null>(null)
const scrubberRef = ref<HTMLElement | null>(null)

const videoUrl = ref<string | null>(null)
const loading = ref(false)
const error = ref<string | null>(null)
/** Set while this lesson's clip downloads, or could not. */
const download = ref<VideoDownload | null>(null)

const currentTime = ref(0)
const duration = ref(0)
const bufferedEnd = ref(0)

// Volume + mute defaults come from the per-profile settings store
// (`video.default_volume`, `video.default_muted`, scope=sync).
const volumeSetting = useSetting<number>('video.default_volume')
const mutedSetting = useSetting<boolean>('video.default_muted')
const volume = ref(volumeSetting.ref.value ?? 1)
const isMuted = ref(mutedSetting.ref.value ?? false)
const isPlaying = ref(false)
const hasEnded = ref(false)
const isFullscreen = ref(false)
const pseudoFullscreen = ref(false)
const isPiP = ref(false)

const showControls = ref(true)
const showSettings = ref(false)
const showChaptersDrawer = ref(false)
const showTranscript = ref(false)
const isScrubbing = ref(false)
const scrubTime = ref(0)
const controlsTimer = ref<number | null>(null)

const activeSpeed = ref('1')
const activeQuality = ref('auto')
const infoMessage = ref<string | null>(null)
const infoTimer = ref<number | null>(null)

const {
  on: captionsOn,
  track: captionTrack,
  cues: captionCues,
  activeIndex: activeCue,
  activeText: captionText,
  toggle: toggleCaptions,
  choose: chooseCaptions,
} = useVideoCaptions(videoRef, () => props.captions ?? [], () => locale.value)
const hasCaptions = computed(() => captionCues.value.length > 0)
const transcriptRef = ref<HTMLElement | null>(null)

/** One side panel is open at a time. */
function openPanel(panel: 'chapters' | 'transcript' | 'settings') {
  showChaptersDrawer.value = panel === 'chapters' && !showChaptersDrawer.value
  showTranscript.value = panel === 'transcript' && !showTranscript.value
  showSettings.value = panel === 'settings' && !showSettings.value
}

watch([showTranscript, activeCue], async ([open, index]) => {
  if (!open || index < 0) return
  await nextTick()
  const list = transcriptRef.value
  const line = list?.querySelector<HTMLElement>('[aria-current]')
  // Scrolls the list alone; `scrollIntoView` would move the page too.
  if (list && line) list.scrollTop = line.offsetTop - list.clientHeight / 2 + line.clientHeight / 2
})

// Hover preview state (thumbnails + chapter + pins + engagement curve)
const isHoveringScrubber = ref(false)
const hoverPercent = ref(0)
const hoverTime = ref(0)
const hoverThumbUrl = ref<string | null>(null)
let hoverThumbRequestId = 0

// Chapters and device-local video timeline
const chapters = ref<VideoChapterRecord[]>([])
const signals = ref<VideoSignalsSummary | null>(null)
const reportedWatchBuckets = new Set<number>()
let pendingInitialSeek: number | null = null

const isTouchDevice = computed(() => {
  if (typeof navigator === 'undefined' || typeof window === 'undefined') return false
  if (window.matchMedia?.('(hover: none) and (pointer: coarse)').matches) return true
  return /iPad|iPhone|iPod|Android/.test(navigator.userAgent)
})

const speedOptions = computed(() => [
  { id: '0.25', label: '0.25x' },
  { id: '0.5', label: '0.5x' },
  { id: '0.75', label: '0.75x' },
  { id: '1', label: t('courses.video.speedNormal') },
  { id: '1.25', label: '1.25x' },
  { id: '1.5', label: '1.5x' },
  { id: '1.75', label: '1.75x' },
  { id: '2', label: '2x' },
])

const qualityOptions = computed<QualityOption[]>(() => [
  { id: 'auto', label: t('courses.video.qualityAuto'), needsTranscoding: false },
  { id: '1080p', label: '1080p', needsTranscoding: true },
  { id: '720p', label: '720p', needsTranscoding: true },
  { id: '480p', label: '480p', needsTranscoding: true },
])

const effectiveTime = computed(() => (isScrubbing.value ? scrubTime.value : currentTime.value))
const fullscreenActive = computed(() => isFullscreen.value || pseudoFullscreen.value)
const progressPercent = computed(() => (duration.value > 0 ? Math.min(100, (effectiveTime.value / duration.value) * 100) : 0))
const bufferedPercent = computed(() => (duration.value > 0 ? Math.min(100, (bufferedEnd.value / duration.value) * 100) : 0))
const volumePercent = computed(() => Math.round((isMuted.value ? 0 : volume.value) * 100))

const sortedChapters = computed<VideoChapterRecord[]>(() =>
  [...chapters.value].sort((a, b) => a.start_seconds - b.start_seconds || a.position - b.position),
)

const chapterSegments = computed<ChapterSegment[]>(() => {
  const dur = duration.value
  if (dur <= 0) return []
  const list = sortedChapters.value.filter(c => c.start_seconds >= 0 && c.start_seconds < dur)
  if (list.length === 0) {
    return [{ id: 'full', title: '', start: 0, end: dur, startPct: 0, endPct: 100 }]
  }
  const segments: ChapterSegment[] = []
  if (list[0]!.start_seconds > 1) {
    const firstEnd = list[0]!.start_seconds
    segments.push({
      id: 'intro',
      title: t('courses.video.chapterIntro'),
      start: 0,
      end: firstEnd,
      startPct: 0,
      endPct: (firstEnd / dur) * 100,
    })
  }
  for (let i = 0; i < list.length; i++) {
    const cur = list[i]!
    const nextStart = list[i + 1]?.start_seconds ?? dur
    const start = i === 0 && segments.length === 0 ? 0 : cur.start_seconds
    const end = Math.max(start, Math.min(dur, nextStart))
    segments.push({
      id: cur.id,
      title: cur.title,
      start,
      end,
      startPct: (start / dur) * 100,
      endPct: (end / dur) * 100,
    })
  }
  return segments
})

const hasNamedChapters = computed(() => sortedChapters.value.length > 0)

function chapterAt(seconds: number): ChapterSegment | null {
  if (!hasNamedChapters.value) return null
  const segs = chapterSegments.value
  for (let i = segs.length - 1; i >= 0; i--) {
    if (seconds >= segs[i]!.start) return segs[i]!
  }
  return segs[0] ?? null
}

const currentChapter = computed(() => chapterAt(currentTime.value))
const hoveredChapter = computed(() => chapterAt(hoverTime.value))

const personalNotePins = computed(() => {
  const dur = duration.value
  if (dur <= 0 || !props.notes?.length) return []
  return props.notes
    .filter(n => n.video_timestamp_seconds != null && n.video_timestamp_seconds >= 0)
    .map(n => {
      const ts = n.video_timestamp_seconds!
      return {
        id: n.id,
        seconds: ts,
        pct: Math.max(0, Math.min(100, (ts / dur) * 100)),
        title: n.title || n.body.slice(0, 60),
      }
    })
})

const popularSpots = computed(() => {
  const s = signals.value
  if (!s || !s.popular_note_spots.length || duration.value <= 0) return []
  const buckets = s.buckets || 100
  return s.popular_note_spots.map(spot => {
    const pct = ((spot.bucket + 0.5) / buckets) * 100
    const seconds = Math.round((pct / 100) * duration.value)
    return {
      ...spot,
      pct,
      seconds,
    }
  })
})

const hoveredNotePin = computed(() => {
  if (!isHoveringScrubber.value || duration.value <= 0) return null
  const thresholdPct = 2.2
  const personal = personalNotePins.value.find(p => Math.abs(p.pct - hoverPercent.value) <= thresholdPct)
  if (personal) return { kind: 'personal' as const, label: personal.title, count: 1 }
  const popular = popularSpots.value.find(p => Math.abs(p.pct - hoverPercent.value) <= thresholdPct)
  if (popular) {
    return {
      kind: 'popular' as const,
      label: t('courses.video.popularNoteSpot', { count: popular.count }),
      count: popular.count,
    }
  }
  return null
})

// Build a smooth SVG area path for the hover replay/engagement graph.
const engagementGraphPath = computed<{ fill: string; stroke: string } | null>(() => {
  const s = signals.value
  if (!s || (s.total_watch_signals === 0 && s.total_note_signals === 0)) return null
  const n = s.watch_counts.length
  if (n < 4) return null

  // Combine watch activity + note density (notes weighted slightly higher) and apply a 3-point box smooth.
  const raw: number[] = new Array(n)
  for (let i = 0; i < n; i++) {
    raw[i] = (s.watch_counts[i] ?? 0) + (s.note_counts[i] ?? 0) * 2.5
  }
  const smooth: number[] = new Array(n)
  let maxVal = 0
  for (let i = 0; i < n; i++) {
    const prev = raw[Math.max(0, i - 1)] ?? 0
    const cur = raw[i] ?? 0
    const next = raw[Math.min(n - 1, i + 1)] ?? 0
    const v = (prev + cur * 2 + next) / 4
    smooth[i] = v
    if (v > maxVal) maxVal = v
  }
  if (maxVal <= 0) return null

  const width = 1000
  const height = 34
  const padTop = 4
  const points = smooth.map((v, idx) => {
    const x = (idx / (n - 1)) * width
    const y = height - (v / maxVal) * (height - padTop)
    return { x, y }
  })

  let stroke = `M ${points[0]!.x.toFixed(1)} ${points[0]!.y.toFixed(1)}`
  for (let i = 1; i < points.length; i++) {
    const prev = points[i - 1]!
    const cur = points[i]!
    const midX = ((prev.x + cur.x) / 2).toFixed(1)
    const midY = ((prev.y + cur.y) / 2).toFixed(1)
    stroke += ` Q ${prev.x.toFixed(1)} ${prev.y.toFixed(1)}, ${midX} ${midY}`
  }
  const last = points[points.length - 1]!
  stroke += ` L ${last.x.toFixed(1)} ${last.y.toFixed(1)}`
  const fill = `${stroke} L ${width} ${height} L 0 ${height} Z`
  return { fill, stroke }
})

const hoverTooltipLeftPct = computed(() => Math.max(10, Math.min(90, hoverPercent.value)))

function segmentFillPct(seg: ChapterSegment): number {
  const p = progressPercent.value
  if (p <= seg.startPct) return 0
  if (p >= seg.endPct) return 100
  const span = seg.endPct - seg.startPct
  return span > 0 ? ((p - seg.startPct) / span) * 100 : 0
}

function segmentBufferPct(seg: ChapterSegment): number {
  const b = bufferedPercent.value
  if (b <= seg.startPct) return 0
  if (b >= seg.endPct) return 100
  const span = seg.endPct - seg.startPct
  return span > 0 ? ((b - seg.startPct) / span) * 100 : 0
}

function isHoveredSegment(seg: ChapterSegment): boolean {
  if (!isHoveringScrubber.value && !isScrubbing.value) return false
  return hoverPercent.value >= seg.startPct && hoverPercent.value <= seg.endPct
}

function clearControlsTimer() {
  if (controlsTimer.value !== null) {
    window.clearTimeout(controlsTimer.value)
    controlsTimer.value = null
  }
}

function clearInfoTimer() {
  if (infoTimer.value !== null) {
    window.clearTimeout(infoTimer.value)
    infoTimer.value = null
  }
}

function setInfo(message: string) {
  infoMessage.value = message
  clearInfoTimer()
  infoTimer.value = window.setTimeout(() => {
    infoMessage.value = null
  }, 2200)
}

function scheduleControlsHide() {
  clearControlsTimer()
  if (!isPlaying.value || showSettings.value || showChaptersDrawer.value || showTranscript.value || isHoveringScrubber.value) {
    showControls.value = true
    return
  }
  controlsTimer.value = window.setTimeout(() => {
    if (!isScrubbing.value && isPlaying.value && !showSettings.value && !showChaptersDrawer.value && !showTranscript.value && !isHoveringScrubber.value) {
      showControls.value = false
    }
  }, 2400)
}

function revealControls() {
  showControls.value = true
  scheduleControlsHide()
}

function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '0:00'
  const total = Math.floor(seconds)
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
  }
  return `${m}:${String(s).padStart(2, '0')}`
}

function updateBuffered() {
  const video = videoRef.value
  if (!video) return
  try {
    if (video.buffered.length > 0) {
      bufferedEnd.value = video.buffered.end(video.buffered.length - 1) || 0
    }
  } catch {
    bufferedEnd.value = 0
  }
}

function recordWatchSignal(seconds: number, dur: number) {
  if (!props.courseId || !props.elementId || dur <= 0) return
  const bucket = Math.min(99, Math.max(0, Math.floor((seconds / dur) * 100)))
  if (reportedWatchBuckets.has(bucket)) return
  reportedWatchBuckets.add(bucket)
  void invoke('video_record_signal', {
    courseId: props.courseId,
    elementId: props.elementId,
    signalKind: 'watch',
    timestampSeconds: seconds,
    durationSeconds: dur,
  }).catch(() => { /* best-effort */ })
}

function onTimeUpdate() {
  const video = videoRef.value
  if (!video) return
  currentTime.value = video.currentTime
  duration.value = video.duration || 0
  updateBuffered()
  if (isPlaying.value && duration.value > 0) {
    recordWatchSignal(video.currentTime, duration.value)
  }
  emit('timeupdate', video.currentTime, duration.value, currentChapter.value?.title ?? null)
}

function onLoadedMetadata() {
  const video = videoRef.value
  if (!video) return
  duration.value = video.duration || 0
  currentTime.value = video.currentTime || 0
  updateBuffered()
  if (pendingInitialSeek != null && duration.value > 0) {
    const target = pendingInitialSeek
    pendingInitialSeek = null
    seekTo(target)
  }
  emit('timeupdate', currentTime.value, duration.value, currentChapter.value?.title ?? null)
}

function onEnded() {
  hasEnded.value = true
  isPlaying.value = false
  showControls.value = true
  emit('complete')
}

async function togglePlay() {
  const video = videoRef.value
  if (!video) return
  try {
    if (video.paused || video.ended) {
      await video.play()
      hasEnded.value = false
      isPlaying.value = true
    } else {
      video.pause()
      isPlaying.value = false
    }
  } catch {
    setInfo(t('courses.video.unablePlay'))
  }
  scheduleControlsHide()
}

function seekTo(seconds: number) {
  const video = videoRef.value
  if (!video || duration.value <= 0) {
    pendingInitialSeek = seconds
    return
  }
  const clamped = Math.max(0, Math.min(duration.value, seconds))
  video.currentTime = clamped
  currentTime.value = clamped
  recordWatchSignal(clamped, duration.value)
  emit('timeupdate', clamped, duration.value, chapterAt(clamped)?.title ?? null)
}

function seekBy(delta: number) {
  seekTo(currentTime.value + delta)
  setInfo(`${delta > 0 ? '+' : ''}${Math.round(delta)}s`)
}

function updateHoverFromClientX(clientX: number) {
  const el = scrubberRef.value
  if (!el || duration.value <= 0) return
  const rect = el.getBoundingClientRect()
  if (rect.width <= 0) return
  const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width))
  const nextTime = ratio * duration.value
  hoverPercent.value = ratio * 100
  hoverTime.value = nextTime

  const cid = props.contentCid
  const url = videoUrl.value
  if (!cid || !url) return

  const cached = getCachedVideoThumbnail(cid, url, nextTime, duration.value)
  if (cached) hoverThumbUrl.value = cached

  const reqId = ++hoverThumbRequestId
  void requestVideoThumbnail(cid, url, nextTime, duration.value).then((dataUrl) => {
    if (reqId === hoverThumbRequestId && dataUrl) {
      hoverThumbUrl.value = dataUrl
    }
  })
}

function onScrubberPointerMove(event: PointerEvent) {
  isHoveringScrubber.value = true
  revealControls()
  updateHoverFromClientX(event.clientX)
  if (isScrubbing.value) {
    scrubTime.value = hoverTime.value
  }
}

function onScrubberPointerLeave() {
  if (!isScrubbing.value) {
    isHoveringScrubber.value = false
    scheduleControlsHide()
  }
}

function onScrubberPointerDown(event: PointerEvent) {
  const el = scrubberRef.value
  if (!el || duration.value <= 0) return
  el.setPointerCapture?.(event.pointerId)
  isScrubbing.value = true
  isHoveringScrubber.value = true
  revealControls()
  updateHoverFromClientX(event.clientX)
  scrubTime.value = hoverTime.value
}

function onScrubberPointerUp(event: PointerEvent) {
  if (!isScrubbing.value) return
  const el = scrubberRef.value
  el?.releasePointerCapture?.(event.pointerId)
  updateHoverFromClientX(event.clientX)
  isScrubbing.value = false
  seekTo(hoverTime.value)
  scheduleControlsHide()
}

function onScrubberKeydown(event: KeyboardEvent) {
  if (event.key === 'ArrowLeft') {
    event.preventDefault()
    seekBy(-5)
  } else if (event.key === 'ArrowRight') {
    event.preventDefault()
    seekBy(5)
  } else if (event.key === 'Home') {
    event.preventDefault()
    seekTo(0)
  } else if (event.key === 'End' && duration.value > 0) {
    event.preventDefault()
    seekTo(duration.value)
  }
}

function setPlaybackRate(rate: string) {
  const video = videoRef.value
  const numeric = Number(rate)
  if (!video || Number.isNaN(numeric)) return
  video.playbackRate = numeric
  activeSpeed.value = rate
  setInfo(t('courses.video.speedInfo', { label: speedOptions.value.find((s) => s.id === rate)?.label ?? `${rate}x` }))
}

function toggleMute() {
  const video = videoRef.value
  if (!video) return
  isMuted.value = !isMuted.value
  video.muted = isMuted.value
}

function onVolumeInput(event: Event) {
  const video = videoRef.value
  if (!video) return
  const target = event.target as HTMLInputElement
  const next = Math.max(0, Math.min(1, Number(target.value)))
  volume.value = next
  video.volume = next
  if (next === 0) {
    isMuted.value = true
    video.muted = true
  } else if (isMuted.value) {
    isMuted.value = false
    video.muted = false
  }
}

async function toggleFullscreen() {
  const wrapper = wrapperRef.value
  const video = videoRef.value as (HTMLVideoElement & {
    webkitEnterFullscreen?: () => void
    webkitExitFullscreen?: () => void
    webkitDisplayingFullscreen?: boolean
  }) | null
  if (!wrapper) return

  if (isFullscreen.value && document.fullscreenElement && typeof document.exitFullscreen === 'function') {
    try { await document.exitFullscreen() } catch { /* ignore */ }
    return
  }
  if (video?.webkitDisplayingFullscreen) {
    try { video.webkitExitFullscreen?.() } catch { /* ignore */ }
    return
  }
  if (pseudoFullscreen.value) {
    pseudoFullscreen.value = false
    return
  }

  if (isTouchDevice.value && typeof video?.webkitEnterFullscreen === 'function') {
    try {
      video.webkitEnterFullscreen()
      return
    } catch {
      /* fall through */
    }
  }

  if (typeof wrapper.requestFullscreen === 'function') {
    try {
      await wrapper.requestFullscreen()
      try {
        const orient = (screen as Screen & { orientation?: { lock?: (o: string) => Promise<void> } }).orientation
        await orient?.lock?.('landscape')
      } catch { /* orientation lock not supported */ }
      return
    } catch {
      /* fall through to pseudo */
    }
  }

  pseudoFullscreen.value = true
  try {
    const orient = (screen as Screen & { orientation?: { lock?: (o: string) => Promise<void> } }).orientation
    await orient?.lock?.('landscape')
  } catch { /* orientation lock not allowed outside fullscreen */ }
}

async function togglePiP() {
  const video = videoRef.value
  if (!video) return
  const doc = document as Document & {
    pictureInPictureEnabled?: boolean
    pictureInPictureElement?: Element | null
    exitPictureInPicture?: () => Promise<void>
  }

  if (!doc.pictureInPictureEnabled) {
    setInfo(t('courses.video.pipUnavailable'))
    return
  }

  try {
    if (doc.pictureInPictureElement) {
      await doc.exitPictureInPicture?.()
    } else {
      await (video as HTMLVideoElement & { requestPictureInPicture?: () => Promise<void> }).requestPictureInPicture?.()
    }
  } catch {
    setInfo(t('courses.video.pipUnavailable'))
  }
}

function selectQuality(option: QualityOption) {
  if (option.needsTranscoding) {
    setInfo(t('courses.video.qualitySoon', { label: option.label }))
    activeQuality.value = option.id
    return
  }
  activeQuality.value = option.id
  setInfo(t('courses.video.qualityInfo', { label: option.label }))
}

function triggerAddNote() {
  const video = videoRef.value
  if (video && !video.paused) {
    video.pause()
    isPlaying.value = false
  }
  emit('add-note', {
    seconds: Math.floor(currentTime.value),
    duration: duration.value,
    chapterTitle: currentChapter.value?.title ?? null,
  })
}

async function loadMetadataExtras() {
  reportedWatchBuckets.clear()
  chapters.value = []
  signals.value = null
  if (props.elementId) {
    invoke<VideoChapterRecord[]>('list_video_chapters', { elementId: props.elementId })
      .then((rows) => { chapters.value = Array.isArray(rows) ? rows : [] })
      .catch(() => { chapters.value = [] })
  }
  if (props.courseId && props.elementId) {
    invoke<VideoSignalsSummary>('video_get_signals', {
      courseId: props.courseId,
      elementId: props.elementId,
    })
      .then((summary) => { signals.value = summary })
      .catch(() => { signals.value = null })
  }
}

async function loadVideo() {
  const cid = props.contentCid
  hoverThumbUrl.value = null
  download.value = null
  if (!cid) {
    if (videoUrl.value?.startsWith('blob:')) URL.revokeObjectURL(videoUrl.value)
    videoUrl.value = null
    loading.value = false
    return
  }

  loading.value = true
  error.value = null
  const unlisten = await listen<{ hash: string; done: number; total: number }>(
    'video-download-progress',
    ({ payload }) => {
      if (payload.hash !== cid || props.contentCid !== cid) return
      download.value = { state: 'downloading', done: payload.done, total: payload.total }
    },
  ).catch(() => null)
  try {
    const filePath = await invoke<string>('content_cache_file', { identifier: cid })
    if (props.contentCid !== cid) return
    const assetUrl = convertFileSrc(filePath)

    const resp = await fetch(assetUrl)
    if (!resp.ok) throw new Error(`asset fetch ${resp.status}`)
    const blob = await resp.blob()
    if (props.contentCid !== cid) return
    const nextUrl = URL.createObjectURL(blob)

    if (videoUrl.value?.startsWith('blob:')) URL.revokeObjectURL(videoUrl.value)
    videoUrl.value = nextUrl
    hasEnded.value = false
    currentTime.value = 0
    duration.value = 0
    bufferedEnd.value = 0
    if (props.initialTimestamp != null && props.initialTimestamp > 0) {
      pendingInitialSeek = props.initialTimestamp
    }
    download.value = null
  } catch (e) {
    if (props.contentCid !== cid) return
    const failure = parseDownloadError(e)
    if (failure?.kind === 'need-space') {
      download.value = { state: 'space', needed: failure.needed }
    } else if (failure?.kind === 'unavailable') {
      download.value = { state: 'connection' }
    } else {
      download.value = null
      error.value = t('courses.video.loadFailed')
    }
    videoUrl.value = null
  } finally {
    unlisten?.()
    if (props.contentCid === cid) loading.value = false
  }
}

function onVideoError() {
  const me = videoRef.value?.error
  error.value = me
    ? t('courses.video.errorCode', { code: me.code })
    : t('courses.video.errorUnavailable')
}

function onContainerClick() {
  if (showChaptersDrawer.value) {
    showChaptersDrawer.value = false
    return
  }
  if (showSettings.value) {
    showSettings.value = false
    return
  }
  togglePlay()
}

function onKeydown(event: KeyboardEvent) {
  const target = event.target as HTMLElement | null
  const tag = target?.tagName?.toLowerCase()
  if (tag === 'input' || tag === 'textarea' || target?.isContentEditable) return
  if (!videoUrl.value) return

  if (event.key === ' ' || event.key.toLowerCase() === 'k') {
    event.preventDefault()
    togglePlay()
  } else if (event.key.toLowerCase() === 'j') {
    event.preventDefault()
    seekBy(-10)
  } else if (event.key.toLowerCase() === 'l') {
    event.preventDefault()
    seekBy(10)
  } else if (event.key === 'ArrowLeft') {
    event.preventDefault()
    seekBy(-5)
  } else if (event.key === 'ArrowRight') {
    event.preventDefault()
    seekBy(5)
  } else if (event.key === 'ArrowUp') {
    event.preventDefault()
    const next = Math.min(1, volume.value + 0.05)
    volume.value = next
    const v = videoRef.value
    if (v) {
      v.volume = next
      if (next > 0 && isMuted.value) {
        isMuted.value = false
        v.muted = false
      }
    }
  } else if (event.key === 'ArrowDown') {
    event.preventDefault()
    const next = Math.max(0, volume.value - 0.05)
    volume.value = next
    const v = videoRef.value
    if (v) {
      v.volume = next
      if (next === 0) {
        isMuted.value = true
        v.muted = true
      }
    }
  } else if (event.key.toLowerCase() === 'm') {
    event.preventDefault()
    toggleMute()
  } else if (event.key.toLowerCase() === 'f') {
    event.preventDefault()
    toggleFullscreen()
  } else if (event.key === 'Escape' && pseudoFullscreen.value) {
    event.preventDefault()
    pseudoFullscreen.value = false
  } else if (event.key.toLowerCase() === 'c') {
    if (!hasCaptions.value) return
    event.preventDefault()
    toggleCaptions()
  } else if (event.key === '>') {
    event.preventDefault()
    const idx = speedOptions.value.findIndex((s) => s.id === activeSpeed.value)
    const next = Math.min(speedOptions.value.length - 1, idx + 1)
    setPlaybackRate(speedOptions.value[next]!.id)
  } else if (event.key === '<') {
    event.preventDefault()
    const idx = speedOptions.value.findIndex((s) => s.id === activeSpeed.value)
    const next = Math.max(0, idx - 1)
    setPlaybackRate(speedOptions.value[next]!.id)
  }
}

function onFullscreenChange() {
  isFullscreen.value = !!document.fullscreenElement
}

function onPiPEnter() {
  isPiP.value = true
}

function onPiPLeave() {
  isPiP.value = false
}

defineExpose({ seekTo })

onMounted(() => {
  void loadVideo()
  void loadMetadataExtras()
  window.addEventListener('keydown', onKeydown)
  document.addEventListener('fullscreenchange', onFullscreenChange)
})

watch(videoRef, (video, prev) => {
  const vPrev = prev as (HTMLVideoElement & {
    _alexWebkitBegin?: EventListener
    _alexWebkitEnd?: EventListener
  }) | null
  if (vPrev?._alexWebkitBegin) {
    vPrev.removeEventListener('webkitbeginfullscreen', vPrev._alexWebkitBegin)
  }
  if (vPrev?._alexWebkitEnd) {
    vPrev.removeEventListener('webkitendfullscreen', vPrev._alexWebkitEnd)
  }

  const v = video as (HTMLVideoElement & {
    _alexWebkitBegin?: EventListener
    _alexWebkitEnd?: EventListener
  }) | null
  if (!v) return
  v.volume = volume.value
  v.muted = isMuted.value
  v._alexWebkitBegin = () => {
    isFullscreen.value = true
  }
  v._alexWebkitEnd = () => {
    isFullscreen.value = false
  }
  v.addEventListener('webkitbeginfullscreen', v._alexWebkitBegin)
  v.addEventListener('webkitendfullscreen', v._alexWebkitEnd)
})

watch(() => props.contentCid, (_next, prev) => {
  if (prev) disposeVideoThumbnails(prev)
  void loadVideo()
})

watch(() => [props.courseId, props.elementId], () => {
  void loadMetadataExtras()
})

watch(() => props.notes?.length, () => {
  if (props.courseId && props.elementId) {
    invoke<VideoSignalsSummary>('video_get_signals', {
      courseId: props.courseId,
      elementId: props.elementId,
    })
      .then((summary) => { signals.value = summary })
      .catch(() => {})
  }
})

watch(() => props.seekRequest, (req) => {
  if (req && Number.isFinite(req.seconds)) {
    seekTo(req.seconds)
  }
})

watch(isPlaying, () => {
  scheduleControlsHide()
})

watch(pseudoFullscreen, (enabled) => {
  document.body.style.overflow = enabled ? 'hidden' : ''
  if (!enabled) {
    try {
      const orient = (screen as Screen & { orientation?: { unlock?: () => void } }).orientation
      orient?.unlock?.()
    } catch { /* noop */ }
  }
})

onUnmounted(() => {
  if (props.contentCid) disposeVideoThumbnails(props.contentCid)
  if (videoUrl.value?.startsWith('blob:')) URL.revokeObjectURL(videoUrl.value)
  document.body.style.overflow = ''
  clearControlsTimer()
  clearInfoTimer()
  window.removeEventListener('keydown', onKeydown)
  document.removeEventListener('fullscreenchange', onFullscreenChange)
})
</script>

<template>
  <div
    class="video-player"
    :class="fitContainer ? 'flex h-full min-h-0 w-full flex-col overflow-hidden bg-black' : 'w-full'"
  >
    <VideoDownloadState v-if="download" :download="download" @retry="loadVideo" />

    <div v-else-if="loading" class="flex flex-1 min-h-[220px] items-center justify-center bg-black/90">
      <AppSpinner :label="t('courses.video.loading')" />
    </div>

    <div v-else-if="error" class="flex flex-1 min-h-[220px] items-center justify-center p-4 text-sm text-destructive">
      {{ error }}
    </div>

    <div
      v-else-if="videoUrl"
      ref="wrapperRef"
      class="group relative overflow-clip bg-black"
      :class="[
        pseudoFullscreen
          ? 'fixed inset-0 z-[80] flex h-dvh w-screen items-center justify-center rounded-none'
          : fitContainer
            ? 'flex flex-1 min-h-0 w-full items-center justify-center'
            : 'aspect-video w-full',
      ]"
      @mousemove="revealControls"
      @mouseleave="scheduleControlsHide"
      @click="onContainerClick"
      @dblclick.stop="toggleFullscreen"
    >
      <video
        ref="videoRef"
        :src="videoUrl"
        class="h-full w-full object-contain"
        playsinline
        webkit-playsinline="true"
        preload="metadata"
        @timeupdate="onTimeUpdate"
        @loadedmetadata="onLoadedMetadata"
        @progress="updateBuffered"
        @ended="onEnded"
        @play="isPlaying = true"
        @pause="isPlaying = false"
        @error="onVideoError"
        @enterpictureinpicture="onPiPEnter"
        @leavepictureinpicture="onPiPLeave"
      />

      <!-- Transient feedback pill (seek +/-10s, speed change, etc.) -->
      <div v-if="infoMessage" class="pointer-events-none absolute left-1/2 top-1/2 z-20 -translate-x-1/2 -translate-y-1/2 rounded-md bg-black/75 px-3 py-1.5 text-xs font-medium text-white">
        {{ infoMessage }}
      </div>

      <!-- Center Play Overlay -->
      <button
        v-if="!isPlaying"
        type="button"
        class="absolute left-1/2 top-1/2 z-10 flex h-16 w-16 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full bg-black/65 text-white backdrop-blur-sm transition hover:scale-105 hover:bg-black/80"
        :aria-label="t('courses.video.play')"
        @click.stop="togglePlay"
      >
        <svg class="h-8 w-8 translate-x-0.5" fill="currentColor" viewBox="0 0 24 24" aria-hidden="true">
          <path d="M8 5.14v14l11-7z" />
        </svg>
      </button>

      <!-- Chapters Drawer Overlay -->
      <Transition
        enter-active-class="transition duration-(--duration-fast) ease-out"
        enter-from-class="translate-x-full opacity-0"
        enter-to-class="translate-x-0 opacity-100"
        leave-active-class="transition duration-(--duration-fast) ease-in"
        leave-from-class="translate-x-0 opacity-100"
        leave-to-class="translate-x-full opacity-0"
      >
        <aside
          v-if="showChaptersDrawer && hasNamedChapters"
          class="absolute end-3 top-3 z-30 flex w-72 max-w-[calc(100%-1.5rem)] flex-col overflow-hidden rounded-xl border border-white/15 bg-black/90 text-white shadow-2xl backdrop-blur-md"
          :class="hasCaptions ? 'bottom-32 sm:bottom-20' : 'bottom-20'"
          @click.stop
        >
          <div class="flex items-center justify-between border-b border-white/10 px-3.5 py-2.5">
            <span class="text-xs font-semibold uppercase tracking-wider text-white/80">
              {{ t('courses.video.chaptersTitle', { count: chapterSegments.length }) }}
            </span>
            <button
              type="button"
              class="rounded p-1 text-white/70 hover:bg-white/10 hover:text-white"
              :aria-label="t('common.actions.close')"
              @click="showChaptersDrawer = false"
            >
              <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
              </svg>
            </button>
          </div>
          <div class="flex-1 overflow-y-auto p-1.5 space-y-0.5">
            <button
              v-for="(seg, idx) in chapterSegments"
              :key="seg.id"
              type="button"
              class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-start text-xs transition-colors"
              :class="currentChapter?.id === seg.id ? 'bg-primary/25 text-white font-medium' : 'text-white/80 hover:bg-white/10'"
              @click="seekTo(seg.start); showChaptersDrawer = false"
            >
              <span class="shrink-0 rounded bg-white/10 px-1.5 py-0.5 font-mono text-[11px] text-white/90">
                {{ formatTime(seg.start) }}
              </span>
              <span class="min-w-0 flex-1 truncate">{{ seg.title || `${idx + 1}` }}</span>
            </button>
          </div>
        </aside>
      </Transition>

      <!-- Transcript: the captions as text, each line a place to jump to -->
      <Transition
        enter-active-class="transition duration-(--duration-fast) ease-out"
        enter-from-class="translate-x-full opacity-0"
        enter-to-class="translate-x-0 opacity-100"
        leave-active-class="transition duration-(--duration-fast) ease-in"
        leave-from-class="translate-x-0 opacity-100"
        leave-to-class="translate-x-full opacity-0"
      >
        <aside
          v-if="showTranscript && hasCaptions"
          class="absolute bottom-32 end-3 top-3 z-30 flex w-80 sm:bottom-20 max-w-[calc(100%-1.5rem)] flex-col overflow-hidden rounded-xl border border-white/15 bg-black/90 text-white shadow-2xl backdrop-blur-md"
          :aria-label="t('courses.video.transcript')"
          data-testid="video-transcript"
          @click.stop
        >
          <div class="flex items-center justify-between border-b border-white/10 px-3.5 py-2.5">
            <span class="text-sm font-semibold">{{ t('courses.video.transcript') }}</span>
            <button
              type="button"
              class="rounded p-1 text-white/70 hover:bg-white/10 hover:text-white"
              :aria-label="t('common.actions.close')"
              @click="showTranscript = false"
            >
              <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
              </svg>
            </button>
          </div>
          <div ref="transcriptRef" class="relative flex-1 scheme-dark overflow-y-auto p-1.5" :lang="captionTrack?.lang">
            <button
              v-for="(cue, index) in captionCues"
              :key="index"
              type="button"
              class="flex w-full items-start gap-2.5 rounded-lg px-2.5 py-1.5 text-start text-sm leading-relaxed transition-colors"
              :class="index === activeCue ? 'bg-white/20 text-white' : 'text-white/80 hover:bg-white/10'"
              :aria-current="index === activeCue || undefined"
              @click="seekTo(cue.start_ms / 1000)"
            >
              <span class="shrink-0 pt-0.5 font-mono text-xs text-white/70">{{ formatTime(cue.start_ms / 1000) }}</span>
              <span class="min-w-0 flex-1" dir="auto">{{ cue.text }}</span>
            </button>
          </div>
        </aside>
      </Transition>

      <!-- The caption on screen. It rises above the controls while they show. -->
      <div
        v-if="captionText"
        class="pointer-events-none absolute inset-x-0 z-10 flex justify-center px-4 transition-[bottom] duration-(--duration-base)"
        :class="[showControls ? 'bottom-36 sm:bottom-26' : 'bottom-4', { 'max-sm:hidden sm:end-[20.5rem]': showTranscript }]"
      >
        <p
          class="max-w-[42rem] whitespace-pre-line text-balance rounded-md bg-black/80 px-3 py-1.5 text-center text-base leading-snug text-white sm:text-lg"
          :lang="captionTrack?.lang"
          dir="auto"
          data-testid="video-caption"
        >{{ captionText }}</p>
      </div>

      <!-- Bottom Control Chrome -->
      <div
        class="absolute inset-x-0 bottom-0 z-20 bg-gradient-to-t from-black/90 via-black/55 to-transparent px-3 pb-2.5 pt-12 text-white transition-opacity duration-(--duration-base)"
        :class="showControls ? 'opacity-100' : 'pointer-events-none opacity-0'"
        @click.stop
      >
        <!-- Scrubber Area: Replay Graph + Hover Thumbnail Card + Segmented Chapter Track + Note Pins -->
        <div
          ref="scrubberRef"
          role="slider"
          tabindex="0"
          :aria-label="t('courses.video.seekTimeline')"
          :aria-valuemin="0"
          :aria-valuemax="Math.floor(duration)"
          :aria-valuenow="Math.floor(effectiveTime)"
          :aria-valuetext="formatTime(effectiveTime)"
          class="relative mb-2 select-none pt-7 pb-1.5 cursor-pointer touch-none"
          @pointermove="onScrubberPointerMove"
          @pointerleave="onScrubberPointerLeave"
          @pointerdown="onScrubberPointerDown"
          @pointerup="onScrubberPointerUp"
          @keydown="onScrubberKeydown"
        >
          <!-- Hover Preview Card (On-device Frame Thumbnail + Timestamp + Chapter + Note Hint) -->
          <div
            v-if="(isHoveringScrubber || isScrubbing) && duration > 0"
            class="pointer-events-none absolute bottom-full mb-1.5 z-30 -translate-x-1/2 flex flex-col items-center"
            :style="{ left: `${hoverTooltipLeftPct}%` }"
          >
            <div class="w-[172px] overflow-hidden rounded-lg border border-white/20 bg-black/95 shadow-2xl">
              <div class="relative aspect-video w-full bg-zinc-900">
                <img
                  v-if="hoverThumbUrl"
                  :src="hoverThumbUrl"
                  alt=""
                  class="h-full w-full object-cover"
                >
                <div v-else class="flex h-full w-full items-center justify-center text-[11px] font-mono text-white/50">
                  {{ formatTime(hoverTime) }}
                </div>
                <span class="absolute bottom-1 right-1 rounded bg-black/80 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-white">
                  {{ formatTime(hoverTime) }}
                </span>
              </div>
              <div v-if="hoveredChapter?.title || hoveredNotePin" class="space-y-0.5 px-2 py-1.5 text-center">
                <p v-if="hoveredChapter?.title" class="truncate text-[11px] font-medium text-white">
                  {{ hoveredChapter.title }}
                </p>
                <p
                  v-if="hoveredNotePin"
                  class="truncate text-[10px] font-medium"
                  :class="hoveredNotePin.kind === 'personal' ? 'text-emerald-400' : 'text-amber-300'"
                >
                  {{ hoveredNotePin.label }}
                </p>
              </div>
            </div>
          </div>

          <!-- YouTube-style Hover Engagement / Replay Graph -->
          <svg
            v-if="engagementGraphPath"
            viewBox="0 0 1000 34"
            preserveAspectRatio="none"
            class="pointer-events-none absolute inset-x-0 bottom-3.5 h-7 w-full transition-opacity duration-(--duration-base)"
            :class="isHoveringScrubber || isScrubbing ? 'opacity-90' : 'opacity-0'"
            aria-hidden="true"
          >
            <path :d="engagementGraphPath.fill" fill="rgba(255, 255, 255, 0.22)" />
            <path :d="engagementGraphPath.stroke" fill="none" stroke="rgba(255, 255, 255, 0.55)" stroke-width="2" />
          </svg>

          <!-- Segmented Progress Track -->
          <div class="relative flex h-2.5 w-full items-center gap-[3px]">
            <div
              v-for="seg in chapterSegments.length ? chapterSegments : [{ id: 'empty', title: '', start: 0, end: 1, startPct: 0, endPct: 100 }]"
              :key="seg.id"
              class="relative overflow-hidden rounded-full bg-white/25 transition-all duration-(--duration-fast)"
              :class="isHoveredSegment(seg) ? 'h-2' : 'h-1.5'"
              :style="{ flexGrow: Math.max(0.5, seg.endPct - seg.startPct) }"
            >
              <!-- Buffered -->
              <div
                class="absolute inset-y-0 start-0 bg-white/40"
                :style="{ width: `${segmentBufferPct(seg)}%` }"
              />
              <!-- Played -->
              <div
                class="absolute inset-y-0 start-0 bg-primary"
                :style="{ width: `${segmentFillPct(seg)}%` }"
              />
            </div>

            <!-- Udemy-style Popular Note Spots (Amber Diamonds/Pins) -->
            <button
              v-for="spot in popularSpots"
              :key="`pop-${spot.bucket}`"
              type="button"
              class="absolute top-1/2 z-10 h-2.5 w-2.5 -translate-x-1/2 -translate-y-1/2 rotate-45 rounded-[2px] border border-black/60 bg-amber-400 shadow transition-transform hover:scale-125"
              :style="{ left: `${spot.pct}%` }"
              :title="t('courses.video.popularNoteSpot', { count: spot.count })"
              @pointerdown.stop
              @click.stop="seekTo(spot.seconds)"
            />

            <!-- Personal Note Pins (Emerald Dots) -->
            <button
              v-for="pin in personalNotePins"
              :key="`note-${pin.id}`"
              type="button"
              class="absolute top-1/2 z-10 h-2.5 w-2.5 -translate-x-1/2 -translate-y-1/2 rounded-full border border-black/70 bg-emerald-400 shadow transition-transform hover:scale-125"
              :style="{ left: `${pin.pct}%` }"
              :title="`${formatTime(pin.seconds)} · ${pin.title}`"
              @pointerdown.stop
              @click.stop="seekTo(pin.seconds)"
            />

            <!-- Playhead Knob -->
            <span
              class="pointer-events-none absolute top-1/2 z-20 h-3.5 w-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-primary shadow ring-2 ring-white transition-transform duration-(--duration-fast)"
              :class="isHoveringScrubber || isScrubbing ? 'scale-100' : 'scale-0 group-hover:scale-90'"
              :style="{ left: `${progressPercent}%` }"
            />
          </div>
        </div>

        <!-- Controls Row -->
        <div class="flex items-center gap-1.5" :class="{ 'max-sm:flex-wrap': hasCaptions }">
          <button type="button" class="video-icon-btn" :aria-label="isPlaying ? t('courses.video.pause') : t('courses.video.play')" @click="togglePlay">
            <svg v-if="isPlaying" class="h-5 w-5" fill="currentColor" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M6 5h4v14H6zM14 5h4v14h-4z" />
            </svg>
            <svg v-else class="h-5 w-5" fill="currentColor" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M8 5.14v14l11-7z" />
            </svg>
          </button>

          <button type="button" class="video-icon-btn" :aria-label="t('courses.video.back10')" @click="seekBy(-10)">
            <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.7" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M12 8V4l-4 4 4 4V8c2.761 0 5 2.239 5 5a5 5 0 01-9.163 2.748" />
            </svg>
          </button>

          <button type="button" class="video-icon-btn" :aria-label="t('courses.video.forward10')" @click="seekBy(10)">
            <svg class="h-5 w-5 scale-x-[-1]" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.7" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M12 8V4l-4 4 4 4V8c2.761 0 5 2.239 5 5a5 5 0 01-9.163 2.748" />
            </svg>
          </button>

          <button type="button" class="video-icon-btn" :aria-label="isMuted ? t('courses.video.unmute') : t('courses.video.mute')" @click="toggleMute">
            <svg v-if="isMuted || volume === 0" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M11 5 6 9H3v6h3l5 4V5Zm5 5-4 4m0-4 4 4" />
            </svg>
            <svg v-else class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M11 5 6 9H3v6h3l5 4V5Zm4 4a3 3 0 0 1 0 6m2.5-8.5a6 6 0 0 1 0 11" />
            </svg>
          </button>

          <input
            v-if="!isTouchDevice"
            class="yt-range h-1.5 w-16 rounded-full"
            type="range"
            min="0"
            max="1"
            step="0.01"
            :value="isMuted ? 0 : volume"
            :style="{ '--played': `${volumePercent}%` }"
            :aria-label="t('courses.video.volume')"
            @input="onVolumeInput"
          >

          <span class="ms-1 shrink-0 text-xs font-mono text-white/90">
            {{ formatTime(currentTime) }} / {{ formatTime(duration) }}
          </span>

          <!-- Active Chapter Pill (opens jumpable Chapters drawer) -->
          <button
            v-if="hasNamedChapters && currentChapter"
            type="button"
            class="ms-2 hidden sm:inline-flex max-w-[14rem] items-center gap-1 rounded-full bg-white/10 px-2.5 py-1 text-xs font-medium text-white/95 transition-colors hover:bg-white/20"
            :aria-expanded="showChaptersDrawer"
            @click="openPanel('chapters')"
          >
            <span class="truncate">{{ currentChapter.title }}</span>
            <svg class="h-3.5 w-3.5 shrink-0 opacity-80" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
              <path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" />
            </svg>
          </button>

          <div
            class="ms-auto flex items-center gap-1"
            :class="{ 'max-sm:w-full max-sm:justify-end': hasCaptions }"
          >
            <!-- Quick Timestamped Note button inside video player -->
            <button
              v-if="canTakeNotes"
              type="button"
              class="inline-flex items-center gap-1 rounded-md bg-white/12 px-2 py-1 text-xs font-medium text-white/95 transition-colors hover:bg-white/22"
              :title="t('courses.video.addNoteAt', { time: formatTime(currentTime) })"
              @click="triggerAddNote"
            >
              <svg class="h-3.5 w-3.5 text-emerald-400" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M12 4v16m8-8H4" />
              </svg>
              <span class="hidden sm:inline">{{ t('courses.video.noteAt', { time: formatTime(currentTime) }) }}</span>
            </button>

            <!-- Chapters list toggle for small screens when chapters exist -->
            <button
              v-if="hasNamedChapters"
              type="button"
              class="video-icon-btn sm:hidden"
              :aria-label="t('courses.video.chaptersButton')"
              @click="openPanel('chapters')"
            >
              <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M4 6h16M4 12h16M4 18h10" />
              </svg>
            </button>

            <button
              v-if="hasCaptions"
              type="button"
              class="video-icon-btn"
              :aria-label="t('courses.video.transcript')"
              :aria-expanded="showTranscript"
              @click="openPanel('transcript')"
            >
              <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M6 3h12v18H6V3Zm3 5h6m-6 4h6m-6 4h3" />
              </svg>
            </button>

            <button
              v-if="hasCaptions"
              type="button"
              class="video-icon-btn"
              :aria-label="t('courses.video.captions')"
              :aria-pressed="captionsOn"
              @click="toggleCaptions"
            >
              <svg class="h-5 w-5" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <rect x="3" y="5" width="18" height="14" rx="2" :fill="captionsOn ? 'currentColor' : 'none'" />
                <path :class="captionsOn ? 'stroke-black' : ''" fill="none" d="M10.5 10.5a2 2 0 1 0 0 3m6-3a2 2 0 1 0 0 3" />
              </svg>
            </button>

            <div class="relative">
              <button
                type="button"
                class="video-icon-btn"
                :aria-label="t('courses.video.settings')"
                @click="openPanel('settings')"
              >
                <svg class="h-[1.35rem] w-[1.35rem]" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M4 6h10" />
                  <path stroke-linecap="round" stroke-linejoin="round" d="M4 12h16" />
                  <path stroke-linecap="round" stroke-linejoin="round" d="M4 18h10" />
                  <circle cx="16" cy="6" r="2" />
                  <circle cx="10" cy="12" r="2" />
                  <circle cx="16" cy="18" r="2" />
                </svg>
              </button>

              <div v-if="showSettings" class="absolute bottom-10 end-0 max-h-72 w-60 overflow-y-auto rounded-lg border border-white/10 bg-black/92 p-2 shadow-xl backdrop-blur-md">
                <div class="px-2 py-1 text-[11px] uppercase tracking-wide text-white/60">{{ $t('courses.video.playbackSpeed') }}</div>
                <button
                  v-for="speed in speedOptions"
                  :key="speed.id"
                  type="button"
                  class="flex w-full items-center justify-between rounded px-2 py-1.5 text-start text-sm hover:bg-white/10"
                  @click="setPlaybackRate(speed.id)"
                >
                  <span>{{ speed.label }}</span>
                  <span v-if="activeSpeed === speed.id" class="text-xs text-primary">{{ $t('courses.video.active') }}</span>
                </button>

                <template v-if="(captions?.length ?? 0) > 1">
                  <div class="mt-2 px-2 py-1 text-[11px] uppercase tracking-wide text-white/60">{{ $t('courses.video.captions') }}</div>
                  <button
                    v-for="option in captions"
                    :key="option.lang"
                    type="button"
                    class="flex w-full items-center justify-between rounded px-2 py-1.5 text-start text-sm hover:bg-white/10"
                    @click="chooseCaptions(option.lang)"
                  >
                    <span>{{ languageName(option.lang, locale) }}</span>
                    <span v-if="captionsOn && captionTrack?.lang === option.lang" class="text-xs text-primary">{{ $t('courses.video.active') }}</span>
                  </button>
                </template>

                <div class="mt-2 px-2 py-1 text-[11px] uppercase tracking-wide text-white/60">{{ $t('courses.video.quality') }}</div>
                <button
                  v-for="quality in qualityOptions"
                  :key="quality.id"
                  type="button"
                  class="flex w-full items-center justify-between rounded px-2 py-1.5 text-start text-sm hover:bg-white/10"
                  @click="selectQuality(quality)"
                >
                  <span>{{ quality.label }}</span>
                  <span v-if="quality.needsTranscoding" class="text-[10px] text-white/50">{{ $t('courses.video.soon') }}</span>
                  <span v-else-if="activeQuality === quality.id" class="text-xs text-primary">{{ $t('courses.video.active') }}</span>
                </button>
              </div>
            </div>

            <button v-if="!isTouchDevice" type="button" class="video-icon-btn" :aria-label="t('courses.video.pip')" @click="togglePiP">
              <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M3 5h18v14H3V5Zm11 6h6v5h-6v-5Z" />
              </svg>
            </button>

            <button type="button" class="video-icon-btn" :aria-label="t('courses.video.fullscreen')" @click="toggleFullscreen">
              <svg v-if="!fullscreenActive" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" />
              </svg>
              <svg v-else class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M9 4H4v5M20 9V4h-5M15 20h5v-5M4 15v5h5" />
              </svg>
            </button>
          </div>
        </div>
      </div>

      <div v-if="isPiP" class="absolute end-3 top-3 rounded-md bg-black/70 px-2 py-1 text-[10px] font-medium uppercase tracking-wide text-white/90">
        PiP
      </div>
    </div>

    <div v-else class="flex flex-1 min-h-[240px] flex-col items-center justify-center rounded-lg border border-dashed border-border bg-muted/30">
      <svg class="mb-3 h-12 w-12 text-muted-foreground/50" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
        <path stroke-linecap="round" stroke-linejoin="round" d="m15.75 10.5 4.72-4.72a.75.75 0 0 1 1.28.53v11.38a.75.75 0 0 1-1.28.53l-4.72-4.72M4.5 18.75h9a2.25 2.25 0 0 0 2.25-2.25v-9a2.25 2.25 0 0 0-2.25-2.25h-9A2.25 2.25 0 0 0 2.25 7.5v9a2.25 2.25 0 0 0 2.25 2.25Z" />
      </svg>
      <p class="text-sm font-medium text-muted-foreground" :class="{ 'hidden md:block': titleInPhoneHeader }">{{ title ?? $t('courses.video.defaultTitle') }}</p>
      <p class="mt-1 text-xs text-muted-foreground/60">{{ $t('courses.video.notAvailable') }}</p>
    </div>
  </div>
</template>

<style scoped>
.video-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 0.375rem;
  padding: 0.375rem;
  color: rgba(255, 255, 255, 0.94);
  transition: background-color var(--duration-fast) ease, color var(--duration-fast) ease;
}

.video-icon-btn:hover {
  background: rgba(255, 255, 255, 0.14);
}

.yt-range {
  -webkit-appearance: none;
  appearance: none;
  background: linear-gradient(
    to right,
    var(--app-primary) 0%,
    var(--app-primary) var(--played, 0%),
    rgba(255, 255, 255, 0.25) var(--played, 0%),
    rgba(255, 255, 255, 0.25) 100%
  );
  outline: none;
}

.yt-range::-webkit-slider-thumb {
  -webkit-appearance: none;
  appearance: none;
  width: 12px;
  height: 12px;
  border-radius: 9999px;
  background: white;
  cursor: pointer;
}
</style>
