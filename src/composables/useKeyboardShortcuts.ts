/**
 * Centralized keyboard shortcuts with user-customizable bindings.
 *
 * Defaults:
 *   Cmd/Ctrl + F → search (OmniSearch)
 *   Cmd/Ctrl + B → toggle sidebar
 *   Cmd/Ctrl + , → settings
 *   Cmd/Ctrl + [ → navigate back
 *   Cmd/Ctrl + ] → navigate forward
 *   Cmd/Ctrl + ? → show this list
 *   /            → focus search (outside editable fields)
 *
 * Users can rebind any shortcut via the Settings → Keyboard Shortcuts
 * section. Bindings are persisted in localStorage.
 *
 * Architecture:
 *   The composable owns one global keydown listener. Components register
 *   handlers via `registerAction(id, handler)` and the listener
 *   dispatches by matching the pressed keys against the active bindings.
 *   Handlers are de-registered when the component unmounts.
 */

import { computed, reactive, ref, onMounted, onUnmounted, readonly, watch } from 'vue'
import { i18n } from '@/i18n'
import { isMac } from '@/composables/usePlatform'
import { useSettings, type SettingEntry } from '@/composables/useSettings'

/**
 * Per-profile settings key holding user overrides.
 *
 * Registered `Scope::Sync` in the Rust settings registry, which is what makes
 * custom bindings follow a user to their other devices — see
 * `settings::registry::keys::UI_KEYBOARD_SHORTCUTS` and the app-settings sync
 * path in `p2p::sync`. Exported so a test can pin the two ends together.
 */
export const SHORTCUTS_SETTING_KEY = 'input.keyboard_shortcuts'
const SETTING_KEY = SHORTCUTS_SETTING_KEY
const SHORTCUTS_CACHE_KEY = 'alexandria-keyboard-shortcuts'

/** A single key combination: modifier flags + a key name. */
export interface KeyCombo {
  /** Whether the platform modifier is required (Cmd on macOS, Ctrl elsewhere). */
  mod: boolean
  shift: boolean
  alt: boolean
  /** The `KeyboardEvent.key` value (case-insensitive match), used for display. */
  key: string
  /**
   * Physical key (`KeyboardEvent.code`), matched in preference to `key` when
   * present.
   *
   * Needed because `key` is the *produced character*, which is unreliable for
   * punctuation. "?" is Shift+"/" on a US layout, but with a modifier held some
   * engines report the unshifted "/" instead — so a binding stored as "?" never
   * fires, while the same binding on a letter works fine because
   * `toLowerCase()` collapses "U" and "u".
   *
   * Matching the physical key sidesteps the question entirely and is what
   * editors do. Optional so existing stored bindings (and every letter
   * shortcut) keep matching on `key` exactly as before.
   */
  code?: string
}

export interface ShortcutDefinition {
  id: string
  label: string
  /** The currently active binding (may differ from `defaultKeys` if the user customized it). */
  keys: KeyCombo
  /** The factory default — used for "reset to default". */
  defaultKeys: KeyCombo
}

export type ShortcutInvalidReason = 'unknown-id' | 'bare-modifier' | 'reserved-key' | 'empty-key'

export type ShortcutValidationResult =
  | { valid: true }
  | { valid: false; reason: Exclude<ShortcutInvalidReason, 'unknown-id'> }

export type UpdateShortcutResult =
  | { status: 'updated'; id: string; keys: KeyCombo }
  | { status: 'swapped'; id: string; keys: KeyCombo; swappedWith: ShortcutDefinition }
  | { status: 'conflict'; id: string; conflictWith: ShortcutDefinition }
  | { status: 'invalid'; id: string; reason: ShortcutInvalidReason }

