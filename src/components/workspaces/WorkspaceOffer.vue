<script setup lang="ts">
// One card above a screen whose workspace is not on this device: add it, or
// never be asked again. The screen works either way.
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import WorkspaceIcon from '@/components/workspaces/WorkspaceIcon.vue'
import { useWorkspace } from '@/composables/useWorkspace'
import { WORKSPACES, type WorkspaceId } from '@/workspaces/registry'

const props = defineProps<{ id: WorkspaceId }>()
const { t } = useI18n()
const { add, open, declineOffer } = useWorkspace()
const busy = ref(false)
const failed = ref(false)

async function run(action: () => Promise<void>) {
  busy.value = true
  failed.value = false
  try {
    await action()
  } catch {
    failed.value = true
  } finally {
    busy.value = false
  }
}
const accept = () => run(async () => {
  await add(props.id)
  open(props.id)
})
</script>

<template>
  <aside class="mx-auto mb-5 flex w-full max-w-5xl flex-wrap items-center gap-x-4 gap-y-3 rounded-xl border border-border bg-card p-4" :aria-label="t('workspaces.add')" data-testid="workspace-offer">
    <WorkspaceIcon :id="id" tile />
    <div class="min-w-0 flex-1 basis-48">
      <p class="text-sm font-semibold text-foreground">{{ t('workspaces.offer.title', { name: t(WORKSPACES[id].nameKey) }) }}</p>
      <p class="mt-0.5 text-sm text-muted-foreground">{{ t('workspaces.offer.body', { name: t(WORKSPACES[id].nameKey) }) }}</p>
      <p v-if="failed" role="alert" class="mt-1 text-sm text-error">{{ t('workspaces.changeFailed') }}</p>
    </div>
    <div class="flex gap-2 phone:w-full phone:justify-end">
      <AppButton variant="ghost" size="sm" class="phone:min-h-11" :disabled="busy" data-testid="workspace-offer-decline" @click="run(() => declineOffer(id))">{{ t('workspaces.offer.decline') }}</AppButton>
      <AppButton size="sm" class="phone:min-h-11" :disabled="busy" data-testid="workspace-offer-add" @click="accept">{{ t('workspaces.addNamed', { name: t(WORKSPACES[id].nameKey) }) }}</AppButton>
    </div>
  </aside>
</template>
