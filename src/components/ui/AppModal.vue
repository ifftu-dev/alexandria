<script setup lang="ts">
import { ref, useId } from 'vue'
import { useModalFocus } from '@/composables/useModalFocus'

interface Props {
  open: boolean
  title?: string
  mobileFullscreen?: boolean
  /** On a phone, sit at the bottom of the screen as an inset sheet. */
  phoneSheet?: boolean
  maxWidth?: string
}

const props = withDefaults(defineProps<Props>(), {
  title: '',
  maxWidth: '32rem',
})

const emit = defineEmits<{ close: [] }>()

const dialog = ref<HTMLElement | null>(null)
const titleId = useId()
const layer = useModalFocus(() => props.open, dialog, () => emit('close'))

function onBackdropClick(e: MouseEvent) {
  if (e.target === e.currentTarget) {
    emit('close')
  }
}

</script>

<template>
  <Teleport to="body">
    <Transition name="modal-surface"
      @before-leave="(el: Element) => el.setAttribute('inert', '')"
      @before-enter="(el: Element) => el.removeAttribute('inert')">
      <div
        v-if="open"
        data-backdrop
        data-modal-layer
        :style="{ '--modal-depth': layer }"
        :class="{ 'modal-fullscreen': mobileFullscreen, 'modal-sheet': phoneSheet }"
        class="modal-backdrop fixed inset-0 flex items-center justify-center p-4 md:p-8"
        @click="onBackdropClick"
      >
          <div
            v-if="open"
            ref="dialog"
            class="modal-surface-card card p-6 w-full flex flex-col max-h-[calc(100dvh-2rem)] md:max-h-[calc(100dvh-4rem)]"
            :style="{ maxWidth }"
            role="dialog"
            aria-modal="true"
            :aria-labelledby="title || $slots.header ? titleId : undefined"
            tabindex="-1"
          >
            <div v-if="title || $slots.header" class="modal-header flex shrink-0 items-center justify-between gap-3 mb-4">
              <div :id="titleId" class="min-w-0 break-words">
                <slot name="header">
                  <h2 class="text-base font-semibold">{{ title }}</h2>
                </slot>
              </div>
              <button
                :data-modal-initial-focus="mobileFullscreen || undefined"
                class="modal-close pressable shrink-0 p-2 rounded-md text-muted-foreground hover:bg-muted/50 *:pointer-events-none"
                @click="emit('close')"
                :aria-label="$t('common.actions.close')"
              >
                <svg class="w-4 h-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
                </svg>
              </button>
            </div>

            <div data-modal-body class="min-h-0 overflow-y-auto overscroll-contain">
              <slot />
            </div>

            <div v-if="$slots.footer" class="shrink-0 mt-4 pt-4 border-t border-border">
              <slot name="footer" />
            </div>
          </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
/*
 * A dialog must read as a separate surface, in light and in dark: the page
 * behind is dimmed and blurred, so it is plainly out of reach, and the card is
 * lifted off it with a firm edge and an overlay shadow. The colours are the
 * --modal-* and --shadow-overlay tokens in main.css, tuned per theme.
 */
.modal-backdrop { background: var(--modal-scrim); -webkit-backdrop-filter: blur(6px) saturate(0.8); backdrop-filter: blur(6px) saturate(0.8); }
.modal-surface-card { border-color: var(--modal-border); box-shadow: var(--shadow-overlay); }
/* The title bar is set off from the content, as the footer is. */
.modal-header { padding-block-end: 0.75rem; border-block-end: 1px solid var(--app-border); }
.modal-close { min-width: 44px; min-height: 44px; display: grid; place-items: center; }
@media (max-width: 700px), (pointer: coarse) and (max-height: 500px) and (max-width: 950px) {
  .modal-fullscreen { padding: 0; }
  .modal-fullscreen .modal-surface-card {
    height: min(100dvh, var(--app-height, 100dvh));
    max-height: 100%;
    padding: max(6px, var(--sat, env(safe-area-inset-top))) max(12px, var(--sar, env(safe-area-inset-right))) max(8px, var(--sab, env(safe-area-inset-bottom))) max(12px, var(--sal, env(safe-area-inset-left)));
    border: 0;
    border-radius: 0;
    box-shadow: none;
  }
}
/*
 * A phone sheet still stands off the screen: inset from every edge, rounded,
 * and clear of the home indicator.
 */
@media (max-width: 700px), (pointer: coarse) and (max-height: 500px) and (max-width: 950px) {
  .modal-sheet {
    align-items: flex-end;
    padding: max(12px, var(--sat, env(safe-area-inset-top))) max(12px, var(--sar, env(safe-area-inset-right))) max(12px, calc(var(--sab, env(safe-area-inset-bottom)) + 8px)) max(12px, var(--sal, env(safe-area-inset-left)));
  }
  .modal-sheet .modal-surface-card {
    max-height: 100%;
    padding: 1.25rem;
    border-radius: 1rem;
  }
  .modal-sheet.modal-surface-enter-from .modal-surface-card { transform: translateY(24px); }
  .modal-sheet.modal-surface-leave-to .modal-surface-card { transform: translateY(12px); }
}
.modal-surface-enter-active { transition: opacity var(--transition-base); }
.modal-surface-leave-active { transition: opacity var(--transition-fast); pointer-events: none; }
.modal-surface-enter-active .modal-surface-card,
.modal-surface-leave-active .modal-surface-card { transition: transform var(--transition-base); }
.modal-surface-enter-from, .modal-surface-leave-to { opacity: 0; }
.modal-surface-enter-from .modal-surface-card { transform: translateY(10px) scale(0.98); }
.modal-surface-leave-to .modal-surface-card { transform: translateY(4px) scale(0.99); }

/* Teleported fixed dialogs otherwise stay centered on the full layout
   viewport, even while the app beneath them fits above the keyboard. */
:root.keyboard-open .modal-backdrop {
  top: var(--keyboard-top, 0px);
  bottom: auto;
  height: var(--app-height, 100%);
  padding-block: max(8px, var(--sat, env(safe-area-inset-top, 0px))) 12px;
  padding-inline: max(12px, var(--sal, env(safe-area-inset-left, 0px))) max(12px, var(--sar, env(safe-area-inset-right, 0px)));
}
:root.keyboard-open .modal-surface-card {
  max-height: 100%;
  padding: 1rem;
  overflow-y: auto;
}
:root.keyboard-open .modal-header {
  padding-bottom: 0.25rem;
  margin-bottom: 0.75rem;
}
:root.keyboard-open [data-modal-body] {
  scroll-padding-block: 6px;
  min-height: min(8rem, 35vh);
}
</style>