export interface UpdateShortcutOptions {
  /**
   * How to handle a binding already assigned to another shortcut.
   * - `'reject'` (default): refuse the change and return `{ status: 'conflict', conflictWith }`.
   * - `'swap'`: exchange bindings between the target shortcut and the conflicting one.
   * - `'allow'`: apply without checking conflicts (reserved for internal/test callers).
   */
  onConflict?: 'reject' | 'swap' | 'allow'
}

const BARE_MODIFIER_KEYS = new Set(['Meta', 'Control', 'Shift', 'Alt'])
const RESERVED_UNMODIFIED_KEYS = new Set([
  'Escape',
  'Tab',
  'Enter',
  ' ',
  'Spacebar',
  'Backspace',
  'Delete',
  'CapsLock',
  'Dead',
  'Unidentified',
])

// ---- Default bindings -----------------------------------------------

function combo(key: string, mod = true, shift = false, alt = false, code?: string): KeyCombo {
  return { mod, shift, alt, key, ...(code ? { code } : {}) }
}

const DEFAULT_SHORTCUTS: Record<string, { label: string; keys: KeyCombo }> = {
  search: { label: 'Search', keys: combo('f') },
  'toggle-sidebar': { label: 'Toggle sidebar', keys: combo('b') },
  'toggle-chat': { label: 'Open or close chat', keys: combo('j') },
  settings: { label: 'Open settings', keys: combo(',') },
  'nav-back': { label: 'Navigate back', keys: combo('[') },
  'nav-forward': { label: 'Navigate forward', keys: combo(']') },
  'focus-search': { label: 'Focus search (no modifier)', keys: combo('/', false) },
  'switch-profile': { label: 'Switch user', keys: combo('u', true, true) },
  'toggle-mode': { label: 'Switch learner/instructor mode', keys: combo('m', true, true) },
  // `shift: true` is not decoration — on most layouts "?" is Shift+"/", so
  // the event arrives with shiftKey set and key "?". A combo without it would
  // never match. `formatCombo` hides the redundant ⇧ when rendering.
  // `code: 'Slash'` is what actually matches; `key: '?'` is only what the sheet
  // displays. See KeyCombo.code — a "?" binding matched by character does not
  // reliably fire.
  'shortcuts-help': {
    label: 'Show keyboard shortcuts',
    keys: combo('?', true, true, false, 'Slash'),
  },
}

/** The shipped defaults, exposed so tests can assert on binding shape. */
export const DEFAULT_SHORTCUTS_FOR_TEST = DEFAULT_SHORTCUTS

/** Ids of every shipped shortcut, in registration order. */
export const DEFAULT_SHORTCUT_IDS = Object.keys(DEFAULT_SHORTCUTS)

/**
 * Display name for a shortcut, translated when a catalog entry exists.
 *
 * Falls back to the registry's English `label` rather than rendering a raw key
 * path: a shortcut added in code but not yet given a translation key must
 * still be nameable, since a settings row or cheat-sheet line that silently
 * shows `settings.personalization.shortcutNames.foo` is worse than one showing
 * English.
 *
 * Lives here rather than in either component so the Settings list and the help
 * sheet cannot disagree about what a shortcut is called.
 */
export function shortcutName(def: ShortcutDefinition): string {
  const key = `settings.personalization.shortcutNames.${def.id}`
  const { t, te } = i18n.global
  return te(key) ? t(key) : def.label
}

// ---- Global state (singleton) ----------------------------------------

/** Reactive map of id → ShortcutDefinition. Shared across all consumers. */
const shortcuts: Record<string, ShortcutDefinition> = reactive({})
/**
 * A handler for a shortcut. One with `when` is scoped: it runs only while
 * `when` holds, and then it takes the key from the unscoped handlers (the
 * search of the surface that has focus, ahead of the app-wide search).
 */
interface ActionHandler { run: () => void; when?: () => boolean }
const handlers = new Map<string, Set<ActionHandler>>()
let listenerInstalled = false
let initialized = false
let settingsWatchInstalled = false
let suspendCount = 0
const suspended = ref(false)

