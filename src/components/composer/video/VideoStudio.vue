<script setup lang="ts">
// Makes a lesson video: a plan of scenes, each drawn by Alexandria, with a
// voice or the instructor's own recording.
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, useTemplateRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppButton, AppSpinner, ConfirmDialog } from '@/components/ui'
import { isMobilePlatform } from '@/composables/usePlatform'
import { useLocalApi } from '@/composables/useLocalApi'
import { useStudioVoice } from '@/composables/useStudioVoice'
import { firstPlan, recordingFits, useVideoProject } from '@/composables/useVideoProject'
import type { CreditText } from '@/media-studio/endcard'
import type { Clip } from '@/media-studio/encode'
import { placeScene, placeScenes } from '@/media-studio/draft'
import { MAX_SCENES, type Scene } from '@/media-studio/model'
import { openDoubts } from '@/media-studio/numbers'
import { webVtt, type SceneTiming } from '@/media-studio/timing'
import type { Course, Element } from '@/types'
import { COVER_PALETTES, COVER_PALETTE_IDS } from '@/utils/courseCover'
import DraftScenes from './DraftScenes.vue'
import SceneFields from './SceneFields.vue'
import SceneThumb from './SceneThumb.vue'
import VideoReview from './VideoReview.vue'
import VideoStage from './VideoStage.vue'
import VoiceSettings from './VoiceSettings.vue'
import { creditText } from './creditText'

const props = defineProps<{ course: Course; lesson: Element }>()
const emit = defineEmits<{ close: []; dirty: [dirty: boolean]; kept: [elementId: string] }>()
const { t, locale } = useI18n()
const { invoke } = useLocalApi()
const project = useVideoProject(props.course.id, props.lesson.id)
const { plan, timings, keptId, incomplete, unsaved, saving } = project
const voice = useStudioVoice()
const stage = useTemplateRef('stage')

const loading = ref(true)
const error = ref('')
const selected = ref(0)
const tab = ref<'scene' | 'video'>('scene')
const removing = ref(false)
const scene = computed(() => plan.value?.scenes[selected.value])

async function open() {
  try {
    await voice.refresh()
    if (!await project.open()) {
      const text = new DOMParser().parseFromString(props.lesson.content_inline ?? '', 'text/html').body.textContent ?? ''
      const palette = COVER_PALETTE_IDS.find(id => props.course.thumbnail_svg?.includes(COVER_PALETTES[id].background)) ?? 'indigo'
      const status = voice.status.value
      const speaker = status?.offered ? status.speakers.find(s => s.language.split('-')[0] === locale.value.split('-')[0]) : undefined
      plan.value = firstPlan(props.lesson.title, text, locale.value, palette, speaker?.id ?? null)
    }
  }
  catch (e) { error.value = String(e) }
  finally { loading.value = false }
}
void open()

watch([incomplete, unsaved], () => emit('dirty', incomplete.value || unsaved.value))
onBeforeUnmount(() => { work?.abort(); void project.save() })

function setScene(next: Scene) {
  if (plan.value) plan.value.scenes[selected.value] = next
}
function addScene() {
  if (!plan.value) return
  const number = plan.value.scenes.length + 1
  const title = t('instructor.studio.video.sceneNumber', { number })
  plan.value.scenes.splice(selected.value + 1, 0, { id: crypto.randomUUID(), title, narration: '', locked: false, picture: { layout: 'title', heading: title, detail: '' } })
  selected.value++
  tab.value = 'scene'
}
function move(by: number) {
  const scenes = plan.value?.scenes
  const here = scenes?.[selected.value], there = scenes?.[selected.value + by]
  if (!scenes || !here || !there) return
  scenes[selected.value] = there
  scenes[selected.value + by] = here
  selected.value += by
}
function removeScene() {
  plan.value?.scenes.splice(selected.value, 1)
  selected.value = Math.max(0, Math.min(selected.value, (plan.value?.scenes.length ?? 1) - 1))
  removing.value = false
}

