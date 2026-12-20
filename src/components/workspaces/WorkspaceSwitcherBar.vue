<script setup lang="ts">
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  ALL_LEARNING_WORKSPACE_ID,
  WORKSPACE_COLOR_SWATCH,
  useWorkspaces,
} from '@/composables/useWorkspaces'

const props = withDefaults(
  defineProps<{
    shown?: number
    total?: number
    testIdPrefix?: string
  }>(),
  {
    testIdPrefix: 'workspace',
  },
)

const { t } = useI18n()
const router = useRouter()
const {
  customWorkspaces,
  activeWorkspaceId,
  activeWorkspace,
  switchWorkspace,
} = useWorkspaces()

const switchingId = ref<string | null>(null)
const switchError = ref<string | null>(null)

watch(activeWorkspaceId, () => {
  switchError.value = null
})

async function handleSwitch(id: string) {
  if (switchingId.value) return
  switchError.value = null
  switchingId.value = id
  try {
    await switchWorkspace(id)
  } catch {
    switchError.value = t('settings.workspaces.actionError')
  } finally {
    switchingId.value = null
  }
}
</script>

<template>
  <div
    v-if="customWorkspaces.length > 0"
    class="mb-6 flex flex-wrap items-center gap-2"
    :data-testid="`${props.testIdPrefix}-workspace-switcher`"
  >
    <button
      type="button"
      class="pressable rounded-full border px-3 py-1 text-xs font-medium transition-colors"
      :class="activeWorkspaceId === ALL_LEARNING_WORKSPACE_ID
        ? 'border-primary bg-primary/10 text-primary-text'
        : 'border-border bg-card text-muted-foreground hover:text-foreground'"
      :aria-pressed="activeWorkspaceId === ALL_LEARNING_WORKSPACE_ID"
      :disabled="switchingId !== null"
      :data-testid="`${props.testIdPrefix}-ws-all`"
      @click="handleSwitch(ALL_LEARNING_WORKSPACE_ID)"
    >
      {{ t('settings.workspaces.allLearning') }}
    </button>
    <button
      v-for="ws in customWorkspaces"
      :key="ws.id"
      type="button"
      class="pressable inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-medium transition-colors"
      :class="activeWorkspaceId === ws.id
        ? 'border-primary bg-primary/10 text-primary-text'
        : 'border-border bg-card text-muted-foreground hover:text-foreground'"
      :aria-pressed="activeWorkspaceId === ws.id"
      :disabled="switchingId !== null"
      :data-testid="`${props.testIdPrefix}-ws-${ws.id}`"
      @click="handleSwitch(ws.id)"
    >
      <span
        class="h-2 w-2 rounded-full shrink-0"
        :style="{ backgroundColor: WORKSPACE_COLOR_SWATCH[ws.color] }"
        aria-hidden="true"
      />
      <span>{{ ws.name }}</span>
    </button>
    <button
      type="button"
      class="text-xs text-primary hover:underline ms-1"
      @click="router.push('/settings/personalization?group=workspaces')"
    >
      {{ t('settings.workspaces.title') }}
    </button>
    <span
      v-if="activeWorkspace && props.shown !== undefined && props.total !== undefined"
      class="basis-full text-[11px] text-muted-foreground"
      :data-testid="`${props.testIdPrefix}-workspace-filtered-count`"
    >
      {{ t('settings.workspaces.filteredCount', {
        shown: props.shown,
        total: props.total,
        workspace: activeWorkspace.name,
      }) }}
    </span>
    <p
      v-if="switchError"
      role="alert"
      class="basis-full text-xs text-destructive"
      :data-testid="`${props.testIdPrefix}-workspace-error`"
    >
      {{ switchError }}
    </p>
  </div>
</template>
