<script setup lang="ts">
import { ref } from 'vue'
import { AppButton } from '@/components/ui'
import { useGuardianNotebookRefresh } from '@/composables/useGuardianNotebookRefresh'
import { useLocalApi } from '@/composables/useLocalApi'
import { errorMessage } from '@/utils/errorMessage'

interface Offer { id: string; adult_name: string; adult_did: string; confirmed: boolean }
const emit = defineEmits<{ waitingForPeer: [] }>()
const { invoke } = useLocalApi()
const offers = ref<Offer[]>([])
const busy = ref(false)
const error = ref('')
let revision = 0
async function refresh() {
  const current = ++revision
  try {
    const state = await invoke<{ has_invite: boolean; offers: Offer[] }>('guardian_pending_offers')
    if (current === revision) {
      offers.value = state.offers
      if (state.has_invite) emit('waitingForPeer')
    }
  } catch (e) { if (current === revision) error.value = errorMessage(e) }
}
useGuardianNotebookRefresh(refresh)
defineExpose({ refresh, offers })
async function decide(id: string, accept: boolean) {
  busy.value = true
  error.value = ''
  try { await invoke('guardian_decide_offer', { id, accept }) }
  catch (e) { error.value = errorMessage(e) }
  finally { await refresh(); busy.value = false }
}
</script>
<template>
  <section v-for="offer in offers" :key="offer.id" class="card space-y-3 p-4 text-start">
    <h2 class="font-semibold">{{ offer.confirmed ? offer.adult_name : $t('guardian.consent.offer', { name: offer.adult_name }) }}</h2>
    <p v-if="offer.adult_name !== offer.adult_did" class="break-all text-xs">{{ offer.adult_did }}</p>
    <p v-if="offer.confirmed" role="status">{{ $t('guardian.children.statusWaiting') }}</p>
    <template v-else>
      <p>{{ $t('guardian.consent.identity') }}</p>
      <p>{{ $t('learn.notebook.activeExample') }}</p>
    </template>
    <div v-if="!offer.confirmed" class="flex flex-wrap gap-2">
      <AppButton :disabled="busy" @click="decide(offer.id, true)">{{ $t('common.actions.confirm') }}</AppButton>
      <AppButton variant="outline" :disabled="busy" @click="decide(offer.id, false)">{{ $t('common.actions.cancel') }}</AppButton>
    </div>
  </section>
  <p v-if="error" role="alert">{{ error }}</p>
</template>
