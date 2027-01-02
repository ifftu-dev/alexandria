<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'

import { AppAlert, AppBadge, AppButton, AppSwitch } from '@/components/ui'
import {
  comboFromEvent,
  formatCombo,
  shortcutName,
  useKeyboardShortcuts,
  type KeyCombo,
  type ShortcutDefinition,
} from '@/composables/useKeyboardShortcuts'
import {
  useTouchGestures,
  type SafeGestureActionId,
  type TouchGestureActionId,
  type TouchGestureId,
} from '@/composables/useTouchGestures'
import { inputText } from '@/settings/inputGestureRegistry'

const { t } = useI18n()
const baseId = useId()

const {
  shortcuts,
  activeKeys,
  shadowedBy,
  hasCustomShortcuts,
  saving: shortcutsSaving,
  saveError: shortcutSaveError,
  updateShortcut,
  resetShortcut,
  resetAll,
  isCustomized,
  suspendDispatch,
  validateKeyCombo,
} = useKeyboardShortcuts()

const {
  enabled: gesturesEnabled,
  bindings: gestureBindings,
  definitions: gestureDefinitions,
  safeActions: safeGestureActions,
  hasCustomBindings: hasCustomGestures,
  ready: gesturesReady,
  saving: gesturesSaving,
  saveError: gestureSaveError,
  setEnabled: setGesturesEnabled,
  setGestureAction,
  resetGesture,
  resetAllGestures,
  findDuplicateAction,
  gestureName,
} = useTouchGestures()

const gestureControlsDisabled = computed(() => !gesturesReady.value || gesturesSaving.value)

// ---- Keyboard shortcut recording & conflict state ---------------------

interface PendingConflict {
  targetId: string
  candidate: KeyCombo
  conflictWith: ShortcutDefinition
}

const recordingId = ref<string | null>(null)
const pendingConflict = ref<PendingConflict | null>(null)
const invalidMessage = ref<string>('')
const announcement = ref<string>('')

const recorderEl = ref<HTMLElement | null>(null)
const triggerButtons = new Map<string, HTMLButtonElement>()
let releaseSuspension: (() => void) | null = null

function setTriggerRef(id: string, el: unknown) {
  if (el instanceof HTMLButtonElement) {
    triggerButtons.set(id, el)
  } else {
    triggerButtons.delete(id)
  }
}

function setRecorderRef(el: unknown) {
  recorderEl.value = el instanceof HTMLElement ? el : null
}

function releaseRecorderSuspension() {
  releaseSuspension?.()
  releaseSuspension = null
}

function restoreFocus(id: string) {
  void nextTick(() => {
    triggerButtons.get(id)?.focus()
  })
}

function announce(message: string) {
  announcement.value = ''
  void nextTick(() => {
    announcement.value = message
  })
}

async function startRecording(id: string) {
  const def = shortcuts[id]
  if (!def) return
  pendingConflict.value = null
  invalidMessage.value = ''
  recordingId.value = id
  if (!releaseSuspension) {
    releaseSuspension = suspendDispatch()
  }
  announce(
    inputText('settings.personalization.input.recordingAnnouncement', {
      action: shortcutName(def),
    }),
  )
  await nextTick()
  recorderEl.value?.focus()
}

function cancelRecording(options: { restoreTriggerFocus?: boolean; silent?: boolean } = {}) {
  const previousId = recordingId.value
  recordingId.value = null
  invalidMessage.value = ''
  releaseRecorderSuspension()
  if (!options.silent) {
    announce(inputText('settings.personalization.input.cancelledAnnouncement'))
  }
  if (options.restoreTriggerFocus && previousId) {
    restoreFocus(previousId)
  }
}

