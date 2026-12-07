import type { RouteRecordNameGeneric } from 'vue-router'

/**
 * How the app shell (`AppLayout`) lays out each route. Keyed on route names
 * from `src/router/index.ts`.
 */

/**
 * Routes that own their internal layout: the shell gives them its full
 * content area with no page padding and no shell scrolling.
 */
const IMMERSIVE = new Set<string>(['learn', 'settings', 'classroom', 'tutoring-session', 'interview-call', 'interview-room', 'interview-session', 'panel-session'])

/**
 * Full-screen tasks: the lesson player and every call. At phone width (where
 * the tab bar shows) they render without the app top bar and the tab bar.
 * The shell keeps the top and side safe-area insets; the route clears the
 * bottom inset itself. Desktop and tablet widths are unchanged.
 */
const FULL_SCREEN_TASK = new Set<string>(['learn', 'interview-room', 'tutoring-session', 'interview-call', 'interview-session', 'panel-session'])

export const isImmersiveRoute = (name: RouteRecordNameGeneric) => typeof name === 'string' && IMMERSIVE.has(name)

export const isFullScreenTaskRoute = (name: RouteRecordNameGeneric) => typeof name === 'string' && FULL_SCREEN_TASK.has(name)