/** Runtime guard for KeyCombo objects parsed from localStorage or synced JSON. */
export function isValidKeyCombo(value: unknown): value is KeyCombo {
  if (!value || typeof value !== 'object') return false
  const candidate = value as Record<string, unknown>
  if (
    typeof candidate.mod !== 'boolean' ||
    typeof candidate.shift !== 'boolean' ||
    typeof candidate.alt !== 'boolean' ||
    typeof candidate.key !== 'string' ||
    candidate.key.length === 0
  ) {
    return false
  }
  if (candidate.code !== undefined && (typeof candidate.code !== 'string' || candidate.code.length === 0)) {
    return false
  }
  return true
}

function normalizeCombo(c: KeyCombo): KeyCombo {
  return {
    mod: c.mod,
    shift: c.shift,
    alt: c.alt,
    key: c.key,
    ...(c.code ? { code: c.code } : {}),
  }
}

function writeCache(overrides: Record<string, KeyCombo>) {
  if (typeof localStorage === 'undefined') return
  try {
    if (Object.keys(overrides).length > 0) {
      localStorage.setItem(SHORTCUTS_CACHE_KEY, JSON.stringify(overrides))
    } else {
      localStorage.removeItem(SHORTCUTS_CACHE_KEY)
    }
  } catch {
    // Storage unavailable — ignore.
  }
}

function clearCache() {
  if (typeof localStorage === 'undefined') return
  try {
    localStorage.removeItem(SHORTCUTS_CACHE_KEY)
  } catch {
    // Storage unavailable — ignore.
  }
}

function resetInMemoryToDefaults() {
  for (const def of Object.values(shortcuts)) {
    def.keys = { ...def.defaultKeys }
  }
}

function applyOverridesRecord(parsed: unknown) {
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return
  for (const [id, candidate] of Object.entries(parsed as Record<string, unknown>)) {
    if (shortcuts[id] && isValidKeyCombo(candidate)) {
      shortcuts[id].keys = normalizeCombo(candidate)
    }
  }
}

function applyFromSettingEntry(found: SettingEntry | undefined) {
  // Reset every binding to its factory default before applying the
  // active profile's overrides. Without this step, a previous
  // profile's customizations would linger in the singleton on
  // profile switch.
  resetInMemoryToDefaults()

  if (!found || found.is_default) {
    // Profile uses defaults — leave the reset above in place and clear any
    // stale cache left behind by a previously-active profile.
    clearCache()
    return
  }

  try {
    const parsed: unknown = JSON.parse(found.current_value)
    applyOverridesRecord(parsed)
    writeCache(collectOverrides())
  } catch {
    // Corrupt remote value — leave defaults and drop stale cache.
    clearCache()
  }
}

function installSettingsWatch() {
  if (settingsWatchInstalled) return
  settingsWatchInstalled = true
  const { ready, byKey } = useSettings()

  watch(ready, (isReady, wasReady) => {
    if (wasReady && !isReady) {
      resetShortcutsForProfileLock()
    }
  })

  watch(
    () => byKey.value.get(SETTING_KEY),
    (entry) => {
      if (!ready.value) return
      applyFromSettingEntry(entry)
    },
    { deep: true },
  )
}

function init() {
  if (initialized) return
  initialized = true

  // Populate from defaults.
  for (const [id, def] of Object.entries(DEFAULT_SHORTCUTS)) {
    shortcuts[id] = {
      id,
      label: def.label,
      keys: { ...def.keys },
      defaultKeys: { ...def.keys },
    }
  }

  installSettingsWatch()

  const { ready, byKey } = useSettings()
  if (ready.value) {
    applyFromSettingEntry(byKey.value.get(SETTING_KEY))
    return
  }

  // Synchronous fast path: read whatever localStorage cached from the
  // last session so shortcuts work before the per-profile settings
  // store has hydrated. `initShortcutsFromSettings` (called from
  // App.vue after profile unlock) reconciles with the canonical value.
  if (typeof localStorage === 'undefined') return
  try {
    const stored = localStorage.getItem(SHORTCUTS_CACHE_KEY)
    if (stored) {
      const parsed: unknown = JSON.parse(stored)
      applyOverridesRecord(parsed)
    }
  } catch {
    // Corrupt storage — ignore, defaults will apply.
  }
}

