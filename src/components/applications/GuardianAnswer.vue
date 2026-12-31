<script setup lang="ts">
/**
 * Where an application stands with the learner's guardian: waiting (with
 * Cancel), allowed and about to be sent, not allowed, or not answered in
 * time. Shows nothing for an application that never needed one.
 */
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import { applicationError, type ApplicationError } from '@/composables/useApplications'
import { useGuardianApprovals, useSupervision } from '@/composables/useGuardianApprovals'
import type { Application } from '@/types'

const props = defineProps<{ application: Application }>()
const emit = defineEmits<{ cancelled: [] }>()

const { t } = useI18n()
const approvals = useGuardianApprovals()
const { severalGuardians, guardianName } = useSupervision()
const busy = ref(false)
const failure = ref<ApplicationError | null>(null)

const org = computed(() => props.application.organisation)
const guardian = computed(() => guardianName.value ?? t('guardian.requests.yourGuardian'))
const waiting = computed(() => props.application.state === 'awaiting_guardian')
const request = computed(() => approvals.latestFor('application', props.application.id))
const allowed = computed(() => waiting.value && request.value?.status === 'approved')
const ended = computed(() => {
  const last = request.value
  if (props.application.state !== 'draft' || !last || last.dismissed) return ''
  if (last.status === 'expired') {
    return severalGuardians.value
      ? t('organisations.requests.guardian.expiredSeveral', { org: org.value })
      : t('organisations.requests.guardian.expired', { guardian: guardian.value, org: org.value })
  }
  if (last.status !== 'declined' && last.status !== 'withdrawn') return ''
  return t('organisations.requests.guardian.declined', { guardian: last.decided_by_name ?? t('guardian.requests.yourGuardian'), org: org.value })
})

async function cancel() {
  const asked = request.value
  if (!asked || busy.value) return
  busy.value = true
  failure.value = null
  try {
    await approvals.cancel(asked.id)
    emit('cancelled')
  } catch (e) {
    failure.value = applicationError(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div v-if="waiting" class="space-y-2 rounded-lg border border-primary/30 bg-primary/5 p-3" role="status" data-testid="application-waiting">
    <p v-if="allowed" class="text-sm font-medium text-foreground">
      {{ t('applications.approvedSending', { guardian: request?.decided_by_name ?? t('guardian.requests.yourGuardian'), org }) }}
    </p>
    <p v-else class="text-sm font-medium text-warning-text">
      {{ severalGuardians ? t('organisations.requests.guardian.waitingSeveral') : t('organisations.requests.guardian.waiting', { guardian }) }}
    </p>
    <p v-if="!allowed" class="text-xs text-foreground">
      {{ severalGuardians
        ? t('organisations.requests.guardian.waitingNoteSeveral', { org })
        : t('organisations.requests.guardian.waitingNote', { org, guardian }) }}
    </p>
    <p v-if="failure" role="alert" class="text-xs text-error">{{ t(`applications.errors.${failure}`) }}</p>
    <AppButton v-if="request?.status === 'pending'" class="max-md:min-h-11" size="sm" variant="outline" :loading="busy" data-testid="application-cancel-request" @click="cancel">
      {{ t('organisations.requests.guardian.cancel') }}
    </AppButton>
  </div>
  <p v-else-if="ended" class="rounded-lg border border-border bg-muted/40 p-3 text-xs text-foreground" role="status" data-testid="application-not-allowed">{{ ended }}</p>
</template>
