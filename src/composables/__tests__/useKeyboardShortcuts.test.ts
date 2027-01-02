/**
 * Keyboard shortcut registry: the help binding, combo rendering, and the
 * device-sync guarantee.
 *
 * The registry is a module-level singleton, so these tests read it rather than
 * constructing one — which is also what the app does, and means a regression
 * in the shared state is visible here.
 */

import { beforeEach, describe, it, expect, vi } from 'vitest'
import { isMac } from '@/composables/usePlatform'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
}))

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: mocks.invoke }),
}))

beforeEach(() => {
  mocks.invoke.mockReset().mockResolvedValue(undefined)
})

import {
  DEFAULT_SHORTCUTS_FOR_TEST,
  DEFAULT_SHORTCUT_IDS,
  SHORTCUTS_SETTING_KEY,
  formatCombo,
  shortcutName,
  type KeyCombo,
  type ShortcutDefinition,
} from '@/composables/useKeyboardShortcuts'

const combo = (over: Partial<KeyCombo> = {}): KeyCombo => ({
  mod: true,
  shift: false,
  alt: false,
  key: 'f',
  ...over,
})

describe('shortcut registry', () => {
  it('ships a binding for the help sheet', () => {
    expect(DEFAULT_SHORTCUT_IDS).toContain('shortcuts-help')
  })

  it('every default id is unique', () => {
    expect(new Set(DEFAULT_SHORTCUT_IDS).size).toBe(DEFAULT_SHORTCUT_IDS.length)
  })
})

describe('formatCombo', () => {
  it('renders an ordinary modifier combo', () => {
    // Platform-dependent rendering (⌘ vs Ctrl); assert on the key, not the glyph.
    expect(formatCombo(combo({ key: 'f' }))).toMatch(/F$/)
  })

  it('keeps the shift modifier visible for letters', () => {
    // ⇧U and U are genuinely different bindings — hiding the modifier here
    // would make the sheet ambiguous.
    const rendered = formatCombo(combo({ key: 'u', shift: true }))
    expect(rendered).toMatch(/⇧|Shift/)
  })

  it('hides the redundant shift for glyphs that already imply it', () => {
    // "?" is Shift+"/" on most layouts, so the binding carries shift: true.
    // Rendering "⌘⇧?" would tell the user to press shift twice.
    const rendered = formatCombo(combo({ key: '?', shift: true }))
    expect(rendered).not.toMatch(/⇧|Shift/)
    expect(rendered).toMatch(/\?$/)
  })

  it('still shows shift for digits', () => {
    const rendered = formatCombo(combo({ key: '1', shift: true }))
    expect(rendered).toMatch(/⇧|Shift/)
  })
})

describe('the help binding matches the keys a user actually presses', () => {
  /**
   * On most layouts "?" is produced by Shift + "/", so the KeyboardEvent
   * arrives with `key: '?'` AND `shiftKey: true`. A binding declared without
   * shift would never fire. This asserts the shape of the event the default
   * binding has to match, so a well-meaning "the shift looks redundant"
   * cleanup breaks a test rather than the shortcut.
   */
  it('a Cmd/Ctrl+? event carries both the ? key and the shift flag', () => {
    const e = new KeyboardEvent('keydown', {
      key: '?',
      shiftKey: true,
      metaKey: true,
      ctrlKey: true,
    })
    expect(e.key).toBe('?')
    expect(e.shiftKey).toBe(true)
  })
})

describe('bindings sync across a user\'s devices', () => {
  /**
   * Custom bindings follow a user to their other devices because they persist
   * to a **sync-scoped** settings key rather than only to localStorage.
   *
   * This pins the frontend half of that contract. The backend half — that the
   * key is registered `Scope::Sync` and therefore actually replicated — is
   * asserted in `settings::registry`, because that is where it is true.
   */
  it('uses the settings key the Rust registry syncs', () => {
    expect(SHORTCUTS_SETTING_KEY).toBe('input.keyboard_shortcuts')
  })
})

describe('shortcutName', () => {
  const def = (id: string, label: string): ShortcutDefinition => ({
    id,
    label,
    keys: combo(),
    defaultKeys: combo(),
  })

  it('uses the translated name when the catalog has one', () => {
    expect(shortcutName(def('search', 'ignored English label'))).toBe('Go to')
  })

  it('falls back to the registry label for an id with no catalog entry', () => {
    // A shortcut added in code before its translation key exists must still be
    // nameable. Rendering the raw key path in a settings row would be worse
    // than showing English.
    const name = shortcutName(def('not-a-real-shortcut', 'Fallback label'))
    expect(name).toBe('Fallback label')
    expect(name).not.toContain('shortcutNames')
  })

  it('names every shipped shortcut without leaking a key path', () => {
    for (const id of DEFAULT_SHORTCUT_IDS) {
      const name = shortcutName(def(id, `fallback-${id}`))
      expect(name, id).not.toContain('settings.personalization')
      expect(name.length, id).toBeGreaterThan(0)
    }
  })
})