function collectOverrides(): Record<string, KeyCombo> {
  const overrides: Record<string, KeyCombo> = {}
  for (const [id, def] of Object.entries(shortcuts)) {
    if (!comboEqual(def.keys, def.defaultKeys)) {
      overrides[id] = normalizeCombo(def.keys)
    }
  }
  return overrides
}

function persist() {
  const overrides = collectOverrides()
  // localStorage mirror powers the synchronous fast path on next launch.
  writeCache(overrides)
  // Per-profile settings store — propagates to the user's other devices.
  void useSettings().setSetting(SETTING_KEY, JSON.stringify(overrides)).catch(() => {})
}

/**
 * Reset in-memory bindings and clear the fast-path cache when a profile locks.
 * Also triggered automatically when `clearSettingsCache()` drops `ready` from
 * `true` to `false`, so a previous profile's bindings never linger into the
 * profile picker or another profile.
 */
export function resetShortcutsForProfileLock(): void {
  init()
  resetInMemoryToDefaults()
  clearCache()
}

/** Hydrate from the per-profile settings store. Call once after profile unlock. */
export async function initShortcutsFromSettings(): Promise<void> {
  init()
  const { entries, initialize } = useSettings()
  await initialize()
  const found = entries.value.find((e) => e.key === SETTING_KEY)
  applyFromSettingEntry(found)
}

/** Exact equality between two bindings (including physical key code when set). */
export function comboEqual(a: KeyCombo, b: KeyCombo): boolean {
  return (
    a.key.toLowerCase() === b.key.toLowerCase() &&
    a.mod === b.mod &&
    a.shift === b.shift &&
    a.alt === b.alt &&
    (a.code ?? '') === (b.code ?? '')
  )
}

/**
 * Whether two bindings would compete for the same key press.
 *
 * When both bindings pin a physical key (`code`), compare physical keys so
 * punctuation variants (e.g. `?` vs `/` on `Slash` with `Shift`) are caught
 * as conflicts; otherwise fall back to case-insensitive `key` comparison.
 */
export function combosConflict(a: KeyCombo, b: KeyCombo): boolean {
  if (a.mod !== b.mod || a.shift !== b.shift || a.alt !== b.alt) return false
  if (a.code && b.code) return a.code === b.code
  return a.key.toLowerCase() === b.key.toLowerCase()
}

/** Validate a candidate key combination before assigning it to a shortcut. */
export function validateKeyCombo(c: KeyCombo): ShortcutValidationResult {
  if (!c.key) return { valid: false, reason: 'empty-key' }
  if (BARE_MODIFIER_KEYS.has(c.key)) return { valid: false, reason: 'bare-modifier' }
  if (!c.mod && !c.alt && RESERVED_UNMODIFIED_KEYS.has(c.key)) {
    return { valid: false, reason: 'reserved-key' }
  }
  return { valid: true }
}

/** Return the first other shortcut whose active binding conflicts with `keys`, or null. */
export function findShortcutConflict(id: string, keys: KeyCombo): ShortcutDefinition | null {
  init()
  for (const [otherId, def] of Object.entries(shortcuts)) {
    if (otherId === id) continue
    if (combosConflict(def.keys, keys)) return def
  }
  return null
}

/** Whether a shortcut currently differs from its factory default. */
export function isShortcutCustomized(id: string): boolean {
  init()
  const def = shortcuts[id]
  if (!def) return false
  return !comboEqual(def.keys, def.defaultKeys)
}

