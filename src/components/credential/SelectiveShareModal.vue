<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppButton, AppInput, AppModal } from '@/components/ui'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useCredentials } from '@/composables/useCredentials'
import { useSetting } from '@/composables/useSettings'
import { errorMessage } from '@/utils/errorMessage'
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

const { t } = useI18n()
const api = useCredentials()
const sharingEnabled = useSetting<boolean>('privacy.credential_sharing_enabled')
const stoppedIdsSetting = useSetting<string[]>('privacy.credential_stopped_ids')
const isSharingPaused = computed(() => sharingEnabled.ref.value === false)
const isCredentialStopped = computed(() => {
  const raw = stoppedIdsSetting.ref.value
  if (raw !== null && (!Array.isArray(raw) || raw.some((x) => typeof x !== 'string'))) return true
  const id = (preparedMeta.value?.credential_ids[0] ?? presentForm.value.credential_id).trim()
  return Boolean(id) && Array.isArray(raw) && raw.includes(id)
})
const deliveryBlockedByPolicy = computed(() => isSharingPaused.value || isCredentialStopped.value)

interface PreparedPresentationMeta {
  credential_ids: string[]
  reveal: string[]
  audience: string
}

const presentForm = ref({
  credential_id: '',
  reveal: 'credentialSubject.level',
  audience: '',
  nonce: '',
})
const presentBusy = ref(false)
const presentResult = ref<PresentationEnvelope | null>(null)
const preparedMeta = ref<PreparedPresentationMeta | null>(null)
const preparedSession = ref<string | null>(null)
const presentError = ref<string | null>(null)
const auditError = ref<string | null>(null)
const copied = ref(false)

function clearPrepared() {
  presentResult.value = null
  preparedMeta.value = null
  preparedSession.value = null
  copied.value = false
}

watch(
  () => props.open,
  (open) => {
    if (!open) {
      clearPrepared()
      presentError.value = null
      auditError.value = null
      return
    }
    presentForm.value = {
      credential_id: props.credentialId ?? '',
      reveal: 'credentialSubject.level',
      audience: '',
      nonce: crypto.randomUUID(),
    }
    clearPrepared()
    presentError.value = null
    auditError.value = null
  },
  { immediate: true },
)

watch([isSharingPaused, isCredentialStopped], () => {
  if (deliveryBlockedByPolicy.value) {
    copied.value = false
  }
})

async function submitPresent() {
  presentBusy.value = true
  presentError.value = null
  auditError.value = null
  const session = getProfileSessionToken()
  const req = {
    credential_ids: [presentForm.value.credential_id],
    reveal: presentForm.value.reveal
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean),
    audience: presentForm.value.audience,
    nonce: presentForm.value.nonce,
  }
  const env = await api.createPresentation(req)
  presentBusy.value = false
  if (getProfileSessionToken() !== session) {
    clearPrepared()
    presentError.value = t('credentials.disclosure.sessionChanged')
    return
  }
  if (env) {
    presentResult.value = env
    preparedMeta.value = {
      credential_ids: req.credential_ids,
      reveal: req.reveal,
      audience: req.audience,
    }
    preparedSession.value = session
    copied.value = false
  } else {
    presentError.value = api.error.value
  }
}

async function copyEnvelope() {
  if (!presentResult.value || !preparedMeta.value) return
  presentError.value = null
  auditError.value = null
  if (getProfileSessionToken() !== preparedSession.value) {
    clearPrepared()
    presentError.value = t('credentials.disclosure.sessionChanged')
    return
  }
  const allowed = await api.checkDisclosure({
    credential_ids: preparedMeta.value.credential_ids,
    kind: 'selective_presentation_copied',
  })
  if (getProfileSessionToken() !== preparedSession.value) {
    clearPrepared()
    presentError.value = t('credentials.disclosure.sessionChanged')
    return
  }
  if (!allowed) {
    presentError.value = api.error.value ?? t('credentials.disclosure.deliveryBlocked')
    return
  }
  try {
    await navigator.clipboard.writeText(JSON.stringify(presentResult.value, null, 2))
  } catch (e) {
    presentError.value = errorMessage(e)
    copied.value = false
    return
  }
  copied.value = true
  if (getProfileSessionToken() !== preparedSession.value) {
    clearPrepared()
    auditError.value = t('credentials.disclosure.auditRecordFailed', {
      error: t('credentials.disclosure.sessionChanged'),
    })
    return
  }
  const recorded = await api.recordDisclosure({
    credential_ids: preparedMeta.value.credential_ids,
    kind: 'selective_presentation_copied',
    audience: preparedMeta.value.audience,
    revealed_fields: preparedMeta.value.reveal,
  })
  if (!recorded) {
    auditError.value = t('credentials.disclosure.auditRecordFailed', {
      error: api.error.value ?? 'unknown error',
    })
  }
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
      <p v-if="presentError" class="text-xs text-error" data-testid="selective-share-error">{{ presentError }}</p>
      <AppAlert v-if="auditError" variant="warning" data-testid="selective-share-audit-error">
        {{ auditError }}
      </AppAlert>
    </div>
    <div v-else class="space-y-3">
      <AppAlert v-if="isSharingPaused" variant="warning" data-testid="selective-share-paused">
        {{ $t('credentials.disclosure.pausedNotice') }}
      </AppAlert>
      <AppAlert v-else-if="isCredentialStopped" variant="warning" data-testid="selective-share-stopped">
        {{ $t('credentials.disclosure.credentialStoppedNotice') }}
      </AppAlert>
      <p class="text-sm text-foreground">{{ $t('credentials.present.ready') }}</p>
      <pre class="max-h-64 overflow-auto rounded-md bg-muted/30 p-3 text-xs font-mono">{{ JSON.stringify(presentResult, null, 2) }}</pre>
      <p v-if="presentError" class="text-xs text-error" data-testid="selective-share-error">{{ presentError }}</p>
      <AppAlert v-if="auditError" variant="warning" data-testid="selective-share-audit-error">
        {{ auditError }}
      </AppAlert>
    </div>
    <template #footer>
      <div class="flex justify-end gap-2">
        <AppButton variant="ghost" @click="emit('close')">{{ $t('common.actions.close') }}</AppButton>
        <AppButton v-if="!presentResult" :loading="presentBusy" :disabled="deliveryBlockedByPolicy" data-testid="selective-share-create" @click="submitPresent">{{ $t('credentials.present.create') }}</AppButton>
        <AppButton v-else variant="outline" :disabled="deliveryBlockedByPolicy" data-testid="selective-share-copy" @click="copyEnvelope">{{ copied ? $t('credentials.present.copied') : $t('credentials.present.copy') }}</AppButton>
      </div>
    </template>
  </AppModal>
</template>
