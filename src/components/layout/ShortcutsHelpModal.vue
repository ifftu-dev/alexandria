<script setup lang="ts">
/**
 * The keyboard-shortcut cheat sheet, opened with Cmd/Ctrl + ?.
 *
 * Rendered from the live shortcut registry rather than a hand-written list,
 * so it shows the user's *current* bindings — including any they rebound —
 * and cannot drift out of date when a shortcut is added or changed. When
 * opt-in touch gesture shortcuts are enabled on this device, active gestures
 * appear below with their non-gesture alternatives.
 */

import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import { AppModal } from '@/components/ui'
import { shortcutName, useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { useTouchGestures } from '@/composables/useTouchGestures'
import { inputText } from '@/settings/inputGestureRegistry'

defineProps<{ open: boolean }>()
defineEmits<{ close: [] }>()

const { t } = useI18n()
const { shortcuts, formatCombo } = useKeyboardShortcuts()
const { enabled: gesturesEnabled, bindings: gestureBindings, definitions: gestureDefinitions, gestureName } =
  useTouchGestures()

const rows = computed(() =>
  Object.values(shortcuts).map((def) => ({
    id: def.id,
    name: shortcutName(def),
    combo: formatCombo(def.keys),
  })),
)

const activeGestureRows = computed(() => {
  if (!gesturesEnabled.value) return []
  return gestureDefinitions
    .map((def) => {
      const actionId = gestureBindings[def.id]
      if (actionId === 'none') return null
      const shortcutDef = shortcuts[actionId]
      return {
        id: def.id,
        gesture: gestureName(def.id),
        action: shortcutDef ? shortcutName(shortcutDef) : actionId,
        combo: shortcutDef ? formatCombo(shortcutDef.keys) : null,
      }
    })
    .filter((row): row is NonNullable<typeof row> => row !== null)
})
</script>

<template>
  <AppModal
    :open="open"
    :title="t('settings.personalization.shortcutsModalTitle')"
    max-width="30rem"
    @close="$emit('close')"
  >
    <div class="space-y-4">
      <div class="space-y-1">
        <div
          v-for="row in rows"
          :key="row.id"
          class="flex items-center justify-between gap-4 rounded-lg px-3 py-2 text-sm"
        >
          <span class="min-w-0 flex-1 truncate text-foreground">{{ row.name }}</span>
          <kbd
            class="shrink-0 rounded border border-border bg-muted px-2 py-1 font-mono text-xs text-foreground"
            >{{ row.combo }}</kbd
          >
        </div>
      </div>

      <div
        v-if="activeGestureRows.length > 0"
        class="space-y-1 border-t border-border/60 pt-3"
        data-testid="shortcuts-modal-gestures"
      >
        <h4 class="px-3 pb-1 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ inputText('settings.personalization.input.gesturesModalHeading') }}
        </h4>
        <div
          v-for="row in activeGestureRows"
          :key="row.id"
          class="flex items-center justify-between gap-4 rounded-lg px-3 py-2 text-sm"
        >
          <span class="min-w-0 flex-1 truncate text-foreground">{{ row.action }}</span>
          <span class="shrink-0 rounded border border-border bg-muted px-2 py-1 text-xs text-foreground">
            {{ row.gesture }}
          </span>
        </div>
        <p class="px-3 pt-1 text-xs text-muted-foreground">
          {{ inputText('settings.personalization.input.gesturesModalNote') }}
        </p>
      </div>

      <p class="px-3 pt-1 text-xs text-muted-foreground">
        {{ t('settings.personalization.shortcutsModalHint') }}
      </p>
    </div>
  </AppModal>
</template>
