<script setup lang="ts">
// Asking for a draft: the author picks one of their own model connections,
// sees where the request goes and what it sends, then asks. A stored draft
// for the same lesson text and model comes back without a second request.
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useStudio } from '@/composables/useStudio'
import { AppButton } from '@/components/ui'
import { draftDestination } from './destination'
import type { DraftKind, StudioDocument, StudioRun } from '@/types'

const props = defineProps<{ courseId: string; elementId: string; kind: DraftKind }>()
const emit = defineEmits<{ drafted: [draft: StudioDocument<StudioRun>]; close: [] }>()
const { t } = useI18n()
const { invoke } = useLocalApi()
const studio = useStudio()
const connectionId = ref('')
const busy = ref(false)
const error = ref('')

const usable = computed(() => studio.connections.value.filter(item => item.value.enabled && item.value.capability === 'text'))
const chosen = computed(() => usable.value.find(item => item.id === connectionId.value)?.value ?? null)
watch(usable, (list) => { if (!list.some(item => item.id === connectionId.value)) connectionId.value = list[0]?.id ?? '' }, { immediate: true })
onMounted(() => { studio.refresh().catch((e: unknown) => { error.value = String(e) }) })

async function ask() {
  if (!chosen.value) return
  busy.value = true; error.value = ''
  try {
    let draft = await invoke<StudioDocument<StudioRun>>('studio_prepare_draft', {
      courseId: props.courseId, elementId: props.elementId, kind: props.kind, connectionId: connectionId.value,
    })
    if (draft.value.status === 'prepared') {
      draft = await invoke<StudioDocument<StudioRun>>('studio_send_draft', { runId: draft.id, revision: draft.revision })
    }
    emit('drafted', draft)
  } catch (e) { error.value = String(e) } finally { busy.value = false }
}
</script>

<template>
  <form class="space-y-4 rounded-xl border border-border p-4 sm:p-5" data-draft-setup @submit.prevent="ask">
    <header>
      <h2 class="font-semibold">{{ t('instructor.studio.drafts.setupTitle') }}</h2>
      <p class="mt-1 text-sm text-muted-foreground">{{ t('instructor.studio.drafts.setupHelp') }}</p>
    </header>
    <p v-if="!usable.length" class="text-sm text-muted-foreground">{{ t('instructor.studio.drafts.noConnections') }}</p>
    <template v-else>
      <label class="block text-sm"><span class="mb-2 block">{{ t('instructor.studio.drafts.connection') }}</span><select v-model="connectionId" required class="w-full rounded-lg border border-border bg-background p-2" data-draft-connection><option v-for="item in usable" :key="item.id" :value="item.id">{{ item.value.name }}</option></select></label>
      <p v-if="chosen" class="rounded-lg bg-primary/5 p-3 text-sm" data-draft-destination>{{ draftDestination(chosen, t) }}</p>
    </template>
    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
    <div class="flex flex-wrap gap-2">
      <AppButton type="submit" :loading="busy" :disabled="!chosen">{{ t('instructor.studio.drafts.ask') }}</AppButton>
      <AppButton type="button" variant="ghost" @click="emit('close')">{{ t('common.actions.cancel') }}</AppButton>
    </div>
  </form>
</template>
