<script setup lang="ts">
// Ward-side transparency: who oversees this profile and exactly what
// they can see. Adults can unlink; minors cannot (the backend refuses
// too — this mirrors that honestly).
import { ref } from 'vue'
import GuardianOffers from '@/components/guardian/GuardianOffers.vue'
import NotebookCoverEditor from '@/components/guardian/NotebookCoverEditor.vue'
import NotebookTransparency from '@/components/guardian/NotebookTransparency.vue'
import { useProfiles } from '@/composables/useProfiles'
import { useGuardian } from '@/composables/useGuardian'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton } from '@/components/ui'

const { activeProfile } = useProfiles()
const { guardians, revokeLink } = useGuardian()
const { isMinor } = useAccountStatus()
const { invoke } = useLocalApi()

const revokingId = ref<string | null>(null)
const error = ref('')

// Adding another guardian later (e.g. second parent) — adults and
// active minors alike can generate a fresh invite.
const inviteCode = ref('')
const generating = ref(false)

async function unlink(linkId: string) {
  revokingId.value = linkId
  error.value = ''
  try {
    await revokeLink(linkId)
  } catch (e) {
    error.value = String(e)
  } finally {
    revokingId.value = null
  }
}

async function generateInvite() {
  generating.value = true
  error.value = ''
  try {
    inviteCode.value = await invoke<string>('guardian_create_invite')
  } catch (e) {
    error.value = String(e)
  } finally {
    generating.value = false
  }
}

</script>

<template>
  <div class="space-y-6">
    <GuardianOffers />
    <NotebookCoverEditor />
    <RouterLink v-if="activeProfile?.management_mode === 'adult_managed'" class="block text-primary underline" to="/profile/handover">{{ $t('profile.family.handover') }}</RouterLink>
    <NotebookTransparency>
      <template #actions="{ adult }">
        <p class="text-xs text-muted-foreground">
          {{ $t('settings.guardian.linked', { date: adult.created_at.slice(0, 10) }) }}
          <template v-if="adult.last_sync_at"> {{ $t('settings.guardian.lastSynced', { date: adult.last_sync_at.slice(0, 16) }) }}</template>
        </p>
        <AppButton v-if="!isMinor" variant="danger" size="xs" :loading="revokingId === adult.id" @click="unlink(adult.id)">
          {{ $t('settings.guardian.unlink') }}
        </AppButton>
      </template>
    </NotebookTransparency>
    <p v-if="isMinor && guardians.length" class="text-xs text-muted-foreground">{{ $t('settings.guardian.minorNote') }}</p>

    <div class="rounded-xl border border-border bg-card p-4">
      <div class="flex items-center justify-between mb-1">
        <h4 class="text-sm font-semibold text-foreground">{{ $t('settings.guardian.addTitle') }}</h4>
        <AppButton variant="outline" size="xs" :loading="generating" @click="generateInvite">
          {{ $t('settings.guardian.generateInvite') }}
        </AppButton>
      </div>
      <p class="text-xs text-muted-foreground mb-2">
        {{ $t('guardian.consent.terms') }}
      </p>
      <code v-if="inviteCode" class="block max-h-20 overflow-y-auto break-all rounded-lg bg-muted/30 p-2 font-mono text-xs">{{ inviteCode }}</code>
    </div>

    <p v-if="error" class="text-sm text-error">{{ error }}</p>
  </div>
</template>
