import { afterEach, expect, test, vi } from 'vitest'

const notificationFeedback = vi.fn(async () => ({ status: 'ok', data: null }))
const selectionFeedback = vi.fn(async () => ({ status: 'ok', data: null }))

/** Loads the gate on `platform` with the device's haptics switch at `switchOn`. */
async function hapticsOn(platform: string, switchOn: boolean) {
  vi.resetModules()
  localStorage.clear()
  notificationFeedback.mockClear()
  selectionFeedback.mockClear()
  vi.stubGlobal('matchMedia', () => Object.assign(new EventTarget(), { matches: false }))
  const entry = {
    key: 'ui.haptics', scope: 'device', category: 'Appearance', label: 'Haptics', description: '',
    kind: 'bool', default_value: 'true', current_value: String(switchOn), is_default: switchOn,
  }
  const invoke = vi.fn(async (command: string) => (command === 'list_settings' ? [entry] : undefined))
  vi.doMock('./useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
  vi.doMock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }))
  vi.doMock('./usePlatform', () => ({ currentPlatform: platform }))
  vi.doMock('@tauri-apps/plugin-haptics', () => ({ notificationFeedback, selectionFeedback }))
  const { useSettings } = await import('./useSettings')
  await useSettings().initialize()
  const { useHaptics } = await import('./useHaptics')
  const { useMotion } = await import('./useMotion')
  return { haptics: useHaptics(), motion: useMotion(), invoke }
}

afterEach(() => {
  for (const module of ['./useLocalApi', '@tauri-apps/api/event', './usePlatform', '@tauri-apps/plugin-haptics']) vi.doUnmock(module)
  vi.unstubAllGlobals()
})

test('a completed lesson sends a success notification and a tab change a selection tick', async () => {
  const { haptics } = await hapticsOn('ios', true)
  expect(haptics.available).toBe(true)
  await haptics.lessonCompleted()
  expect(notificationFeedback).toHaveBeenCalledWith('success')
  await haptics.tabChanged()
  expect(selectionFeedback).toHaveBeenCalledTimes(1)
})

test('the switch turned off keeps the phone still', async () => {
  const { haptics } = await hapticsOn('ios', false)
  expect(haptics.enabled.value).toBe(false)
  await haptics.lessonCompleted()
  await haptics.tabChanged()
  expect(notificationFeedback).not.toHaveBeenCalled()
  expect(selectionFeedback).not.toHaveBeenCalled()
})

// Android plays the plugin's success pattern even with Touch feedback off, so
// it gets no haptics (and no switch) until that is fixed upstream.
for (const platform of ['macos', 'windows', 'linux', 'android']) test(`${platform} has no haptics and no switch, whatever the setting says`, async () => {
  const { haptics } = await hapticsOn(platform, true)
  expect(haptics.available).toBe(false)
  expect(haptics.enabled.value).toBe(false)
  await haptics.lessonCompleted()
  await haptics.tabChanged()
  expect(notificationFeedback).not.toHaveBeenCalled()
  expect(selectionFeedback).not.toHaveBeenCalled()
})

test('Reduced and Off motion do not silence haptics; only the switch does', async () => {
  const { haptics, motion } = await hapticsOn('ios', true)
  motion.setPreference('reduced')
  await haptics.lessonCompleted()
  motion.setPreference('off')
  await haptics.tabChanged()
  expect(notificationFeedback).toHaveBeenCalledWith('success')
  expect(selectionFeedback).toHaveBeenCalledTimes(1)
})

test('turning the switch off writes the device setting and silences the next event', async () => {
  const { haptics, invoke } = await hapticsOn('ios', true)
  await haptics.setEnabled(false)
  expect(invoke).toHaveBeenCalledWith('set_setting', { key: 'ui.haptics', value: 'false' })
  await haptics.tabChanged()
  expect(selectionFeedback).not.toHaveBeenCalled()
})

test('a haptics failure never reaches the caller', async () => {
  const { haptics } = await hapticsOn('ios', true)
  notificationFeedback.mockRejectedValueOnce(new Error('no haptic engine'))
  await expect(haptics.lessonCompleted()).resolves.toBeUndefined()
})
