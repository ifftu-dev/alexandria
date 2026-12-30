import { readonly, ref } from 'vue'
import { useLocalApi } from './useLocalApi'
import { useNetwork } from './useNetwork'
import { onProfileLocked } from './useProfiles'

/** How often a waiting download rechecks the connection. */
export const WIFI_RECHECK_MS = 15_000

// Module-level singleton: courses enrolled on mobile data whose plugin
// download waits for Wi-Fi. Held for this app session; after a restart each
// activity waits for Wi-Fi on its own (see `PluginHost`).
const waiting = ref<string[]>([])
let timer: ReturnType<typeof setInterval> | null = null
let checking = false

// One install batch per course at a time, whoever asks: the enrol button and a
// waiting download share the run, and so its progress events.
const installs = new Map<string, Promise<void>>()

function installCoursePlugins(courseId: string): Promise<void> {
  const running = installs.get(courseId)
  if (running) return running
  const run = useLocalApi().invoke<void>('install_course_plugins', { courseId })
    .finally(() => { if (installs.get(courseId) === run) installs.delete(courseId) })
  installs.set(courseId, run)
  return run
}

// The next profile has its own installed plugins, so it never joins this one's run.
onProfileLocked(() => installs.clear())

/** Start the waiting downloads if the connection is now unmetered. */
async function check(): Promise<void> {
  if (checking || waiting.value.length === 0) return
  checking = true
  try {
    if (await useNetwork().refresh()) return
    const courses = [...waiting.value]
    waiting.value = []
    stop()
    for (const courseId of courses) {
      try {
        await installCoursePlugins(courseId)
      } catch (e) {
        // The activity shows why (needs a connection, needs space) and
        // retries when it opens.
        console.warn('[useCourseDownloads] deferred download failed', courseId, e)
      }
    }
  } finally {
    checking = false
  }
}

function onOnline() {
  void check()
}

function start() {
  if (timer) return
  timer = setInterval(() => void check(), WIFI_RECHECK_MS)
  window.addEventListener('online', onOnline)
}

function stop() {
  if (timer) clearInterval(timer)
  timer = null
  window.removeEventListener('online', onOnline)
}

/**
 * Course downloads deferred at enrolment ("Enroll, download on Wi-Fi"). Each
 * starts by itself once the connection is unmetered.
 */
export function useCourseDownloads() {
  /** Download `courseId`'s plugins once on Wi-Fi. */
  function deferUntilWifi(courseId: string) {
    if (!waiting.value.includes(courseId)) waiting.value = [...waiting.value, courseId]
    start()
  }

  return { waiting: readonly(waiting), deferUntilWifi, installCoursePlugins, check }
}
