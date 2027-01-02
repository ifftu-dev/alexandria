// What the palette can do. Each part of the app contributes its own commands
// while it is on screen; the palette reads them when it opens. A command's id
// is its shortcut's id when it has one, so both always show the same keys.

import { getCurrentInstance, onUnmounted } from 'vue'
import { i18n } from '@/i18n'
import type { MessageKey } from '@/i18n/keys'
import type { ThumbCourse } from '@/components/course/CourseThumb.vue'

/** One answer to a command that asks which. */
export interface CommandChoice {
  id: string
  title: string
  subtitle?: string
  cover?: ThumbCourse
  icon?: string
  run: () => unknown
}

export interface Command {
  id: string
  title: string
  /** Other words that find it. */
  words?: string
  /** The heading it is listed under. */
  group: string
  /** 24px outline path; empty draws the Goals target. */
  icon: string
  /** What choosing it does: an action, or a second step in the same box. */
  run: (() => unknown) | { placeholder: string, choices: () => CommandChoice[] }
}

/** 24px outline paths for commands that are not pages. */
export const COMMAND_ICONS = {
  resume: 'M9 5v14l11-7z',
  notebook: 'M6 4h9l4 4v12H6zM9 11h7M9 15h5',
  note: 'M12 20h9M16.5 3.5a2.1 2.1 0 013 3L7 19l-4 1 1-4z',
  plus: 'M12 5v14M5 12h14',
  theme: 'M21 12.8A9 9 0 1111.2 3a7 7 0 009.8 9.8z',
  light: 'M12 3v1m0 16v1m9-9h-1M4 12H3m15.364 6.364l-.707-.707M6.343 6.343l-.707-.707m12.728 0l-.707.707M6.343 17.657l-.707.707M16 12a4 4 0 11-8 0 4 4 0 018 0z',
  dark: 'M20.354 15.354A9 9 0 018.646 3.646 9.003 9.003 0 0012 21a9.003 9.003 0 008.354-5.646z',
  system: 'M3 4h18v12H3zM9 20h6m-3-4v4',
  motion: 'M4 7h11M4 12h16M4 17h8',
  keys: 'M3 5h18v14H3zM7 10h.1m5 0h.1m5 0h.1M9 15h6',
  sidebar: 'M3 4h18v16H3zM9 4v16',
  back: 'M15 19l-7-7 7-7',
  forward: 'M9 5l7 7-7 7',
  find: 'M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z',
  leave: 'M10 4H4v16h6M9 12h12m-5-5 5 5-5 5',
  lock: 'M6 11h12v10H6zM8 11V7a4 4 0 018 0v4',
}

type Source = () => readonly (Command | false | undefined)[]
const sources = { page: new Set<Source>(), app: new Set<Source>() }

/** Adds commands for as long as the calling component is mounted: a page's own, or the app's, which follow them. */
export function provideCommands(source: Source, from: keyof typeof sources = 'page'): void {
  sources[from].add(source)
  if (getCurrentInstance()) onUnmounted(() => sources[from].delete(source))
}

/** Every command on offer now, the current page's first. One the page also gives takes the place of the app's. */
export function listCommands(): Command[] {
  const byId = new Map<string, Command>()
  for (const command of [...sources.page, ...sources.app].flatMap(source => source())) {
    if (command && !byId.has(command.id)) byId.set(command.id, command)
  }
  return [...byId.values()]
}

/** A title in the learner's language, with the English words for it as well. */
export function named(key: MessageKey, ...also: MessageKey[]): { title: string, words: string } {
  const { t } = i18n.global
  return {
    title: t(key),
    words: [t(key, {}, { locale: 'en' }), ...also.flatMap(k => [t(k), t(k, {}, { locale: 'en' })])].join(' '),
  }
}
