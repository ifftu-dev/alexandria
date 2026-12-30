<script setup lang="ts">
// The private workspace switcher in the top bar: a menu under the button, or
// a bottom sheet in the phone shell.
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import AppModal from '@/components/ui/AppModal.vue'
import WorkspaceOptions from '@/components/workspaces/WorkspaceOptions.vue'
import { WORKSPACE_COLOR_SWATCH, useWorkspaces } from '@/composables/useWorkspaces'

const props = defineProps<{ phone: boolean; expanded?: boolean }>()
const { t } = useI18n()
const route = useRoute()
const { activeWorkspace } = useWorkspaces()

const open = ref(false)
const root = ref<HTMLElement | null>(null)
const trigger = ref<HTMLButtonElement | null>(null)
const menu = ref<HTMLElement | null>(null)
const name = computed(() => activeWorkspace.value?.name ?? t('settings.workspaces.allLearning'))
const label = computed(() => `${t('settings.workspaces.switchLabel')}: ${name.value}`)

const items = () => [...(menu.value?.querySelectorAll<HTMLElement>('button') ?? [])]

async function toggle() {
  open.value = !open.value
  if (!open.value || props.phone) return
  await nextTick()
  ;(items().find(item => item.hasAttribute('data-active')) ?? items()[0])?.focus()
}
function close(refocus: boolean) {
  open.value = false
  if (refocus) trigger.value?.focus()
}

function onMenuKey(event: KeyboardEvent) {
  const list = items()
  const at = list.indexOf(document.activeElement as HTMLElement)
  switch (event.key) {
    case 'Escape': close(true); break
    case 'ArrowDown': list[(at + 1) % list.length]?.focus(); break
    case 'ArrowUp': list[(at - 1 + list.length) % list.length]?.focus(); break
    case 'Home': list[0]?.focus(); break
    case 'End': list[list.length - 1]?.focus(); break
    // The page behind must not act on these: the player turns lessons with them.
    case 'ArrowLeft': case 'ArrowRight': break
    case 'Tab': close(false); return
    default: return
  }
  event.preventDefault()
}

function onOutside(event: PointerEvent) {
  if (open.value && !props.phone && !root.value?.contains(event.target as Node)) close(false)
}
onMounted(() => document.addEventListener('pointerdown', onOutside))
onUnmounted(() => document.removeEventListener('pointerdown', onOutside))
watch([() => route.fullPath, () => props.phone], () => { open.value = false })
</script>

<template>
  <div ref="root" class="workspace-menu" :class="{ 'workspace-menu--expanded': expanded, 'workspace-menu--phone': phone }">
    <button
      ref="trigger"
      type="button"
      class="workspace-trigger pressable *:pointer-events-none"
      :aria-haspopup="phone ? 'dialog' : 'menu'"
      :aria-expanded="open"
      :aria-label="label"
      :title="label"
      data-tour="workspace"
      data-testid="workspace-trigger"
      @click="toggle"
    >
      <span class="workspace-icon">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="m12 3 9 5-9 5-9-5z" /><path d="m3 12.5 9 5 9-5" /><path d="m3 17 9 5 9-5" />
        </svg>
        <span v-if="activeWorkspace" class="workspace-dot" :style="{ background: WORKSPACE_COLOR_SWATCH[activeWorkspace.color] }" aria-hidden="true" />
      </span>
      <span class="workspace-name" data-testid="workspace-name">{{ name }}</span>
      <svg class="workspace-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
    </button>

    <Transition name="motion-pop">
      <div
        v-if="open && !phone"
        ref="menu"
        role="menu"
        :aria-label="t('settings.workspaces.switchLabel')"
        data-tauri-drag-region="false"
        data-testid="workspace-menu"
        class="workspace-panel absolute start-0 top-full z-50 mt-2 rounded-xl border border-border bg-card p-1.5 shadow-lg"
        @keydown="onMenuKey"
      >
        <WorkspaceOptions menu @close="close" />
      </div>
    </Transition>
    <AppModal :open="open && phone" phone-sheet :title="t('settings.workspaces.switchLabel')" @close="close(true)">
      <WorkspaceOptions @close="close" />
    </AppModal>
  </div>
</template>

<style scoped>
.workspace-menu { position: relative; flex: none; }
.workspace-trigger {
  display: flex;
  align-items: center;
  gap: 0.375rem;
  height: 2rem;
  padding-inline: 0.5rem;
  border: 1px solid var(--app-border);
  border-radius: 0.5rem;
  background: var(--app-card);
  color: var(--app-foreground);
  font-size: 0.8125rem;
  font-weight: 500;
}
.workspace-trigger:hover, .workspace-trigger[aria-expanded="true"] { background: var(--app-muted); }
.workspace-trigger:focus-visible { outline: 2px solid var(--app-ring, var(--app-primary)); outline-offset: 1px; }
.workspace-icon { position: relative; flex: none; color: var(--app-muted-foreground); }
.workspace-icon svg { width: 1.125rem; height: 1.125rem; }
.workspace-dot {
  position: absolute;
  inset-block-start: -0.1875rem;
  inset-inline-end: -0.25rem;
  width: 0.625rem;
  height: 0.625rem;
  border: 2px solid var(--app-card);
  border-radius: 9999px;
}
.workspace-name { max-width: 9rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.workspace-chevron { width: 0.875rem; height: 0.875rem; flex: none; color: var(--app-muted-foreground); }
.workspace-panel {
  width: 18rem;
  max-width: calc(100vw - 1rem);
  max-height: calc(100dvh - 4.5rem);
  overflow-y: auto;
  overscroll-behavior: contain;
  transform-origin: top;
}
/* The bar has no room for the name: the button's label and title carry it. */
@media (width < 72rem) {
  .workspace-name { display: none; }
}
@media (width < 64rem) {
  .workspace-chevron { display: none; }
}
.workspace-menu--phone .workspace-trigger {
  justify-content: center;
  width: 44px;
  min-height: 44px;
  height: auto;
  padding: 0;
  border: 0;
  background: transparent;
}
.workspace-menu--phone .workspace-icon svg { width: 20px; height: 20px; }
.workspace-menu--phone .workspace-dot { border-color: var(--app-background); }
.workspace-menu--phone :is(.workspace-name, .workspace-chevron) { display: none; }
.workspace-menu--expanded { flex: 1; min-width: 44px; }
.workspace-menu--expanded .workspace-trigger {
  justify-content: flex-start;
  width: auto;
  max-width: 100%;
  padding-inline: 0.5rem;
}
.workspace-menu--expanded :is(.workspace-name, .workspace-chevron) { display: block; }
</style>