// ── Drafting with AI ────────────────────────────────────────────
/** What is being drafted: every unlocked scene, or the one with this id. */
const drafting = ref<{ scene?: Scene } | null>(null)
const waiting = ref(false)
const placed = shallowRef<{ model: string, before: Scene[], after: string } | null>(null)
/** Undo is for the draft alone, so it ends with the first edit after it. */
const canUndo = computed(() => placed.value !== null && placed.value.after === JSON.stringify(plan.value?.scenes))
const allLocked = computed(() => plan.value?.scenes.every(s => s.locked) ?? false)
function draft(one?: Scene) {
  stage.value?.stop()
  drafting.value = one ? { scene: one } : {}
}
function place({ reply, lesson, model }: { reply: unknown, lesson: string, model: string }) {
  if (!plan.value || !drafting.value) return
  error.value = ''
  try {
    const text = new DOMParser().parseFromString(lesson, 'text/html').body.textContent ?? ''
    const before = plan.value.scenes
    const only = drafting.value.scene
    const after = only ? placeScene(plan.value, only.id, reply, text) : placeScenes(plan.value, reply, text)
    plan.value.scenes = after
    placed.value = { model, before, after: JSON.stringify(after) }
    if (!only) selected.value = 0
  }
  catch { error.value = t('instructor.studio.video.draft.misfit') }
  drafting.value = null
  tab.value = 'scene'
}
function undoDraft() {
  if (!plan.value || !placed.value) return
  plan.value.scenes = placed.value.before
  selected.value = Math.min(selected.value, placed.value.before.length - 1)
  placed.value = null
}
const doubted = computed(() => plan.value?.scenes.flatMap((s, i) => (openDoubts(s).length ? [i + 1] : [])) ?? [])

const canSpeak = computed(() => Boolean(plan.value?.voice) && voice.status.value?.offered === true && voice.status.value.state === 'ready')
const hasSound = (s: Scene) => (s.recording ? recordingFits(s) : canSpeak.value)
const silent = computed(() => plan.value?.scenes.flatMap((s, i) => (hasSound(s) ? [] : [i])) ?? [])
/** The sound of a scene for a preview. Without one the picture still plays. */
async function sound(index: number, signal: AbortSignal): Promise<readonly Clip[]> {
  const wanted = plan.value?.scenes[index]
  return wanted && hasSound(wanted) ? project.voice(wanted, signal) : []
}

// ── Making the file ─────────────────────────────────────────────
interface Made { bytes: Uint8Array<ArrayBuffer>, seconds: number, revision: number, timings: SceneTiming[], credit: CreditText }
const made = shallowRef<Made | null>(null)
const reviewing = ref(false)
const making = ref<{ step: 'voice' | 'picture', share: number } | null>(null)
const keeping = ref(false)
const keepError = ref('')
let work: AbortController | undefined

const replaces = computed(() => keptId.value !== null || (props.lesson.element_type === 'video' && Boolean(props.lesson.content_cid)))

async function make() {
  stage.value?.stop()
  error.value = ''
  await project.save()
  if (!plan.value || incomplete.value || unsaved.value) return
  const mine = work = new AbortController()
  making.value = { step: 'voice', share: 0 }
  try {
    const now = plan.value
    const clips: Clip[][] = []
    for (const [i, s] of now.scenes.entries()) {
      clips.push(await project.voice(s, mine.signal))
      mine.signal.throwIfAborted()
      making.value = { step: 'voice', share: (i + 1) / now.scenes.length }
    }
    const revision = project.revision.value
    const credit = await creditText(await project.credit(), props.course.author_name ?? null, now.language)
    // The encoder is large and only needed here.
    const { canMakeVideo, exportVideo } = await import('@/media-studio/encode')
    if (!await canMakeVideo()) throw new Error(t('instructor.studio.video.cannotMake'))
    making.value = { step: 'picture', share: 0 }
    const placed = timings.value
    const file = await exportVideo({ plan: now, timings: placed, clips, credit, signal: mine.signal, progress: (share) => { making.value = { step: 'picture', share } } })
    made.value = { bytes: file.bytes, seconds: Math.round(file.duration), revision, timings: placed, credit }
    reviewing.value = true
  }
  catch (e) { if (!mine.signal.aborted) error.value = e instanceof Error ? e.message : String(e) }
  finally { making.value = null }
}

async function keep() {
  if (!made.value || !plan.value) return
  keeping.value = true; keepError.value = ''
  try {
    const { bytes, seconds, revision } = made.value
    const video = await project.addFile(bytes)
    const id = await invoke<string>('studio_video_keep', { video: {
      course_id: props.course.id, element_id: project.elementId.value, revision, video, seconds, language: plan.value.language,
      captions: webVtt(made.value.timings),
      chapters: plan.value.scenes.map((s, i) => ({ title: s.title, start_seconds: Math.floor(made.value!.timings[i]!.start) })),
    } })
    keptId.value = id
    emit('kept', id)
  }
  catch (e) { keepError.value = String(e) }
  finally { keeping.value = false }
}

