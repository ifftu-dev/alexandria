import type { RouteRecordNameGeneric } from 'vue-router'

const FULL_SCREEN_TASK = new Set(['interview-session', 'panel-session', 'interview-room', 'interview-call', 'tutoring-session'])

export const isFullScreenTaskRoute = (name: RouteRecordNameGeneric) => typeof name === 'string' && FULL_SCREEN_TASK.has(name)
