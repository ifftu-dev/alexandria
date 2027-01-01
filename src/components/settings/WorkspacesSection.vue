<script setup lang="ts">
// Settings → Workspaces: add, remove or customize each one. Removing shows what
// is waiting there first and never blocks.
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppSwitch, ConfirmDialog } from '@/components/ui'
import WorkspaceIcon from '@/components/workspaces/WorkspaceIcon.vue'
import { useWorkspace } from '@/composables/useWorkspace'
import { useWorkspacePending, type PendingWork } from '@/composables/useWorkspacePending'
import { WORKSPACE_IDS, WORKSPACES, type WorkspaceId } from '@/workspaces/registry'

const { t } = useI18n()
const { isAdded, add, remove } = useWorkspace()
const { pendingIn } = useWorkspacePending()

const busy = ref<WorkspaceId | null>(null)
const failed = ref(false)
const removing = ref<{ id: WorkspaceId; pending: PendingWork[] } | null>(null)

async function change(id: WorkspaceId, action: () => Promise<void>) {
  if (busy.value) return
  busy.value = id
  failed.value = false
  try {
    await action()
  } catch {
    failed.value = true
  } finally {
    busy.value = null
  }
}

const flip = (id: WorkspaceId, on: boolean) => change(id, async () => {
  if (on) await add(id)
  else removing.value = { id, pending: await pendingIn(id).catch(() => []) }
})

const confirmRemove = () => {
  const id = removing.value?.id
  if (id) void change(id, async () => {
    await remove(id)
    removing.value = null
  })
}
</script>

<template>
  <div class="space-y-4">
    <p class="text-sm text-muted-foreground">{{ t('workspaces.settings.intro') }}</p>
    <p v-if="failed" role="alert" class="text-sm text-error">{{ t('workspaces.changeFailed') }}</p>
    <ul class="divide-y divide-border overflow-hidden rounded-xl border border-border bg-card">
      <li v-for="id in WORKSPACE_IDS" :key="id" class="flex items-center gap-3 px-4 py-3.5" :data-testid="`workspace-row-${id}`">
        <WorkspaceIcon :id="id" tile />
        <div class="min-w-0 flex-1">
          <p class="text-sm font-semibold text-foreground">{{ t(WORKSPACES[id].nameKey) }}</p>
          <p class="mt-0.5 text-xs leading-relaxed text-muted-foreground">{{ t(WORKSPACES[id].descKey) }}</p>
          <router-link v-if="isAdded(id)" :to="`/settings/workspaces/${id}`" class="-mb-2 hidden min-h-11 items-center text-sm font-medium text-primary-text phone:inline-flex" :aria-label="t('workspaces.settings.customizeNamed', { name: t(WORKSPACES[id].nameKey) })">{{ t('workspaces.settings.customize') }}</router-link>
        </div>
        <span v-if="isAdded(id)" class="phone:hidden"><AppButton variant="ghost" size="sm" :aria-label="t('workspaces.settings.customizeNamed', { name: t(WORKSPACES[id].nameKey) })" :data-testid="`workspace-customize-${id}`" @click="$router.push(`/settings/workspaces/${id}`)">{{ t('workspaces.settings.customize') }}</AppButton></span>
        <span v-if="id === 'learn'" class="min-w-16 text-end text-xs text-muted-foreground">{{ t('workspaces.settings.alwaysOn') }}</span>
        <span v-else class="flex w-16 justify-end">
          <AppSwitch :model-value="isAdded(id)" :label="t(WORKSPACES[id].nameKey)" :disabled="busy !== null" :data-testid="`workspace-switch-${id}`" @update:model-value="flip(id, $event)" />
        </span>
      </li>
    </ul>
    <p class="text-xs leading-relaxed text-muted-foreground">{{ t('workspaces.settings.note') }}</p>

    <ConfirmDialog
      v-if="removing"
      open
      :title="t('workspaces.remove.title', { name: t(WORKSPACES[removing.id].nameKey) })"
      :confirm-label="t('workspaces.remove.confirm')"
      :loading="busy !== null"
      @cancel="removing = null"
      @confirm="confirmRemove"
    >
      <div class="space-y-3 text-sm text-muted-foreground" data-testid="workspace-remove">
        <ul v-if="removing.pending.length" class="divide-y divide-border rounded-lg border border-border text-foreground">
          <li v-for="item in removing.pending" :key="item.labelKey">
            <router-link :to="item.to" class="flex min-h-11 items-center justify-between gap-3 px-3">
              <span>{{ t(item.labelKey, { count: item.count }, item.count) }}</span>
              <span class="text-primary-text">{{ t('workspaces.remove.open') }}</span>
            </router-link>
          </li>
        </ul>
        <p>{{ t(`workspaces.remove.${removing.id}`) }}</p>
      </div>
    </ConfirmDialog>
  </div>
</template>
