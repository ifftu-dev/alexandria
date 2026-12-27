<script setup lang="ts">
// The workspace choices, shared by the top bar's menu and its phone sheet.
import { computed, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { ALL_LEARNING_WORKSPACE_ID, WORKSPACE_COLOR_SWATCH, useWorkspaces } from '@/composables/useWorkspaces'

defineProps<{ menu?: boolean }>()
/** `close(true)` hands focus back to the control that opened the list. */
const emit = defineEmits<{ close: [refocus: boolean] }>()
const { t } = useI18n()
const router = useRouter()
const { customWorkspaces, activeWorkspaceId, available, loading, switchWorkspace } = useWorkspaces()

const options = computed(() => [
  { id: ALL_LEARNING_WORKSPACE_ID, name: t('settings.workspaces.allLearning'), hint: t('settings.workspaces.allLearningDesc'), color: null },
  ...customWorkspaces.value.map(item => ({ id: item.id, name: item.name, hint: item.description, color: WORKSPACE_COLOR_SWATCH[item.color] })),
])

const switching = ref(false)
const failed = ref(false)
let mounted = true
onUnmounted(() => { mounted = false })

async function choose(id: string) {
  // Refused with aria-disabled rather than disabled, which would drop focus.
  if (switching.value || !available.value) return
  if (id === activeWorkspaceId.value) return emit('close', true)
  switching.value = true
  failed.value = false
  try {
    await switchWorkspace(id)
    if (mounted) emit('close', true)
  } catch {
    failed.value = true
  } finally {
    switching.value = false
  }
}

function manage() {
  emit('close', false)
  void router.push('/settings/personalization?group=workspaces')
}
</script>

<template>
  <div>
    <p v-if="failed || (!available && !loading)" role="alert" class="px-3 py-2 text-xs text-destructive" data-testid="workspace-error">
      {{ failed ? t('settings.workspaces.actionError') : t('settings.workspaces.loadSettingsError') }}
    </p>
    <div role="group" :aria-label="t('settings.workspaces.switchLabel')" :aria-busy="switching">
      <button
        v-for="option in options"
        :key="option.id"
        type="button"
        class="workspace-option pressable *:pointer-events-none"
        :role="menu ? 'menuitemradio' : undefined"
        :tabindex="menu ? -1 : undefined"
        :aria-checked="menu ? option.id === activeWorkspaceId : undefined"
        :aria-pressed="menu ? undefined : option.id === activeWorkspaceId"
        :aria-disabled="switching || !available || undefined"
        :data-modal-initial-focus="option.id === activeWorkspaceId || undefined"
        :data-active="option.id === activeWorkspaceId || undefined"
        :data-testid="`workspace-option-${option.id}`"
        @click="choose(option.id)"
      >
        <span class="workspace-swatch" :style="option.color ? { background: option.color } : undefined" aria-hidden="true" />
        <span class="min-w-0 flex-1">
          <span class="block font-medium wrap-anywhere">{{ option.name }}</span>
          <span v-if="option.hint" class="block text-xs text-muted-foreground wrap-anywhere">{{ option.hint }}</span>
        </span>
        <svg v-if="option.id === activeWorkspaceId" class="size-4 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m5 12 5 5L20 7" /></svg>
      </button>
    </div>
    <p v-if="available && customWorkspaces.length === 0" class="px-3 py-2 text-xs text-muted-foreground">
      {{ t('settings.workspaces.emptyCustom') }}
    </p>
    <button
      type="button"
      class="workspace-option workspace-option--manage pressable"
      :role="menu ? 'menuitem' : undefined"
      :tabindex="menu ? -1 : undefined"
      data-testid="workspace-manage"
      @click="manage"
    >
      {{ t('settings.workspaces.manage') }}
    </button>
  </div>
</template>

<style scoped>
.workspace-option {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  width: 100%;
  min-height: 2.75rem;
  padding: 0.375rem 0.75rem;
  border-radius: 0.625rem;
  font-size: 0.875rem;
  text-align: start;
  color: var(--app-foreground);
  --press-scale: 0.99;
}
.workspace-option:hover { background: var(--app-muted); }
.workspace-option:focus-visible { outline: 2px solid var(--app-ring, var(--app-primary)); outline-offset: -2px; }
.workspace-option[data-active] {
  background: color-mix(in srgb, var(--app-primary) 12%, var(--app-card));
  color: var(--app-primary-text);
}
.workspace-option[aria-disabled] { opacity: 0.6; cursor: default; }
.workspace-swatch {
  width: 0.75rem;
  height: 0.75rem;
  flex: none;
  border-radius: 9999px;
  box-shadow: inset 0 0 0 2px var(--app-muted-foreground);
}
.workspace-swatch[style] { box-shadow: none; }
.workspace-option--manage {
  margin-top: 0.375rem;
  border-top: 1px solid var(--app-border);
  border-start-start-radius: 0;
  border-start-end-radius: 0;
  font-weight: 600;
  color: var(--app-primary-ink);
}
</style>