const hasCustomShortcuts = computed(() =>
  Object.values(shortcuts).some((def) => !comboEqual(def.keys, def.defaultKeys)),
)

/**
 * Temporarily suspend global shortcut dispatch (e.g. while recording a new key
 * binding in Settings so pressing an existing shortcut records it rather than
 * firing the action). Returns a one-shot release function.
 */
export function suspendShortcutDispatch(): () => void {
  suspendCount += 1
  suspended.value = suspendCount > 0
  let released = false
  return () => {
    if (released) return
    released = true
    suspendCount = Math.max(0, suspendCount - 1)
    suspended.value = suspendCount > 0
  }
}

function matches(e: KeyboardEvent, c: KeyCombo): boolean {
  const modPressed = isMac ? e.metaKey : e.ctrlKey
  if (c.mod && !modPressed) return false
  if (!c.mod && modPressed) return false
  if (c.shift !== e.shiftKey) return false
  if (c.alt !== e.altKey) return false
  // Physical key wins when the binding names one — see KeyCombo.code.
  if (c.code) return e.code === c.code
  return e.key.toLowerCase() === c.key.toLowerCase()
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!target || !(target instanceof HTMLElement)) return false
  const tag = target.tagName
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true
  return target.isContentEditable
}

/**
 * Dispatch a named shortcut action to its registered handlers, respecting
 * scoped `when` handlers ahead of unscoped ones. Shared by keyboard dispatch
 * and opt-in touch gesture shortcuts.
 */
export function dispatchAction(id: string): boolean {
  const all = [...handlers.get(id) ?? []]
  const scoped = all.filter(handler => handler.when?.())
  const due = scoped.length > 0 ? scoped : all.filter(handler => !handler.when)
  if (due.length === 0) return false
  for (const handler of due) handler.run()
  return true
}

function onKeydown(e: KeyboardEvent) {
  if (suspendCount > 0) return
  for (const [id, def] of Object.entries(shortcuts)) {
    if (!matches(e, def.keys)) continue
    // For non-modifier shortcuts (like "/"), skip when typing in a field.
    if (!def.keys.mod && isEditableTarget(e.target)) continue
    if (dispatchAction(id)) {
      e.preventDefault()
      return
    }
  }
}

function installListener() {
  if (listenerInstalled) return
  listenerInstalled = true
  document.addEventListener('keydown', onKeydown, { capture: true })
}

// removeListener is reserved for future teardown (e.g., when the last
// consumer unmounts). Not called in practice because the listener is
// app-lifetime.
// function removeListener() { ... }

// ---- Public API ------------------------------------------------------

/**
 * Register a handler for a named shortcut. Multiple components can
 * register for the same id; all handlers fire. A handler given `when` is
 * scoped: while `when` returns true it runs instead of the unscoped ones,
 * and otherwise it does not run. Automatically unregistered when the
 * calling component unmounts.
 */
function registerAction(id: string, handler: () => void, options: { when?: () => boolean } = {}) {
  const entry: ActionHandler = { run: handler, when: options.when }
  if (!handlers.has(id)) handlers.set(id, new Set())
  handlers.get(id)!.add(entry)

  onUnmounted(() => {
    handlers.get(id)?.delete(entry)
    if (handlers.get(id)?.size === 0) handlers.delete(id)
  })
}

/** Update the binding for a shortcut with validation and conflict handling. Persists immediately. */
function updateShortcut(
  id: string,
  keys: KeyCombo,
  options: UpdateShortcutOptions = {},
): UpdateShortcutResult {
  init()
  const target = shortcuts[id]
  if (!target) return { status: 'invalid', id, reason: 'unknown-id' }

  const validation = validateKeyCombo(keys)
  if (!validation.valid) {
    return { status: 'invalid', id, reason: validation.reason }
  }

  const normalized = normalizeCombo(keys)
  const onConflict = options.onConflict ?? 'reject'

  if (onConflict !== 'allow') {
    const conflict = findShortcutConflict(id, normalized)
    if (conflict) {
      if (onConflict === 'reject') {
        return { status: 'conflict', id, conflictWith: conflict }
      }
      const previous = normalizeCombo(target.keys)
      target.keys = normalized
      conflict.keys = previous
      persist()
      return { status: 'swapped', id, keys: normalized, swappedWith: conflict }
    }
  }

  target.keys = normalized
  persist()
  return { status: 'updated', id, keys: normalized }
}

