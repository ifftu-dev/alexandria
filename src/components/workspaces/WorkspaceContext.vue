<script setup lang="ts">
// What the active private workspace leaves on a page it filters. Switching
// lives in the top bar (WorkspaceMenu).
import { useI18n } from 'vue-i18n'
import { WORKSPACE_COLOR_SWATCH, useWorkspaces } from '@/composables/useWorkspaces'

defineProps<{ shown: number, total: number }>()
const { t } = useI18n()
const { activeWorkspace } = useWorkspaces()
</script>

<template>
  <p
    v-if="activeWorkspace"
    class="mb-4 flex items-center gap-2 text-xs text-muted-foreground"
    data-testid="workspace-filtered-count"
  >
    <span class="size-2 shrink-0 rounded-full" :style="{ backgroundColor: WORKSPACE_COLOR_SWATCH[activeWorkspace.color] }" aria-hidden="true" />
    <span class="min-w-0 wrap-anywhere">{{ t('settings.workspaces.filteredCount', { shown, total, workspace: activeWorkspace.name }) }}</span>
  </p>
</template>
