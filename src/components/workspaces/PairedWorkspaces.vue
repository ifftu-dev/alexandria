<script setup lang="ts">
// Shown once after pairing: which of the other device's workspaces to add here.
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { ConfirmDialog } from '@/components/ui'
import WorkspaceIcon from '@/components/workspaces/WorkspaceIcon.vue'
import type { PairedOffer } from '@/composables/usePairedWorkspaces'
import { useWorkspace } from '@/composables/useWorkspace'
import { WORKSPACES, type WorkspaceId } from '@/workspaces/registry'

const props = defineProps<{ offer: PairedOffer }>()
const emit = defineEmits<{ close: [] }>()
const { t } = useI18n()
const { add } = useWorkspace()
const chosen = ref<WorkspaceId[]>(props.offer.ticked ? [...props.offer.ids] : [])
const busy = ref(false)
const failed = ref(false)

async function confirm() {
  busy.value = true
  failed.value = false
  try {
    for (const id of chosen.value) await add(id)
    emit('close')
  } catch {
    failed.value = true
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <ConfirmDialog open :title="t('workspaces.pairing.title')" :confirm-label="t('workspaces.pairing.confirm')" :loading="busy" @cancel="emit('close')" @confirm="confirm">
    <div class="space-y-3" data-testid="paired-workspaces">
      <p class="text-sm text-muted-foreground">{{ t('workspaces.pairing.body') }}</p>
      <ul class="divide-y divide-border rounded-lg border border-border">
        <li v-for="id in offer.ids" :key="id">
          <label class="flex min-h-14 cursor-pointer items-center gap-3 px-3 py-2">
            <WorkspaceIcon :id="id" tile />
            <span class="min-w-0 flex-1 text-sm font-medium text-foreground">{{ t(WORKSPACES[id].nameKey) }}</span>
            <input v-model="chosen" type="checkbox" class="size-5 accent-[var(--app-primary)]" :value="id" :data-testid="`paired-workspace-${id}`">
          </label>
        </li>
      </ul>
      <p v-if="failed" role="alert" class="text-sm text-error">{{ t('workspaces.changeFailed') }}</p>
    </div>
  </ConfirmDialog>
</template>