function onRecorderKeydown(e: KeyboardEvent) {
  const targetId = recordingId.value
  if (!targetId) return

  // Escape always cancels recording and restores focus to the trigger button.
  if (e.key === 'Escape' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) {
    e.preventDefault()
    e.stopPropagation()
    cancelRecording({ restoreTriggerFocus: true })
    return
  }

  // Allow Tab / Shift+Tab to move focus away without trapping keyboard users.
  if (e.key === 'Tab' && !e.metaKey && !e.ctrlKey && !e.altKey) {
    cancelRecording({ restoreTriggerFocus: false, silent: true })
    return
  }

  e.preventDefault()
  e.stopPropagation()

  const combo = comboFromEvent(e)
  if (!combo) return

  const validation = validateKeyCombo(combo)
  if (!validation.valid) {
    invalidMessage.value = inputText('settings.personalization.input.invalidKey')
    announce(invalidMessage.value)
    return
  }

  const def = shortcuts[targetId]
  const result = updateShortcut(targetId, combo, { onConflict: 'reject' })
  if (result.status === 'conflict') {
    pendingConflict.value = {
      targetId,
      candidate: combo,
      conflictWith: result.conflictWith,
    }
    recordingId.value = null
    invalidMessage.value = ''
    releaseRecorderSuspension()
    announce(
      inputText('settings.personalization.input.conflictTitle', {
        combo: formatCombo(combo),
        other: shortcutName(result.conflictWith),
      }),
    )
    return
  }

  if (result.status === 'updated') {
    recordingId.value = null
    pendingConflict.value = null
    invalidMessage.value = ''
    releaseRecorderSuspension()
    restoreFocus(targetId)
    void result.persisted.then((ok) => {
      if (ok && def) {
        announce(
          inputText('settings.personalization.input.updatedAnnouncement', {
            action: shortcutName(def),
            combo: formatCombo(result.keys),
          }),
        )
      }
    })
  }
}

function onRecorderBlur() {
  if (!recordingId.value) return
  cancelRecording({ restoreTriggerFocus: false, silent: true })
}

async function confirmSwapConflict() {
  const conflict = pendingConflict.value
  if (!conflict) return
  const def = shortcuts[conflict.targetId]
  const result = updateShortcut(conflict.targetId, conflict.candidate, { onConflict: 'swap' })
  pendingConflict.value = null
  restoreFocus(conflict.targetId)
  if (result.status === 'swapped' && def) {
    const ok = await result.persisted
    if (ok) {
      announce(
        inputText('settings.personalization.input.swappedAnnouncement', {
          action: shortcutName(def),
          other: shortcutName(result.swappedWith),
        }),
      )
    }
  }
}

function dismissConflict() {
  const targetId = pendingConflict.value?.targetId ?? null
  pendingConflict.value = null
  announce(inputText('settings.personalization.input.cancelledAnnouncement'))
  if (targetId) restoreFocus(targetId)
}

async function handleResetShortcut(id: string) {
  const def = shortcuts[id]
  if (!def) return
  if (recordingId.value === id) cancelRecording({ silent: true })
  if (pendingConflict.value?.targetId === id) pendingConflict.value = null
  const ok = await resetShortcut(id)
  if (ok) {
    announce(
      inputText('settings.personalization.input.resetAnnouncement', {
        action: shortcutName(def),
        combo: formatCombo(def.defaultKeys),
      }),
    )
  }
}

async function handleResetAllShortcuts() {
  if (recordingId.value) cancelRecording({ silent: true })
  pendingConflict.value = null
  const ok = await resetAll()
  if (ok) {
    announce(inputText('settings.personalization.input.resetAllAnnouncement'))
  }
}

onUnmounted(() => {
  releaseRecorderSuspension()
})

// ---- Touch gesture helpers --------------------------------------------

const shortcutList = computed(() => Object.values(shortcuts))

function actionLabel(action: TouchGestureActionId): string {
  if (action === 'none') {
    return inputText('settings.personalization.input.gesturesUnassigned')
  }
  const def = shortcuts[action]
  return def ? shortcutName(def) : action
}

function alternativeHint(action: TouchGestureActionId): string | null {
  if (action === 'none') return null
  const combo = activeKeys(action)
  if (!combo) return null
  return inputText('settings.personalization.input.gesturesAlternative', {
    combo,
  })
}

function duplicateGestureNote(gestureId: TouchGestureId): string | null {
  const action = gestureBindings[gestureId]
  const other = findDuplicateAction(gestureId, action)
  if (!other) return null
  return inputText('settings.personalization.input.gesturesDuplicateNote', {
    other: gestureName(other),
  })
}

