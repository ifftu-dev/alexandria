/**
 * Centralized keyboard shortcuts with user-customizable bindings.
 *
 * Defaults:
 *   Cmd/Ctrl + P → go to a place (OmniSearch)
 *   Cmd/Ctrl + Shift + P → run a command (OmniSearch)
 *   Cmd/Ctrl + F → find on this page
 *   Cmd/Ctrl + Alt + N → quick note
 *   Cmd/Ctrl + B → toggle sidebar
 *   Cmd/Ctrl + , → settings
 *   Cmd/Ctrl + [ → navigate back
 *   Cmd/Ctrl + ] → navigate forward
 *   Cmd/Ctrl + ? → show this list
 *   /            → focus search (outside editable fields)
 *
 * Users can rebind any shortcut via the Settings → Keyboard Shortcuts
 * section. Bindings are persisted per profile in the backend settings store
 * (`input.keyboard_shortcuts`, Scope::Sync) with no cross-profile localStorage
 * cache, so defaults always hold before profile hydration and on profile lock.
 *
 * Architecture:
 *   The composable owns one global keydown listener. Components register
 *   handlers via `registerAction(id, handler)` and the listener
 *   dispatches by matching the pressed keys against the active bindings.
 *   Handlers are de-registered when the component unmounts.
 */

import { computed, getCurrentInstance, reactive, ref, onMounted, onUnmounted, readonly, watch } from 'vue'
import { i18n } from '@/i18n'
import { isMac } from '@/composables/usePlatform'
import { useSettings, type SettingEntry } from '@/composables/useSettings'
import { inputText } from '@/settings/inputGestureRegistry'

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
const LEGACY_SHORTCUTS_CACHE_KEY = 'alexandria-keyboard-shortcuts'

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
  | { status: 'updated'; id: string; keys: KeyCombo; persisted: Promise<boolean> }
  | { status: 'swapped'; id: string; keys: KeyCombo; swappedWith: ShortcutDefinition; persisted: Promise<boolean> }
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
  search: { label: 'Go to', keys: combo('p') },
  commands: { label: 'Commands', keys: combo('p', true, true) },
  find: { label: 'Find on this page', keys: combo('f') },
  // With Option held, a Mac reports the accent the key types, not the letter.
  'quick-note': { label: 'Quick note', keys: combo('n', true, false, true, 'KeyN') },
  'toggle-sidebar': { label: 'Toggle sidebar', keys: combo('b') },
  'toggle-chat': { label: 'Open or close chat', keys: combo('j') },
  settings: { label: 'Open settings', keys: combo(',') },
  'nav-back': { label: 'Navigate back', keys: combo('[') },
  'nav-forward': { label: 'Navigate forward', keys: combo(']') },
  'focus-search': { label: 'Focus search (no modifier)', keys: combo('/', false) },
  'switch-profile': { label: 'Switch user', keys: combo('u', true, true) },
  'next-workspace': { label: 'Next workspace', keys: combo('m', true, true) },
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
let profileGeneration = 0
let writeSeq = 0
let writeQueue: Promise<void> = Promise.resolve()
const inFlightWrites = new Map<number, number>()
let lastCommittedSnapshot: Record<string, KeyCombo> | null = null
const suspended = ref(false)
const saving = ref(false)
const saveError = ref<string | null>(null)

function updateSavingState() {
  saving.value = (inFlightWrites.get(profileGeneration) ?? 0) > 0
}

function beginInFlightWrite(generation: number) {
  inFlightWrites.set(generation, (inFlightWrites.get(generation) ?? 0) + 1)
  updateSavingState()
}

function endInFlightWrite(generation: number) {
  const next = (inFlightWrites.get(generation) ?? 1) - 1
  if (next <= 0) inFlightWrites.delete(generation)
  else inFlightWrites.set(generation, next)
  updateSavingState()
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err)
}

function clearLegacyCache() {
  if (typeof localStorage === 'undefined') return
  try {
    localStorage.removeItem(LEGACY_SHORTCUTS_CACHE_KEY)
  } catch {
    // Storage unavailable — ignore.
  }
}

function snapshotBindings(): Record<string, KeyCombo> {
  const snapshot: Record<string, KeyCombo> = {}
  for (const [id, def] of Object.entries(shortcuts)) {
    snapshot[id] = normalizeCombo(def.keys)
  }
  return snapshot
}