async function select(index: number) {
  stage.value?.stop()
  await nextTick()
  selected.value = index
  tab.value = 'scene'
}
const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`
const length = computed(() => { const last = timings.value[timings.value.length - 1]; return last ? clock(last.start + last.duration) : '' })
</script>

<template>
  <section class="space-y-4" data-video-studio>
    <header class="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-4">
      <div class="min-w-0"><h2 class="truncate text-lg font-semibold">{{ t(reviewing ? 'instructor.studio.video.reviewHeading' : 'instructor.studio.video.heading') }}</h2><p class="truncate text-sm text-muted-foreground">{{ lesson.title }}</p></div>
      <div class="flex items-center gap-3"><span v-if="plan" class="text-xs" :class="incomplete ? 'text-warning-text' : 'text-muted-foreground'" role="status">{{ t(incomplete ? 'instructor.studio.video.incomplete' : unsaved || saving ? 'instructor.studio.unsaved' : 'instructor.studio.saved') }}</span><AppButton type="button" size="sm" variant="outline" :disabled="making !== null || keeping || waiting" @click="emit('close')">{{ t('instructor.studio.video.backToLesson') }}</AppButton></div>
    </header>
    <div v-if="loading" class="grid place-items-center p-12"><AppSpinner /></div>
    <AppAlert v-if="error || project.error.value" variant="error">{{ error || project.error.value }}</AppAlert>

    <VideoReview v-if="reviewing && made && plan" :bytes="made.bytes" :timings="made.timings" :credit="made.credit" :language="plan.language" :replaces="replaces" :keeping="keeping" :error="keepError" @keep="keep" @edit="reviewing = false" />

    <div v-else-if="making" class="space-y-3 rounded-xl border border-border bg-card p-6" data-video-making>
      <p role="status">{{ t(making.step === 'voice' ? 'instructor.studio.video.makingVoice' : 'instructor.studio.video.makingPicture') }}</p>
      <p class="text-sm text-muted-foreground">{{ t('instructor.studio.video.keepOpen') }}</p>
      <progress class="w-full accent-primary" :value="making.share" :aria-label="t('instructor.studio.video.makingPicture')" />
      <AppButton type="button" variant="secondary" size="sm" @click="work?.abort()">{{ t('common.actions.cancel') }}</AppButton>
    </div>

    <div v-else-if="plan && scene" class="space-y-4">
    <div v-if="placed" class="flex flex-wrap items-center justify-between gap-3 rounded-lg bg-primary/5 p-3 text-sm" role="status" data-scenes-placed><p class="min-w-0">{{ t('instructor.studio.video.draft.placed', { model: placed.model }) }}</p><AppButton v-if="canUndo" type="button" size="sm" variant="outline" @click="undoDraft">{{ t('omni.undo') }}</AppButton></div>
    <div class="grid items-start gap-4 lg:grid-cols-[minmax(0,1.65fr)_minmax(340px,1fr)]">
      <section :inert="waiting" class="min-w-0 overflow-hidden rounded-xl border border-border bg-card lg:sticky lg:top-4">
        <VideoStage ref="stage" :plan="plan" :timings="timings" :selected="selected" :sound="sound" @select="index => { selected = index }" @failed="e => { error = String(e) }" />
        <ol class="grid grid-cols-2 gap-2 p-3 sm:grid-cols-4" :aria-label="t('instructor.studio.video.scenes')">
          <li v-for="(item, i) in plan.scenes" :key="item.id">
            <button type="button" class="block w-full overflow-hidden rounded-md border text-start" :class="i === selected ? 'border-primary ring-1 ring-primary' : 'border-border'" :aria-current="i === selected || undefined" data-video-scene @click="select(i)">
              <SceneThumb v-if="timings[i]" :plan="plan" :index="i" :timing="timings[i]!" />
              <span class="flex justify-between gap-2 px-2 py-1 text-xs"><span class="truncate">{{ i + 1 }}. {{ item.title }}</span><span class="shrink-0 text-muted-foreground">{{ item.locked ? t('instructor.studio.video.locked') : clock(timings[i]?.start ?? 0) }}</span></span>
            </button>
          </li>
        </ol>
        <div class="flex flex-wrap gap-2 border-t border-border p-3">
          <AppButton type="button" size="sm" data-draft-scenes @click="draft()">{{ t('instructor.studio.video.draft.open') }}</AppButton>
          <AppButton type="button" size="sm" variant="secondary" :disabled="plan.scenes.length >= MAX_SCENES" @click="addScene">{{ t('instructor.studio.video.addScene') }}</AppButton>
          <AppButton type="button" size="sm" variant="ghost" :disabled="selected === 0" @click="move(-1)">{{ t('instructor.studio.video.moveEarlier') }}</AppButton>
          <AppButton type="button" size="sm" variant="ghost" :disabled="selected === plan.scenes.length - 1" @click="move(1)">{{ t('instructor.studio.video.moveLater') }}</AppButton>
          <AppButton type="button" size="sm" variant="ghost" :disabled="plan.scenes.length === 1 || scene.locked" @click="removing = true">{{ t('instructor.studio.video.removeScene') }}</AppButton>
        </div>
      </section>
      <aside v-if="drafting" class="min-w-0 rounded-xl border border-border bg-card p-4">
        <DraftScenes :key="drafting.scene?.id ?? ''" :course-id="course.id" :lesson-id="project.elementId.value" :scene="drafting.scene?.title" :blocked="!drafting.scene && allLocked ? t('instructor.studio.video.draft.allLocked') : undefined" @drafted="place" @busy="now => { waiting = now }" @close="drafting = null" />
      </aside>
      <aside v-else class="min-w-0 space-y-4 rounded-xl border border-border bg-card p-4">
        <div class="flex gap-2" role="group" :aria-label="t('instructor.studio.video.heading')">
          <AppButton type="button" size="sm" :variant="tab === 'scene' ? 'secondary' : 'ghost'" :aria-pressed="tab === 'scene'" @click="tab = 'scene'">{{ t('instructor.studio.video.sceneOf', { number: selected + 1, count: plan.scenes.length }) }}</AppButton>
          <AppButton type="button" size="sm" :variant="tab === 'video' ? 'secondary' : 'ghost'" :aria-pressed="tab === 'video'" @click="tab = 'video'">{{ t('instructor.studio.video.wholeVideo') }}</AppButton>
        </div>
        <SceneFields v-if="tab === 'scene'" :key="scene.id" :model-value="scene" :language="plan.language" :must-record="!plan.voice" :load="() => project.voice(scene!)" :store="clip => project.record(scene!, clip)" @update:model-value="setScene" @redraft="draft(scene)" />
        <VoiceSettings v-else v-model="plan" />
        <div class="space-y-2 border-t border-border pt-4">
          <p class="text-xs text-muted-foreground">{{ t('instructor.studio.video.length', { length }) }}</p>
          <p v-if="isMobilePlatform" class="text-sm">{{ t('instructor.studio.video.computerOnly') }}</p>
          <template v-else>
            <p v-if="silent.length" class="text-sm text-warning-text">{{ t('instructor.studio.video.needSound', { scenes: silent.map(i => i + 1).join(', ') }) }} <button v-if="plan.voice && !canSpeak" type="button" class="underline" @click="tab = 'video'">{{ t('instructor.studio.video.getVoice') }}</button></p>
            <p v-if="doubted.length" class="text-sm text-warning-text">{{ t('instructor.studio.video.draft.checkNumbers', { scenes: doubted.join(', ') }) }}</p>
            <AppButton type="button" class="w-full" :disabled="silent.length > 0 || doubted.length > 0 || incomplete" @click="make">{{ t('instructor.studio.video.make') }}</AppButton>
            <AppButton v-if="made && made.revision === project.revision.value && !unsaved" type="button" class="w-full" variant="ghost" @click="reviewing = true">{{ t('instructor.studio.video.backToReview') }}</AppButton>
          </template>
        </div>
      </aside>
    </div>
    </div>
    <ConfirmDialog :open="removing" :title="t('instructor.studio.video.removeScene')" :message="t('instructor.studio.video.removeSceneHelp', { title: scene?.title ?? '' })" :confirm-label="t('common.actions.remove')" confirm-variant="danger" @confirm="removeScene" @cancel="removing = false" />
  </section>
</template>
