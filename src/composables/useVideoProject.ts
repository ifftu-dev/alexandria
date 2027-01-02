// One lesson video being made: its plan, saved as the author edits, and the
// sound of each scene. Sound is fetched or spoken when it is first needed and
// kept for as long as the scene's words and voice stay the same.
import { computed, ref, shallowReactive, watch } from 'vue'
import { useLocalApi } from './useLocalApi'
import { MAX_NARRATION, readPlan, type Recording, type Scene, type VideoPlan } from '@/media-studio/model'
import { clipSeconds, type Clip } from '@/media-studio/encode'
import { cutSentences, expectedSeconds, readWav, slices, spokenAs, writeWav } from '@/media-studio/sound'
import { sentences, timeline } from '@/media-studio/timing'
import type { MadeWith } from '@/types'

interface StoredProject { element_id: string, revision: number, plan: unknown, kept_element_id: string | null }

const SAVE_AFTER = 700

/** Whether a scene's recording still says its words. */
export const recordingFits = (scene: Scene) => scene.recording?.said === scene.narration

export function useVideoProject(courseId: string, lessonId: string) {
  const { invoke } = useLocalApi()
  const plan = ref<VideoPlan | null>(null)
  const elementId = ref(lessonId)
  const revision = ref(0)
  const keptId = ref<string | null>(null)
  const error = ref('')
  const saving = ref(false)
  const unsaved = ref(false)
  /** A field is empty or too long, so the plan is not stored yet. */
  const incomplete = ref(false)

  /** Spoken or recorded sentences, by what they sound like. */
  const clips = shallowReactive(new Map<string, Clip[]>())

  async function open(): Promise<boolean> {
    const stored = await invoke<StoredProject | null>('studio_video_load', { courseId, elementId: lessonId })
    if (stored) {
      elementId.value = stored.element_id
      revision.value = stored.revision
      keptId.value = stored.kept_element_id
      plan.value = readPlan(stored.plan)
    }
    return stored !== null
  }

  let timer: ReturnType<typeof setTimeout> | undefined
  let writing: Promise<void> = Promise.resolve()
  watch(plan, (now, before) => {
    // Opening a plan is not a change to it.
    if (!now || !before) return
    unsaved.value = true
    clearTimeout(timer)
    timer = setTimeout(() => void save(), SAVE_AFTER)
  }, { deep: true })

  /** Writes the plan now. Saves follow one another, so revisions never race. */
  function save(): Promise<void> {
    clearTimeout(timer)
    writing = writing.then(async () => {
      if (!plan.value || (!unsaved.value && revision.value > 0)) return
      let checked: VideoPlan
      // A half-typed field is not stored; the next edit that fits is.
      try { checked = readPlan(JSON.parse(JSON.stringify(plan.value))) }
      catch { incomplete.value = true; return }
      incomplete.value = false
      saving.value = true
      unsaved.value = false
      try {
        const stored = await invoke<StoredProject>('studio_video_save', { courseId, elementId: elementId.value, revision: revision.value, plan: checked })
        revision.value = stored.revision
        error.value = ''
      }
      catch (e) { unsaved.value = true; error.value = String(e) }
      finally { saving.value = false }
    })
    return writing
  }

  const said = (scene: Scene) => sentences(scene.narration, plan.value!.language)
  function keyOf(scene: Scene): string | null {
    if (scene.recording) return recordingFits(scene) ? `r/${scene.recording.cid}/${scene.recording.cuts.join()}` : null
    return plan.value?.voice ? `v/${plan.value.voice}/${JSON.stringify(said(scene).map(s => spokenAs(s, plan.value!.sayings)))}` : null
  }
  const soundOf = (scene: Scene) => { const key = keyOf(scene); return key ? clips.get(key) : undefined }

  /** Fetches or speaks one scene. Stops between sentences when asked. */
  async function voice(scene: Scene, signal?: AbortSignal): Promise<Clip[]> {
    const key = keyOf(scene)
    if (!key || !plan.value) throw new Error('no_voice')
    const known = clips.get(key)
    if (known) return known
    let made: Clip[]
    if (scene.recording) {
      const { cid, cuts } = scene.recording
      const bytes = await invoke<number[]>('content_resolve_bytes', { identifier: cid })
      made = slices(readWav(Uint8Array.from(bytes).buffer), cuts)
    }
    else {
      const { voice: speaker, sayings } = plan.value
      made = []
      for (const sentence of said(scene)) {
        signal?.throwIfAborted()
        made.push(readWav(await invoke<ArrayBuffer>('studio_speak', { speaker, text: spokenAs(sentence, sayings) })))
      }
    }
    clips.set(key, made)
    return made
  }

  /** Every scene on the clock: real lengths where there is sound, a fair guess elsewhere. */
  const timings = computed(() => {
    const now = plan.value
    if (!now) return []
    const lengths = now.scenes.map(scene => soundOf(scene)?.map(clipSeconds) ?? said(scene).map(s => expectedSeconds(s, now.language)))
    return timeline(now.scenes, lengths, now.language)
  })

  async function addFile(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
    return (await invoke<{ hash: string }>('studio_file_add', bytes)).hash
  }

  async function record(scene: Scene, clip: Clip): Promise<Recording> {
    return { cid: await addFile(writeWav(clip)), said: scene.narration, cuts: cutSentences(clip, said(scene)) }
  }

  const credit = () => invoke<MadeWith[]>('studio_video_credit', { courseId, elementId: elementId.value })

  return { plan, elementId, revision, keptId, error, saving, unsaved, incomplete, timings, open, save, voice, soundOf, record, addFile, credit }
}

/** A plan to start from without AI: an opening and one scene of the lesson's words. */
export function firstPlan(title: string, text: string, language: string, palette: VideoPlan['palette'], voice: string | null): VideoPlan {
  const name = title.trim().slice(0, 90) || '1'
  const words = text.replace(/[#*_`>|]+/gu, ' ').replace(/\s+/gu, ' ').trim()
  const opening = sentences(words, language).reduce((kept, s) => (kept.length + s.length < Math.min(420, MAX_NARRATION) ? `${kept} ${s}`.trim() : kept), '') || name
  return {
    version: 1, title: name, language, palette, voice, sayings: [],
    scenes: [{ id: crypto.randomUUID(), title: name.slice(0, 60), narration: opening, locked: false, picture: { layout: 'title', heading: name, detail: '' } }],
  }
}
