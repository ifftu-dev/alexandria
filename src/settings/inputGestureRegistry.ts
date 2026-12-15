/**
 * Isolated registry definitions for new device-scoped input settings and
 * fallback i18n copy for the keyboard & gestures personalization area.
 *
 * Kept separate from `src-tauri/src/settings/registry.rs` and
 * `src/locales/en/settings.json` so parallel tracks can integrate them cleanly
 * without merge conflicts.
 */

import { i18n } from '@/i18n'
import type { SettingKind, SettingScope } from '@/composables/useSettings'

/** Device-scoped toggle for opt-in touch gesture shortcuts (defaults to false). */
export const TOUCH_GESTURES_ENABLED_KEY = 'input.touch_gestures_enabled'

/** Device-scoped JSON map of touch gesture trigger id → safe navigation action id. */
export const TOUCH_GESTURE_BINDINGS_KEY = 'input.touch_gesture_bindings'

export interface DeviceSettingDefinition {
  readonly key: string
  readonly scope: Extract<SettingScope, 'device'>
  readonly category: 'Input'
  readonly kind: SettingKind
  readonly label: string
  readonly description: string
  readonly default_value: string
}

/**
 * Canonical definitions for the new device-scoped keys to mirror into
 * `src-tauri/src/settings/registry.rs` (`keys::*`, `all_entries()`, `lookup()`).
 */
export const INPUT_DEVICE_SETTING_DEFINITIONS: readonly DeviceSettingDefinition[] = [
  {
    key: TOUCH_GESTURES_ENABLED_KEY,
    scope: 'device',
    category: 'Input',
    kind: 'bool',
    label: 'Touch gesture shortcuts',
    description:
      'Enable opt-in two-finger touch gesture shortcuts on this device for safe navigation actions.',
    default_value: 'false',
  },
  {
    key: TOUCH_GESTURE_BINDINGS_KEY,
    scope: 'device',
    category: 'Input',
    kind: 'json',
    label: 'Touch gesture bindings',
    description:
      'Per-device mapping from two-finger touch gestures to safe navigation actions.',
    default_value: '{}',
  },
] as const

/**
 * Planned i18n keys under `settings.personalization.input.*` with English
 * fallbacks. Components read through `inputText()` so they use translated
 * catalog entries automatically once merged into `src/locales/*`, without
 * rendering raw key paths beforehand.
 */
export const INPUT_PERSONALIZATION_I18N_DEFAULTS = {
  'settings.personalization.input.shortcutsSyncNote':
    'Synced across your devices for this profile.',
  'settings.personalization.input.cancelRecording': 'Cancel',
  'settings.personalization.input.rebindAria':
    '{action}, current shortcut {combo}. Activate to rebind.',
  'settings.personalization.input.recordingAnnouncement':
    'Recording shortcut for {action}. Press a key combination, or press Escape to cancel.',
  'settings.personalization.input.updatedAnnouncement':
    '{action} shortcut set to {combo}.',
  'settings.personalization.input.swappedAnnouncement':
    'Swapped {action} and {other} shortcuts.',
  'settings.personalization.input.cancelledAnnouncement':
    'Shortcut recording cancelled.',
  'settings.personalization.input.resetAnnouncement':
    '{action} shortcut reset to {combo}.',
  'settings.personalization.input.resetAllAnnouncement':
    'All keyboard shortcuts reset to defaults.',
  'settings.personalization.input.invalidKey':
    'That key cannot be assigned by itself. Try a modifier combination or another key.',
  'settings.personalization.input.conflictTitle':
    '{combo} is already assigned to {other}.',
  'settings.personalization.input.conflictSwap': 'Swap bindings',
  'settings.personalization.input.conflictKeep': 'Keep existing',
  'settings.personalization.input.customizedBadge': 'Custom',
  'settings.personalization.input.saveShortcutError':
    'Could not save keyboard shortcuts: {msg}',
  'settings.personalization.input.saveGestureError':
    'Could not save touch gesture settings: {msg}',
  'settings.personalization.input.gestureUnavailableError':
    'Touch gesture settings are not ready on this device yet.',
  'settings.personalization.input.gesturesTitle': 'Touch gestures',
  'settings.personalization.input.gesturesDeviceNote':
    'Saved on this device only. Off by default.',
  'settings.personalization.input.gesturesEnableLabel':
    'Enable touch gesture shortcuts',
  'settings.personalization.input.gesturesEnableDesc':
    'Use two-finger gestures for safe navigation actions. Single-finger scrolling, system back swipes, text inputs, media controls, and drag-and-drop are never intercepted.',
  'settings.personalization.input.gesturesResetAll': 'Reset gestures',
  'settings.personalization.input.gesturesResetAnnouncement':
    'Touch gestures reset to defaults.',
  'settings.personalization.input.gesturesUpdatedAnnouncement':
    '{gesture} set to {action}.',
  'settings.personalization.input.gesturesDisabledHint':
    'Turn on touch gesture shortcuts above to customize bindings on this device. Every action also has a button and keyboard shortcut.',
  'settings.personalization.input.gesturesAlternative':
    'Also available via {combo} or toolbar controls.',
  'settings.personalization.input.gesturesUnassigned': 'Unassigned',
  'settings.personalization.input.gesturesDuplicateNote':
    'Also assigned to {other}.',
  'settings.personalization.input.gesturesActionAria':
    'Action for {gesture}',
  'settings.personalization.input.gesturesModalHeading': 'Touch gestures',
  'settings.personalization.input.gesturesModalNote':
    'Enabled on this device. Every gesture also has a toolbar button and keyboard shortcut.',
  'settings.personalization.input.gestureNames.two-finger-swipe-right':
    'Two-finger swipe right',
  'settings.personalization.input.gestureNames.two-finger-swipe-left':
    'Two-finger swipe left',
  'settings.personalization.input.gestureNames.two-finger-swipe-down':
    'Two-finger swipe down',
  'settings.personalization.input.gestureNames.two-finger-swipe-up':
    'Two-finger swipe up',
  'settings.personalization.input.gestureNames.two-finger-double-tap':
    'Two-finger double tap',
} as const

export type InputPersonalizationI18nKey = keyof typeof INPUT_PERSONALIZATION_I18N_DEFAULTS

function interpolate(template: string, params?: Record<string, string | number>): string {
  if (!params) return template
  return template.replace(/\{(\w+)\}/g, (_, token: string) =>
    token in params ? String(params[token]) : `{${token}}`,
  )
}

/**
 * Translate an input-personalization key when present in the active locale
 * catalog, falling back to the English default string with `{param}` expansion.
 */
export function inputText(
  key: InputPersonalizationI18nKey,
  params?: Record<string, string | number>,
): string {
  const { t, te } = i18n.global
  if (te(key)) {
    return params ? t(key, params) : t(key)
  }
  return interpolate(INPUT_PERSONALIZATION_I18N_DEFAULTS[key], params)
}
