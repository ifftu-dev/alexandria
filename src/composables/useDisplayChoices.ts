// Three synced display preferences, read like `useSkillGraphView`: each is a
// two-way ref that reads the default whenever its setting is missing or holds
// anything unknown. The backend holds each key to its listed values.
//
// - `ui.home_card_layout`: phone Home cards side by side in a row (default)
//   or stacked full width. Desktop keeps its grid.
// - `ui.cover_progress_color`: the progress bar on a cover in cover gold
//   (default) or the app accent.
// - `ui.chat_entry`: where chat opens from on a phone: a raised centre tab
//   (default; learner tab bar only, other roles get the floating button),
//   inside search, a floating button, or hidden (which also hides the desktop
//   chat button, but never the lesson player's own).

import { computed, type ComputedRef, type WritableComputedRef } from 'vue'

import { useSetting } from './useSettings'

export const HOME_CARD_LAYOUTS = ['row', 'stacked'] as const
export type HomeCardLayout = typeof HOME_CARD_LAYOUTS[number]

export const COVER_PROGRESS_COLORS = ['gold', 'accent'] as const
export type CoverProgressColor = typeof COVER_PROGRESS_COLORS[number]

export const CHAT_ENTRIES = ['tab', 'search', 'floating', 'hidden'] as const
export type ChatEntry = typeof CHAT_ENTRIES[number]

function choice<T extends string>(key: string, values: readonly T[], fallback: T): WritableComputedRef<T> {
  const setting = useSetting<unknown>(key)
  const known = (value: unknown): value is T => values.some((v) => v === value)
  return computed<T>({
    get: () => (known(setting.ref.value) ? setting.ref.value : fallback),
    set: (value) => {
      void setting.set(value)
    },
  })
}

export function useHomeCardLayout(): WritableComputedRef<HomeCardLayout> {
  return choice('ui.home_card_layout', HOME_CARD_LAYOUTS, 'row')
}

export function useCoverProgressColor(): WritableComputedRef<CoverProgressColor> {
  return choice('ui.cover_progress_color', COVER_PROGRESS_COLORS, 'gold')
}

export function useChatEntry(): WritableComputedRef<ChatEntry> {
  return choice('ui.chat_entry', CHAT_ENTRIES, 'tab')
}

/** The raised Ask tab takes one of the tab bar's five places. */
export function useAskTab(): ComputedRef<boolean> {
  const entry = useChatEntry()
  return computed(() => entry.value === 'tab')
}