function restoreBindings(snapshot: Record<string, KeyCombo>) {
  for (const [id, keys] of Object.entries(snapshot)) {
    if (shortcuts[id]) {
      shortcuts[id].keys = normalizeCombo(keys)
    }
  }
}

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
    // Profile uses defaults — leave the reset above in place.
    lastCommittedSnapshot = snapshotBindings()
    return
  }

  try {
    const parsed: unknown = JSON.parse(found.current_value)
    applyOverridesRecord(parsed)
  } catch {
    // Corrupt remote value — leave defaults.
  }
  lastCommittedSnapshot = snapshotBindings()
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
      if (!ready.value || (inFlightWrites.get(profileGeneration) ?? 0) > 0) return
      applyFromSettingEntry(entry)
    },
    { deep: true },
  )
}

function init() {
  if (initialized) return
  initialized = true

  // Always start from factory defaults until the active profile hydrates.
  // Never read a global localStorage cache, which would leak a previous
  // profile's shortcuts across restarts or into the profile picker.
  for (const [id, def] of Object.entries(DEFAULT_SHORTCUTS)) {
    shortcuts[id] = {
      id,
      label: def.label,
      keys: { ...def.keys },
      defaultKeys: { ...def.keys },
    }
  }
  clearLegacyCache()
  lastCommittedSnapshot = snapshotBindings()

  installSettingsWatch()

  const { ready, byKey } = useSettings()
  if (ready.value) {
    applyFromSettingEntry(byKey.value.get(SETTING_KEY))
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

function persist(
  fallbackSnapshot: Record<string, KeyCombo>,
  generation: number,
  seq: number,
): Promise<boolean> {
  const payload = JSON.stringify(collectOverrides())
  const targetSnapshot = snapshotBindings()
  saveError.value = null
  beginInFlightWrite(generation)

  const run = writeQueue.then(async (): Promise<boolean> => {
    if (generation !== profileGeneration) return false
    try {
      // Per-profile settings store — propagates to the user's other devices.
      await useSettings().setSetting(SETTING_KEY, payload)
      if (generation !== profileGeneration) return false
      lastCommittedSnapshot = targetSnapshot
      return true
    } catch (err) {
      // If the profile locked or switched while this write was pending, drop
      // the failure so it never rolls back or pollutes another profile's state.
      if (generation !== profileGeneration) return false
      if (seq === writeSeq) {
        restoreBindings(lastCommittedSnapshot ?? fallbackSnapshot)
        saveError.value = inputText('settings.personalization.input.saveShortcutError', {
          msg: errorMessage(err),
        })
      }
      return false
    } finally {
      endInFlightWrite(generation)
    }
  })

  writeQueue = run.then(
    () => undefined,
    () => undefined,
  )
  return run
}

/** Clear the last shortcut persistence error, if any. */
export function clearShortcutSaveError(): void {
  saveError.value = null
}

/**
 * Reset in-memory bindings and advance the profile generation when a profile
 * locks. Also triggered automatically when `clearSettingsCache()` drops
 * `ready` from `true` to `false`, so a previous profile's bindings and any
 * in-flight writes never linger into the profile picker or another profile.
 */
export function resetShortcutsForProfileLock(): void {
  init()
  profileGeneration += 1
  updateSavingState()
  saveError.value = null
  resetInMemoryToDefaults()
  lastCommittedSnapshot = snapshotBindings()
  clearLegacyCache()
}

/** Hydrate from the per-profile settings store. Call once after profile unlock. */
export async function initShortcutsFromSettings(): Promise<void> {
  init()
  const generation = ++profileGeneration
  updateSavingState()
  saveError.value = null
  const { entries, initialize } = useSettings()
  await initialize()
  if (generation !== profileGeneration) return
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
    if (otherId === id || shadowedBy(otherId)) continue
    if (combosConflict(def.keys, keys)) return def
  }
  return null
}

/**
 * The customized shortcut that took this one's default keys, if any. The
 * choice a person made wins over a default, so this one has no keys until it
 * is given some.
 */
export function shadowedBy(id: string): ShortcutDefinition | null {
  init()
  const def = shortcuts[id]
  if (!def || isShortcutCustomized(id)) return null
  return Object.values(shortcuts).find(other =>
    other.id !== id && isShortcutCustomized(other.id) && combosConflict(other.keys, def.keys)) ?? null
}

/** The keys that run a shortcut now, as shown in hints; empty when it has none. */
export function activeKeys(id: string): string {
  init()
  const def = shortcuts[id]
  return def && !shadowedBy(id) ? formatCombo(def.keys) : ''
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
  if (e.key.toLowerCase() === c.key.toLowerCase()) return true
  // A layout that types no Latin letter on this key (Hindi, Urdu, Bengali…)
  // still reaches the shortcut by the key's place.
  return /^[a-z]$/i.test(c.key) && e.key.charCodeAt(0) > 0x24f && e.code === `Key${c.key.toUpperCase()}`
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!target || !(target instanceof HTMLElement)) return false
  const tag = target.tagName
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true
  return target.isContentEditable
}

