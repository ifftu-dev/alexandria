<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { AppButton } from '@/components/ui'
import { useLocalApi } from '@/composables/useLocalApi'
import type { AssessmentDisclosurePreview } from '@/types'

const props = defineProps<{ attemptId: string; practice: boolean; locked?: boolean; quiz?: boolean }>()
const emit = defineEmits<{ ready: [] }>()
const { invoke } = useLocalApi()
const recipients = ref<AssessmentDisclosurePreview[]>([])
const selected = ref<string[]>([])
const breakdown = ref<string[]>([])
const busy = ref(true)
const error = ref('')
let disposed = false
onUnmounted(() => { disposed = true })

async function preview() {
  busy.value = true
  error.value = ''
  try {
    const rows = await invoke<AssessmentDisclosurePreview[]>('guardian_preview_assessment_disclosure', {
      attemptId: props.attemptId, isPractice: props.practice,
    })
    if (disposed) return
    recipients.value = rows
    breakdown.value = rows.filter(row => row.share_breakdown).map(row => row.link_id)
    selected.value = rows.filter(row => row.will_share).map(row => row.link_id)
    // With no links there is no decision, but the empty audience is still durable.
    if (!rows.length) await confirm()
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function confirm() {
  busy.value = true
  try {
    if (!props.locked && !recipients.value.some(row => row.locked)) {
      await invoke('guardian_lock_assessment_disclosure', {
        attemptId: props.attemptId, isPractice: props.practice,
        entries: recipients.value.map(row => ({
          link_id: row.link_id,
          disclosure_scope: selected.value.includes(row.link_id) ? row.disclosure_scope : 'none',
          ...(selected.value.includes(row.link_id) && breakdown.value.includes(row.link_id)
            ? { disclosure_scope: 'outcome_and_evidence', share_breakdown: true } : {}),
        })),
      })
    }
    if (!disposed) emit('ready')
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}
onMounted(preview)
</script>

<template>
  <section class="space-y-3 rounded-xl border border-border p-4">
    <h2 class="font-semibold">{{ $t('learn.notebook.who') }}</h2>
    <p>{{ $t('learn.notebook.answerPrivacy') }}</p>
    <div v-for="row in recipients" :key="row.link_id">
      <label class="block">
      <input v-if="row.will_share && !row.locked && !locked && !practice" v-model="selected" type="checkbox" :value="row.link_id" :disabled="busy" />
      <strong>{{ row.recipient_name }}</strong>
      <span v-if="selected.includes(row.link_id)"> · {{ $t(quiz ? 'learn.notebook.quizExample' : 'learn.notebook.scoreExample') }}</span>
      <span v-if="selected.includes(row.link_id) && row.disclosure_scope !== 'outcome_only' && !row.share_breakdown"> · {{ row.example_summary }}</span>
      <span v-if="!selected.includes(row.link_id)"> · {{ $t('learn.notebook.privateAttempt') }}</span>
      </label>
      <label v-if="selected.includes(row.link_id) && !practice && ((!locked && !row.locked) || row.share_breakdown)" class="block">
        <input v-model="breakdown" type="checkbox" :data-evidence="row.link_id" :value="row.link_id" :disabled="busy || locked || row.locked" />
        {{ $t('learn.notebook.shareBreakdown') }}
      </label>
    </div>
    <p v-if="error" role="alert">{{ error }}</p>
    <AppButton v-if="error" :disabled="busy" @click="preview">{{ $t('common.actions.retry') }}</AppButton>
    <AppButton v-else-if="recipients.length" :disabled="busy" data-testid="confirm-audience" @click="confirm">{{ $t('common.actions.continue') }}</AppButton>
  </section>
</template>