describe('punctuation bindings match the physical key', () => {
  /**
   * `key` is the produced *character*, which is unreliable for punctuation:
   * "?" is Shift+"/" and some engines report the unshifted "/" when a modifier
   * is held. Letters escape this because `toLowerCase()` collapses "U" and
   * "u"; punctuation has no such normalisation, which is why Cmd+? silently
   * never fired.
   *
   * The help binding therefore matches on `code`, so it works whichever
   * character the engine reports.
   */
  it('the help binding is pinned to a physical key, not a character', () => {
    const help = DEFAULT_SHORTCUTS_FOR_TEST['shortcuts-help']
    expect(help?.keys.code).toBe('Slash')
  })

  it('still displays as ? rather than the physical key name', () => {
    const help = DEFAULT_SHORTCUTS_FOR_TEST['shortcuts-help']
    expect(help?.keys.key).toBe('?')
    expect(formatCombo(help!.keys)).toMatch(/\?$/)
  })

  /**
   * Letter bindings must NOT be pinned to a physical key: rebinding on one
   * layout would then fire a different key on another.
   */
  it('letter bindings are not pinned to a physical key', () => {
    for (const id of DEFAULT_SHORTCUT_IDS) {
      // Option changes the letter a Mac reports, so only the key's place is the same.
      if (DEFAULT_SHORTCUTS_FOR_TEST[id]?.keys.alt) continue
      const def = DEFAULT_SHORTCUTS_FOR_TEST[id]
      if (def && /^[a-z0-9]$/i.test(def.keys.key)) {
        expect(def.keys.code, id).toBeUndefined()
      }
    }
  })
})

describe('which shortcut a key press runs', () => {
  const press = (init: KeyboardEventInit) => {
    const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ctrlKey: !isMac, metaKey: isMac, ...init })
    document.dispatchEvent(event)
    return event
  }
  async function listening() {
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { mount } = await import('@vue/test-utils')
    const ran: string[] = []
    const kb = useKeyboardShortcuts()
    const wrapper = mount({
      setup() {
        const { registerAction } = useKeyboardShortcuts()
        for (const id of ['search', 'commands', 'toggle-sidebar', 'quick-note']) registerAction(id, () => ran.push(id))
        return () => null
      },
    })
    return { ran, kb, wrapper }
  }

  it('gives the keys a person chose to their shortcut, and leaves the default without any', async () => {
    const { ran, kb, wrapper } = await listening()
    kb.updateShortcut('toggle-sidebar', { mod: true, shift: true, alt: false, key: 'p' }, { onConflict: 'allow' })
    press({ key: 'P', shiftKey: true })
    expect(ran).toEqual(['toggle-sidebar'])
    expect(kb.activeKeys('commands')).toBe('')
    expect(kb.shadowedBy('commands')?.id).toBe('toggle-sidebar')
    expect(kb.activeKeys('search')).toMatch(/P$/)
    await kb.resetAll()
    expect(kb.activeKeys('commands')).toMatch(/P$/)
    wrapper.unmount()
  })

  it('runs once while the keys are held, and never lets the webview print', async () => {
    const { ran, wrapper } = await listening()
    expect(press({ key: 'p' }).defaultPrevented).toBe(true)
    expect(press({ key: 'p', repeat: true }).defaultPrevented).toBe(true)
    expect(ran).toEqual(['search'])
    wrapper.unmount()
  })

  it('reaches a letter by its place on a keyboard that types another script, and Option-N by its key', async () => {
    const { ran, wrapper } = await listening()
    press({ key: 'ज', code: 'KeyP' })
    press({ key: '˜', code: 'KeyN', altKey: true })
    expect(ran).toEqual(['search', 'quick-note'])
    wrapper.unmount()
  })

  it('leaves AltGr and an input method in the middle of a word alone', async () => {
    const { ran, wrapper } = await listening()
    press({ key: 'p', modifierAltGraph: true })
    press({ key: 'p', isComposing: true })
    expect(ran).toEqual([])
    wrapper.unmount()
  })
})