async function onGestureToggle(value: boolean) {
  await setGesturesEnabled(value)
}

async function onGestureActionChange(gestureId: TouchGestureId, event: Event) {
  const target = event.target
  if (!(target instanceof HTMLSelectElement)) return
  const next = target.value as TouchGestureActionId
  const ok = await setGestureAction(gestureId, next)
  if (!ok) {
    target.value = gestureBindings[gestureId]
    return
  }
  announce(
    inputText('settings.personalization.input.gesturesUpdatedAnnouncement', {
      gesture: gestureName(gestureId),
      action: actionLabel(next),
    }),
  )
}

async function handleResetGesture(gestureId: TouchGestureId) {
  const ok = await resetGesture(gestureId)
  if (ok) {
    announce(
      inputText('settings.personalization.input.gesturesUpdatedAnnouncement', {
        gesture: gestureName(gestureId),
        action: actionLabel(gestureBindings[gestureId]),
      }),
    )
  }
}

async function handleResetAllGestures() {
  const ok = await resetAllGestures()
  if (ok) {
    announce(inputText('settings.personalization.input.gesturesResetAnnouncement'))
  }
}

function safeActionOptionLabel(actionId: SafeGestureActionId): string {
  const def = shortcuts[actionId]
  return def ? shortcutName(def) : actionId
}
</script>