/**
 * Reset a single shortcut to its factory default. If another shortcut was
 * rebound to this shortcut's factory default, swap bindings cleanly so no
 * duplicate binding is left behind.
 */
function resetShortcut(id: string) {
  init()
  const target = shortcuts[id]
  if (!target) return
  const defaultKeys = normalizeCombo(target.defaultKeys)
  const conflict = findShortcutConflict(id, defaultKeys)
  if (conflict) {
    const previous = normalizeCombo(target.keys)
    conflict.keys = !combosConflict(previous, defaultKeys)
      ? previous
      : normalizeCombo(conflict.defaultKeys)
  }
  target.keys = defaultKeys
  persist()
}

/** Reset all shortcuts to factory defaults. */
function resetAll() {
  init()
  resetInMemoryToDefaults()
  persist()
}

/**
 * Whether the shift modifier is already implied by the key glyph itself.
 *
 * "?" is Shift+"/" on most layouts, so the binding legitimately carries
 * `shift: true` — but rendering "⌘⇧?" tells the user to press shift twice.
 * Letters and digits are excluded because ⇧A and A are genuinely different
 * bindings and the modifier has to stay visible there.
 */
function shiftIsImpliedByGlyph(c: KeyCombo): boolean {
  return c.shift && c.key.length === 1 && !/[a-z0-9]/i.test(c.key)
}

/** Human-readable label for a KeyCombo, e.g. "⌘F", "Ctrl+B", or "⌘?". */
export function formatCombo(c: KeyCombo): string {
  const parts: string[] = []
  if (c.mod) parts.push(isMac ? '⌘' : 'Ctrl')
  if (c.shift && !shiftIsImpliedByGlyph(c)) parts.push(isMac ? '⇧' : 'Shift')
  if (c.alt) parts.push(isMac ? '⌥' : 'Alt')
  const keyDisplay = c.key.length === 1 ? c.key.toUpperCase() : c.key
  parts.push(keyDisplay)
  return isMac ? parts.join('') : parts.join('+')
}

/** Parse a KeyboardEvent into a KeyCombo (for the settings recorder). */
export function comboFromEvent(e: KeyboardEvent): KeyCombo | null {
  // Ignore bare modifier presses.
  if (BARE_MODIFIER_KEYS.has(e.key)) return null
  return {
    mod: isMac ? e.metaKey : e.ctrlKey,
    shift: e.shiftKey,
    alt: e.altKey,
    key: e.key,
    // Recorded for punctuation only. Letters and digits match reliably on the
    // character and stay layout-independent that way; pinning them to a
    // physical key would make a rebind on one layout fire a different key on
    // another.
    ...(/^[a-z0-9]$/i.test(e.key) || e.key.length > 1 ? {} : { code: e.code }),
  }
}

export function useKeyboardShortcuts() {
  init()

  onMounted(() => {
    installListener()
  })

  return {
    shortcuts: readonly(shortcuts) as Readonly<Record<string, ShortcutDefinition>>,
    hasCustomShortcuts,
    isSuspended: readonly(suspended),
    registerAction,
    dispatchAction,
    updateShortcut,
    resetShortcut,
    resetAll,
    findConflict: findShortcutConflict,
    isCustomized: isShortcutCustomized,
    suspendDispatch: suspendShortcutDispatch,
    formatCombo,
    comboFromEvent,
    validateKeyCombo,
  }
}