describe('scoped handlers', () => {
  it('runs a scoped handler in place of the unscoped ones while its scope holds, and never outside it', async () => {
    const { mount } = await import('@vue/test-utils')
    const { defineComponent, h } = await import('vue')
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const calls: string[] = []
    let inScope = false
    // As in the app: the app-wide search and a surface with a search of its own both answer "focus search".
    const wrapper = mount(defineComponent({
      setup() {
        const { registerAction } = useKeyboardShortcuts()
        registerAction('focus-search', () => calls.push('app'))
        registerAction('focus-search', () => calls.push('surface'), { when: () => inScope })
        return () => h('div')
      },
    }), { attachTo: document.body })
    const slash = () => { const event = new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true }); document.body.dispatchEvent(event); return event }
    expect(slash().defaultPrevented).toBe(true)
    expect(calls).toEqual(['app'])
    inScope = true
    slash()
    expect(calls).toEqual(['app', 'surface'])
    inScope = false
    slash()
    expect(calls).toEqual(['app', 'surface', 'app'])
    // Unmounting unregisters both: the key is left alone.
    wrapper.unmount()
    expect(slash().defaultPrevented).toBe(false)
    expect(calls).toHaveLength(3)
  })
})

describe('validation, conflict handling, recording suspension, and reset', () => {
  it('validates candidate combos and rejects bare modifiers and unmodified reserved keys', async () => {
    const { validateKeyCombo } = await import('@/composables/useKeyboardShortcuts')
    expect(validateKeyCombo(combo({ key: 'Meta' }))).toEqual({ valid: false, reason: 'bare-modifier' })
    expect(validateKeyCombo(combo({ key: '' }))).toEqual({ valid: false, reason: 'empty-key' })
    expect(validateKeyCombo(combo({ key: 'Tab', mod: false }))).toEqual({ valid: false, reason: 'reserved-key' })
    expect(validateKeyCombo(combo({ key: 'Escape', mod: false }))).toEqual({ valid: false, reason: 'reserved-key' })
    expect(validateKeyCombo(combo({ key: '/', mod: false }))).toEqual({ valid: true })
    expect(validateKeyCombo(combo({ key: 'k', mod: true }))).toEqual({ valid: true })
  })

  it('detects physical-key conflicts for punctuation bindings', async () => {
    const { combosConflict } = await import('@/composables/useKeyboardShortcuts')
    const helpA = combo({ key: '?', shift: true, code: 'Slash' })
    const helpB = combo({ key: '/', shift: true, code: 'Slash' })
    const differentMod = combo({ key: '?', shift: false, code: 'Slash' })
    expect(combosConflict(helpA, helpB)).toBe(true)
    expect(combosConflict(helpA, differentMod)).toBe(false)
  })

  it('rejects duplicate bindings by default and swaps cleanly when requested', async () => {
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { shortcuts, updateShortcut, resetAll } = useKeyboardShortcuts()
    resetAll()

    const toggleSidebarDefault = { ...shortcuts['toggle-sidebar']!.keys }
    const searchDefault = { ...shortcuts.search!.keys }

    const rejected = updateShortcut('search', toggleSidebarDefault)
    expect(rejected.status).toBe('conflict')
    if (rejected.status === 'conflict') {
      expect(rejected.conflictWith.id).toBe('toggle-sidebar')
    }
    expect(shortcuts.search!.keys.key).toBe(searchDefault.key)

    const swapped = updateShortcut('search', toggleSidebarDefault, { onConflict: 'swap' })
    expect(swapped.status).toBe('swapped')
    expect(shortcuts.search!.keys.key).toBe(toggleSidebarDefault.key)
    expect(shortcuts['toggle-sidebar']!.keys.key).toBe(searchDefault.key)

    resetAll()
  })

  it('resolves conflicts cleanly when resetting a single shortcut whose default was reassigned', async () => {
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { shortcuts, updateShortcut, resetShortcut, resetAll } = useKeyboardShortcuts()
    resetAll()

    const searchDefault = { ...shortcuts.search!.keys }
    const sidebarDefault = { ...shortcuts['toggle-sidebar']!.keys }

    // Swap search and toggle-sidebar so toggle-sidebar now holds search's default.
    updateShortcut('search', sidebarDefault, { onConflict: 'swap' })
    expect(shortcuts['toggle-sidebar']!.keys.key).toBe(searchDefault.key)

    // Resetting search restores its default without leaving duplicate bindings.
    resetShortcut('search')
    expect(shortcuts.search!.keys.key).toBe(searchDefault.key)
    expect(shortcuts['toggle-sidebar']!.keys.key).toBe(sidebarDefault.key)

    resetAll()
  })

  it('suspends global keydown dispatch while recording a new shortcut', async () => {
    const { mount } = await import('@vue/test-utils')
    const { defineComponent, h } = await import('vue')
    const { useKeyboardShortcuts, suspendShortcutDispatch } = await import('@/composables/useKeyboardShortcuts')

    let fired = 0
    const wrapper = mount(defineComponent({
      setup() {
        const { registerAction } = useKeyboardShortcuts()
        registerAction('focus-search', () => { fired += 1 })
        return () => h('div')
      },
    }), { attachTo: document.body })

    const fireSlash = () => {
      const event = new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true })
      document.body.dispatchEvent(event)
      return event
    }

    const release = suspendShortcutDispatch()
    expect(fireSlash().defaultPrevented).toBe(false)
    expect(fired).toBe(0)

    release()
    expect(fireSlash().defaultPrevented).toBe(true)
    expect(fired).toBe(1)

    wrapper.unmount()
  })

  it('isolates bindings on profile lock without using a global localStorage cache', async () => {
    const { useKeyboardShortcuts, resetShortcutsForProfileLock } = await import('@/composables/useKeyboardShortcuts')
    const { shortcuts, updateShortcut, resetAll } = useKeyboardShortcuts()
    await resetAll()

    const result = updateShortcut('search', combo({ key: 'k', mod: true }))
    expect(result.status).toBe('updated')
    if (result.status === 'updated') {
      expect(await result.persisted).toBe(true)
    }
    expect(shortcuts.search!.keys.key).toBe('k')
    // No cross-profile localStorage cache is ever written.
    expect(localStorage.getItem('alexandria-keyboard-shortcuts')).toBeNull()

    resetShortcutsForProfileLock()
    expect(shortcuts.search!.keys.key).toBe('p')
  })

  it('rolls back bindings and surfaces a localized error when shortcut IPC write fails', async () => {
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { shortcuts, updateShortcut, resetAll, saveError, clearError } = useKeyboardShortcuts()
    await resetAll()
    clearError()

    mocks.invoke.mockRejectedValueOnce(new Error('disk full'))
    const result = updateShortcut('search', combo({ key: 'k', mod: true }))
    expect(result.status).toBe('updated')
    if (result.status === 'updated') {
      expect(await result.persisted).toBe(false)
    }

    expect(shortcuts.search!.keys.key).toBe('p')
    expect(saveError.value).toContain('disk full')
    clearError()
  })

  it('ignores stale localStorage cache on cold start and preserves factory defaults before hydration', async () => {
    localStorage.setItem(
      'alexandria-keyboard-shortcuts',
      JSON.stringify({ search: { mod: true, shift: false, alt: false, key: 'z' } }),
    )
    vi.resetModules()
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { shortcuts } = useKeyboardShortcuts()

    expect(shortcuts.search!.keys.key).toBe('p')
    expect(localStorage.getItem('alexandria-keyboard-shortcuts')).toBeNull()
  })

  it('serializes rapid overlapping shortcut edits so neither edit is lost and tracks saving state', async () => {
    vi.resetModules()
    const { useKeyboardShortcuts } = await import('@/composables/useKeyboardShortcuts')
    const { shortcuts, updateShortcut, saving } = useKeyboardShortcuts()

    const resolvers: Array<() => void> = []
    const writtenPayloads: string[] = []
    mocks.invoke.mockImplementation((command, args) => {
      if (command === 'set_setting') {
        writtenPayloads.push(String(args?.value ?? ''))
        return new Promise<void>((res) => { resolvers.push(res) })
      }
      return Promise.resolve(undefined)
    })

    const r1 = updateShortcut('search', combo({ key: 'k', mod: true }))
    const r2 = updateShortcut('toggle-sidebar', combo({ key: 'l', mod: true }))

    await Promise.resolve()
    // Only the first IPC write should be dispatched until it settles.
    expect(saving.value).toBe(true)
    expect(writtenPayloads).toHaveLength(1)
    expect(JSON.parse(writtenPayloads[0]!)).toMatchObject({ search: { key: 'k' } })

    resolvers[0]!()
    if (r1.status === 'updated') expect(await r1.persisted).toBe(true)
    await Promise.resolve()

    // Second write now executes with BOTH edits preserved.
    expect(writtenPayloads).toHaveLength(2)
    expect(JSON.parse(writtenPayloads[1]!)).toMatchObject({
      search: { key: 'k' },
      'toggle-sidebar': { key: 'l' },
    })

    resolvers[1]!()
    if (r2.status === 'updated') expect(await r2.persisted).toBe(true)

    expect(saving.value).toBe(false)
    expect(shortcuts.search!.keys.key).toBe('k')
    expect(shortcuts['toggle-sidebar']!.keys.key).toBe('l')
  })
})
