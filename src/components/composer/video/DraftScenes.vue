<script setup lang="ts">
// Asks one of the author's own models for a video's scenes, or for one scene.
// Says what leaves the device and where it goes before anything is sent.
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppTextarea } from '@/components/ui'
import { useLocalApi } from '@/composables/useLocalApi'
import { useStudio } from '@/composables/useStudio'
import type { StudioDocument, StudioRun } from '@/types'
import { draftDestination } from '../drafts/destination'

const props = defineProps<{
  courseId: string
  /** The written lesson the video is made from. */
  lessonId: string
  /** Set to draft this one scene again. */
  scene?: string
  /** Why nothing can be drafted now, in the author's words. */
  blocked?: string
}>()
const emit = defineEmits<{ drafted: [draft: { reply: unknown, lesson: string, model: string }]; busy: [busy: boolean]; close: [] }>()
const { t } = useI18n()
const { invoke } = useLocalApi()
const studio = useStudio()

const connectionId = ref('')
const wanted = ref(props.scene ?? '')
const busy = ref(false)
const error = ref('')
const one = computed(() => props.scene !== undefined)
const usable = computed(() => studio.connections.value.filter(item => item.value.enabled && item.value.capability === 'text'))
const chosen = computed(() => usable.value.find(item => item.id === connectionId.value)?.value)
watch(usable, (list) => { if (!list.some(item => item.id === connectionId.value)) connectionId.value = list[0]?.id ?? '' }, { immediate: true })
/** The parent closes this form on a draft, so it must hear about the end first. */
function setBusy(now: boolean) { busy.value = now; emit('busy', now) }
onMounted(() => studio.refresh().catch((e) => { error.value = String(e) }))

async function ask() {
  if (busy.value || !chosen.value || props.blocked) return
  setBusy(true); error.value = ''
  try {
    const prepared = await invoke<StudioDocument<StudioRun>>('studio_prepare_scenes', {
      courseId: props.courseId, elementId: props.lessonId, scene: one.value ? wanted.value.trim() : null, connectionId: connectionId.value,
    })
    const draft = await invoke<StudioDocument<StudioRun>>('studio_send_draft', { runId: prepared.id, revision: prepared.revision })
    const { output, connection } = draft.value.steps[0]!
    if (output) {
      const sent = JSON.parse(draft.value.context) as { lesson_text: string }
      setBusy(false)
      emit('drafted', { reply: JSON.parse(output), lesson: sent.lesson_text, model: connection.model })
      return
    }
    const why = draft.value.error ?? ''
    error.value = why.startsWith('activity_check: ') ? t('instructor.studio.video.draft.misfit') : why
    // Asking again is a new request, so this one is of no more use.
    await invoke<null>('studio_discard_draft', { runId: draft.id, revision: draft.revision })
  }
  catch (e) { error.value = String(e) }
  finally { if (busy.value) setBusy(false) }
}
</script>

<template>
  <form class="space-y-4" data-video-draft @submit.prevent="ask">
    <header>
      <h3 class="font-semibold">{{ t(one ? 'instructor.studio.video.draft.sceneHeading' : 'instructor.studio.video.draft.heading') }}</h3>
      <p class="mt-1 text-sm text-muted-foreground">{{ t(one ? 'instructor.studio.video.draft.sceneHelp' : 'instructor.studio.video.draft.help') }}</p>
    </header>
    <p v-if="!usable.length" class="text-sm text-muted-foreground">{{ t('instructor.studio.drafts.noConnections') }}</p>
    <fieldset v-else :disabled="busy" class="min-w-0 space-y-4">
      <AppTextarea v-if="one" v-model="wanted" :label="t('instructor.studio.video.draft.wanted')" :rows="3" :maxlength="600" />
      <label class="block text-sm"><span class="mb-2 block">{{ t('instructor.studio.drafts.connection') }}</span>
        <select v-model="connectionId" required class="w-full rounded-lg border border-border bg-background p-2"><option v-for="item in usable" :key="item.id" :value="item.id">{{ item.value.name }}</option></select>
      </label>
      <p v-if="chosen" class="rounded-lg bg-primary/5 p-3 text-sm" data-draft-destination>{{ draftDestination(chosen, t) }}<template v-if="one"> {{ t('instructor.studio.video.draft.sendsWanted') }}</template></p>
    </fieldset>
    <p v-if="blocked" class="text-sm text-warning-text">{{ blocked }}</p>
    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
    <p v-if="busy" role="status" class="text-sm text-muted-foreground">{{ t('instructor.studio.video.draft.working') }}</p>
    <div class="flex flex-wrap gap-2">
      <AppButton type="submit" :loading="busy" :disabled="!chosen || Boolean(blocked) || (one && !wanted.trim())">{{ t('instructor.studio.drafts.ask') }}</AppButton>
      <AppButton type="button" variant="ghost" :disabled="busy" @click="emit('close')">{{ t('common.actions.cancel') }}</AppButton>
    </div>
  </form>
</template>