/** Whether anything on screen answers this action now. */
export function canDispatch(id: string): boolean {
  return [...handlers.get(id) ?? []].some(handler => !handler.when || handler.when())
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
  // AltGr types a character (and reports Ctrl+Alt on Windows); while an input
  // method composes, every key is its own.
  if (suspendCount > 0 || e.isComposing || e.getModifierState('AltGraph')) return
  for (const [id, def] of Object.entries(shortcuts)) {
    if (!matches(e, def.keys) || shadowedBy(id)) continue
    // For non-modifier shortcuts (like "/"), skip when typing in a field.
    if (!def.keys.mod && isEditableTarget(e.target)) continue
    if (!canDispatch(id)) continue
    // Holding the keys runs it once, and never lets the webview act on the rest.
    e.preventDefault()
    if (!e.repeat) dispatchAction(id)
    return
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

  if (getCurrentInstance()) {
    onUnmounted(() => {
      handlers.get(id)?.delete(entry)
      if (handlers.get(id)?.size === 0) handlers.delete(id)
    })
  }
}

/** Update the binding for a shortcut with validation and conflict handling. Persists immediately and rolls back on IPC failure. */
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
      const snapshot = snapshotBindings()
      const generation = profileGeneration
      const seq = ++writeSeq
      const previous = normalizeCombo(target.keys)
      target.keys = normalized
      conflict.keys = previous
      const persisted = persist(snapshot, generation, seq)
      return { status: 'swapped', id, keys: normalized, swappedWith: conflict, persisted }
    }
  }

  const snapshot = snapshotBindings()
  const generation = profileGeneration
  const seq = ++writeSeq
  target.keys = normalized
  const persisted = persist(snapshot, generation, seq)
  return { status: 'updated', id, keys: normalized, persisted }
}

/**
 * Reset a single shortcut to its factory default. If another shortcut was
 * rebound to this shortcut's factory default, swap bindings cleanly so no
 * duplicate binding is left behind.
 */
function resetShortcut(id: string): Promise<boolean> {
  init()
  const target = shortcuts[id]
  if (!target) return Promise.resolve(false)
  const snapshot = snapshotBindings()
  const generation = profileGeneration
  const seq = ++writeSeq
  const defaultKeys = normalizeCombo(target.defaultKeys)
  const conflict = findShortcutConflict(id, defaultKeys)
  if (conflict) {
    const previous = normalizeCombo(target.keys)
    conflict.keys = !combosConflict(previous, defaultKeys)
      ? previous
      : normalizeCombo(conflict.defaultKeys)
  }
  target.keys = defaultKeys
  return persist(snapshot, generation, seq)
}

/** Reset all shortcuts to factory defaults. */
function resetAll(): Promise<boolean> {
  init()
  const snapshot = snapshotBindings()
  const generation = profileGeneration
  const seq = ++writeSeq
  resetInMemoryToDefaults()
  return persist(snapshot, generation, seq)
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

  if (getCurrentInstance()) {
    onMounted(() => {
      installListener()
    })
  }

  return {
    shortcuts: readonly(shortcuts) as Readonly<Record<string, ShortcutDefinition>>,
    hasCustomShortcuts,
    activeKeys,
    shadowedBy,
    isSuspended: readonly(suspended),
    saving: readonly(saving),
    saveError: readonly(saveError),
    clearError: clearShortcutSaveError,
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
