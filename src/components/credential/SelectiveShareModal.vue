<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { AppAlert, AppButton, AppInput, AppModal } from '@/components/ui'
import { useCredentials } from '@/composables/useCredentials'
import { useSetting } from '@/composables/useSettings'
import type { PresentationEnvelope } from '@/types'

/**
 * Share selected details: a selective-disclosure presentation for a live
 * exchange with a system that asked for it (audience and one-time code).
 * Reached from the share flow's advanced option; its behaviour predates it.
 */
const props = defineProps<{
  open: boolean
  /** The credential the share flow had chosen, filled in for the learner. */
  credentialId?: string | null
}>()

const emit = defineEmits<{ close: [] }>()

const api = useCredentials()
const sharingEnabled = useSetting<boolean>('privacy.credential_sharing_enabled')
const stoppedIdsSetting = useSetting<string[]>('privacy.credential_stopped_ids')
const isSharingPaused = computed(() => sharingEnabled.ref.value === false)
const isCredentialStopped = computed(() => {
  const raw = stoppedIdsSetting.ref.value
  if (raw !== null && (!Array.isArray(raw) || raw.some((x) => typeof x !== 'string'))) return true
  const id = presentForm.value.credential_id.trim()
  return Boolean(id) && Array.isArray(raw) && raw.includes(id)
})

const presentForm = ref({
  credential_id: '',
  reveal: 'credentialSubject.level',
  audience: '',
  nonce: '',
})
const presentBusy = ref(false)
const presentResult = ref<PresentationEnvelope | null>(null)
const presentError = ref<string | null>(null)

watch(
  () => props.open,
  (open) => {
    if (!open) return
    presentForm.value = {
      credential_id: props.credentialId ?? '',
      reveal: 'credentialSubject.level',
      audience: '',
      nonce: crypto.randomUUID(),
    }
    presentResult.value = null
    presentError.value = null
  },
  { immediate: true },
)

async function submitPresent() {
  presentBusy.value = true
  presentError.value = null
  const env = await api.createPresentation({
    credential_ids: [presentForm.value.credential_id],
    reveal: presentForm.value.reveal
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean),
    audience: presentForm.value.audience,
    nonce: presentForm.value.nonce,
  })
  presentBusy.value = false
  if (env) presentResult.value = env
  else presentError.value = api.error.value
}

async function copyEnvelope() {
  if (!presentResult.value) return
  await navigator.clipboard.writeText(JSON.stringify(presentResult.value, null, 2))
}
</script>

<template>
  <AppModal
    :open="open"
    :title="$t('credentials.present.title')"
    max-width="36rem"
    @close="emit('close')"
  >
    <div v-if="!presentResult" class="space-y-4">
      <AppAlert v-if="isSharingPaused" variant="warning" data-testid="selective-share-paused">
        {{ $t('credentials.disclosure.pausedNotice') }}
      </AppAlert>
      <AppAlert v-else-if="isCredentialStopped" variant="warning" data-testid="selective-share-stopped">
        {{ $t('credentials.disclosure.credentialStoppedNotice') }}
      </AppAlert>
      <AppInput v-model="presentForm.credential_id" :label="$t('credentials.present.credentialId')" placeholder="urn:uuid:…" />
      <AppInput
        v-model="presentForm.reveal"
        :label="$t('credentials.present.reveal')"
        placeholder="credentialSubject.level"
      />
      <AppInput v-model="presentForm.audience" :label="$t('credentials.present.audience')" placeholder="did:web:hirer.example" />
      <AppInput v-model="presentForm.nonce" :label="$t('credentials.present.nonce')" />
      <p v-if="presentError" class="text-xs text-error">{{ presentError }}</p>
    </div>
    <div v-else class="space-y-3">
      <p class="text-sm text-foreground">{{ $t('credentials.present.ready') }}</p>
      <pre class="max-h-64 overflow-auto rounded-md bg-muted/30 p-3 text-xs font-mono">{{ JSON.stringify(presentResult, null, 2) }}</pre>
    </div>
    <template #footer>
      <div class="flex justify-end gap-2">
        <AppButton variant="ghost" @click="emit('close')">{{ $t('common.actions.close') }}</AppButton>
        <AppButton v-if="!presentResult" :loading="presentBusy" :disabled="isSharingPaused || isCredentialStopped" @click="submitPresent">{{ $t('credentials.present.create') }}</AppButton>
        <AppButton v-else variant="outline" @click="copyEnvelope">{{ $t('credentials.present.copy') }}</AppButton>
      </div>
    </template>
  </AppModal>
</template>