<template>
  <div class="space-y-8" data-testid="keyboard-gestures-settings-panel">
    <p class="sr-only" role="status" aria-live="polite" aria-atomic="true">
      {{ announcement }}
    </p>

    <!-- ──────────── Keyboard shortcuts ──────────── -->
    <section :aria-labelledby="`${baseId}-shortcuts-heading`">
      <div class="mb-2 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h4 :id="`${baseId}-shortcuts-heading`" class="text-sm font-semibold text-foreground">
            {{ t('settings.personalization.shortcutsTitle') }}
          </h4>
          <p class="mt-0.5 text-xs text-muted-foreground">
            {{ inputText('settings.personalization.input.shortcutsSyncNote') }}
          </p>
        </div>
        <AppButton
          variant="ghost"
          size="sm"
          :disabled="!hasCustomShortcuts || shortcutsSaving"
          data-testid="reset-all-shortcuts"
          @click="handleResetAllShortcuts"
        >
          {{ t('settings.personalization.resetAll') }}
        </AppButton>
      </div>

      <p class="mb-3 text-xs text-muted-foreground">
        {{ t('settings.personalization.shortcutsHint') }}
      </p>

      <AppAlert
        v-if="shortcutSaveError"
        variant="error"
        role="alert"
        class="mb-3 text-xs"
        data-testid="shortcut-save-error"
      >
        {{ shortcutSaveError }}
      </AppAlert>

      <AppAlert
        v-if="invalidMessage"
        variant="warning"
        role="alert"
        class="mb-3 text-xs"
        data-testid="shortcut-invalid-alert"
      >
        {{ invalidMessage }}
      </AppAlert>

      <AppAlert
        v-if="pendingConflict"
        variant="warning"
        role="alert"
        class="mb-3"
        data-testid="shortcut-conflict-alert"
      >
        <div class="flex flex-wrap items-center justify-between gap-3">
          <p class="text-xs text-foreground">
            {{
              inputText('settings.personalization.input.conflictTitle', {
                combo: formatCombo(pendingConflict.candidate),
                other: shortcutName(pendingConflict.conflictWith),
              })
            }}
          </p>
          <div class="flex items-center gap-2">
            <AppButton
              variant="primary"
              size="xs"
              :disabled="shortcutsSaving"
              data-testid="shortcut-conflict-swap"
              @click="confirmSwapConflict"
            >
              {{ inputText('settings.personalization.input.conflictSwap') }}
            </AppButton>
            <AppButton
              variant="secondary"
              size="xs"
              data-testid="shortcut-conflict-keep"
              @click="dismissConflict"
            >
              {{ inputText('settings.personalization.input.conflictKeep') }}
            </AppButton>
          </div>
        </div>
      </AppAlert>

      <div class="divide-y divide-border/50 rounded-lg border border-border bg-surface">
        <div
          v-for="def in shortcutList"
          :key="def.id"
          class="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
          :data-testid="`shortcut-row-${def.id}`"
        >
          <div class="flex min-w-0 flex-wrap items-center gap-2">
            <span class="[overflow-wrap:anywhere] text-sm text-foreground">{{ shortcutName(def) }}</span>
            <AppBadge v-if="isCustomized(def.id)" variant="secondary">
              {{ inputText('settings.personalization.input.customizedBadge') }}
            </AppBadge>
            <span v-if="shadowedBy(def.id)" class="basis-full text-xs text-muted-foreground" :data-testid="`shortcut-taken-${def.id}`">
              {{ t('settings.personalization.shortcutTaken', { other: shortcutName(shadowedBy(def.id)!) }) }}
            </span>
          </div>

          <div class="flex shrink-0 items-center gap-2">
            <template v-if="recordingId === def.id">
              <kbd
                :ref="setRecorderRef"
                role="textbox"
                aria-readonly="true"
                :aria-label="t('settings.personalization.pressKeys')"
                tabindex="0"
                class="inline-flex min-w-[84px] items-center justify-center rounded-md border border-primary bg-primary/10 px-2.5 py-1 font-mono text-xs text-primary-text ring-2 ring-primary/30 focus:outline-none"
                :data-testid="`shortcut-recorder-${def.id}`"
                @keydown="onRecorderKeydown"
                @blur="onRecorderBlur"
              >
                {{ t('settings.personalization.pressKeys') }}
              </kbd>
              <AppButton
                variant="ghost"
                size="xs"
                :data-testid="`shortcut-cancel-${def.id}`"
                @mousedown.prevent
                @click="cancelRecording({ restoreTriggerFocus: true })"
              >
                {{ inputText('settings.personalization.input.cancelRecording') }}
              </AppButton>
            </template>

            <template v-else>
              <button
                :ref="(el) => setTriggerRef(def.id, el)"
                type="button"
                :disabled="shortcutsSaving"
                class="pressable inline-flex min-w-[60px] items-center justify-center rounded-md border border-border bg-muted/40 px-2.5 py-1 font-mono text-xs text-foreground transition-colors hover:bg-muted/70 focus:outline-none focus-visible:ring-2 focus-visible:ring-primary disabled:cursor-not-allowed disabled:opacity-50"
                :aria-label="
                  inputText('settings.personalization.input.rebindAria', {
                    action: shortcutName(def),
                    combo: activeKeys(def.id) || '—',
                  })
                "
                :data-testid="`shortcut-trigger-${def.id}`"
                @click="startRecording(def.id)"
              >
                {{ activeKeys(def.id) || '—' }}
              </button>

              <button
                v-if="isCustomized(def.id)"
                type="button"
                :disabled="shortcutsSaving"
                class="text-xs text-muted-foreground transition-colors hover:text-foreground focus:outline-none focus-visible:underline disabled:cursor-not-allowed disabled:opacity-50"
                :title="t('settings.personalization.resetToDefault')"
                :aria-label="`${t('settings.personalization.resetToDefault')}: ${shortcutName(def)}`"
                :data-testid="`shortcut-reset-${def.id}`"
                @click="handleResetShortcut(def.id)"
              >
                {{ t('settings.personalization.reset') }}
              </button>
            </template>
          </div>
        </div>
      </div>
    </section>

    <!-- ──────────── Opt-in touch gesture shortcuts ──────────── -->
    <section :aria-labelledby="`${baseId}-gestures-heading`">
      <div class="mb-2 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h4 :id="`${baseId}-gestures-heading`" class="text-sm font-semibold text-foreground">
            {{ inputText('settings.personalization.input.gesturesTitle') }}
          </h4>
          <p class="mt-0.5 text-xs text-muted-foreground">
            {{ inputText('settings.personalization.input.gesturesDeviceNote') }}
          </p>
        </div>
        <AppButton
          v-if="gesturesEnabled"
          variant="ghost"
          size="sm"
          :disabled="!hasCustomGestures || gestureControlsDisabled"
          data-testid="reset-all-gestures"
          @click="handleResetAllGestures"
        >
          {{ inputText('settings.personalization.input.gesturesResetAll') }}
        </AppButton>
      </div>

      <div class="rounded-lg border border-border bg-surface p-4">
        <AppAlert
          v-if="gestureSaveError"
          variant="error"
          role="alert"
          class="mb-3 text-xs"
          data-testid="gesture-save-error"
        >
          {{ gestureSaveError }}
        </AppAlert>

        <div class="flex items-start justify-between gap-4">
          <div class="min-w-0">
            <p class="text-sm font-medium text-foreground">
              {{ inputText('settings.personalization.input.gesturesEnableLabel') }}
            </p>
            <p class="mt-0.5 text-xs text-muted-foreground">
              {{ inputText('settings.personalization.input.gesturesEnableDesc') }}
            </p>
          </div>
          <AppSwitch
            :model-value="gesturesEnabled"
            :disabled="gestureControlsDisabled"
            :label="inputText('settings.personalization.input.gesturesEnableLabel')"
            data-testid="touch-gestures-toggle"
            @update:model-value="onGestureToggle"
          />
        </div>

        <p
          v-if="!gesturesEnabled"
          class="mt-3 text-xs text-muted-foreground"
          data-testid="touch-gestures-disabled-hint"
        >
          {{ inputText('settings.personalization.input.gesturesDisabledHint') }}
        </p>

        <div
          v-else
          class="mt-4 divide-y divide-border/50 border-t border-border/50 pt-1"
          data-testid="touch-gestures-list"
        >
          <div
            v-for="def in gestureDefinitions"
            :key="def.id"
            class="flex flex-wrap items-center justify-between gap-3 py-3"
            :data-testid="`gesture-row-${def.id}`"
          >
            <div class="min-w-0 flex-1 basis-40 [overflow-wrap:anywhere]">
              <p class="text-sm text-foreground">{{ gestureName(def.id) }}</p>
              <p
                v-if="alternativeHint(gestureBindings[def.id])"
                class="mt-0.5 text-xs text-muted-foreground"
              >
                {{ alternativeHint(gestureBindings[def.id]) }}
              </p>
              <p
                v-if="duplicateGestureNote(def.id)"
                class="mt-0.5 text-xs text-warning"
                :data-testid="`gesture-duplicate-${def.id}`"
              >
                {{ duplicateGestureNote(def.id) }}
              </p>
            </div>

            <div class="flex min-w-0 max-w-full items-center gap-2">
              <select
                :value="gestureBindings[def.id]"
                :disabled="gestureControlsDisabled"
                :aria-label="
                  inputText('settings.personalization.input.gesturesActionAria', {
                    gesture: gestureName(def.id),
                  })
                "
                class="min-w-0 max-w-full rounded-md border border-border bg-muted/40 px-2.5 py-1.5 text-xs text-foreground disabled:cursor-not-allowed disabled:opacity-50"
                :data-testid="`gesture-select-${def.id}`"
                @change="onGestureActionChange(def.id, $event)"
              >
                <option value="none">
                  {{ inputText('settings.personalization.input.gesturesUnassigned') }}
                </option>
                <option v-for="actionId in safeGestureActions" :key="actionId" :value="actionId">
                  {{ safeActionOptionLabel(actionId) }}
                </option>
              </select>

              <button
                v-if="gestureBindings[def.id] !== def.defaultAction"
                type="button"
                :disabled="gestureControlsDisabled"
                class="text-xs text-muted-foreground transition-colors hover:text-foreground focus:outline-none focus-visible:underline disabled:cursor-not-allowed disabled:opacity-50"
                :title="t('settings.personalization.resetToDefault')"
                :aria-label="`${t('settings.personalization.resetToDefault')}: ${gestureName(def.id)}`"
                :data-testid="`gesture-reset-${def.id}`"
                @click="handleResetGesture(def.id)"
              >
                {{ t('settings.personalization.reset') }}
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
