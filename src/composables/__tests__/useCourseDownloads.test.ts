import { afterEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: vi.fn() }))

import { WIFI_RECHECK_MS, useCourseDownloads } from '@/composables/useCourseDownloads'

describe('useCourseDownloads', () => {
  afterEach(() => {
    vi.useRealTimers()
    invoke.mockReset()
  })

  it('holds a deferred course download until the connection is unmetered', async () => {
    vi.useFakeTimers()
    let metered = true
    invoke.mockImplementation(async (command: string) => {
      if (command === 'network_is_metered') return metered
      return undefined
    })
    const { waiting, deferUntilWifi } = useCourseDownloads()
    deferUntilWifi('course-1')
    deferUntilWifi('course-1')
    expect(waiting.value).toEqual(['course-1'])

    await vi.advanceTimersByTimeAsync(WIFI_RECHECK_MS)
    expect(invoke).not.toHaveBeenCalledWith('install_course_plugins', expect.anything())
    expect(waiting.value).toEqual(['course-1'])

    metered = false
    await vi.advanceTimersByTimeAsync(WIFI_RECHECK_MS)
    expect(invoke).toHaveBeenCalledWith('install_course_plugins', { courseId: 'course-1' })
    expect(waiting.value).toEqual([])

    invoke.mockClear()
    await vi.advanceTimersByTimeAsync(WIFI_RECHECK_MS * 2)
    expect(invoke).not.toHaveBeenCalled()
  })

  it('checks again as soon as the device comes back online', async () => {
    invoke.mockImplementation(async (command: string) =>
      command === 'network_is_metered' ? false : undefined,
    )
    const { waiting, deferUntilWifi } = useCourseDownloads()
    deferUntilWifi('course-2')
    window.dispatchEvent(new Event('online'))
    await vi.waitFor(() =>
      expect(invoke).toHaveBeenCalledWith('install_course_plugins', { courseId: 'course-2' }),
    )
    expect(waiting.value).toEqual([])
  })

  it('runs one install per course at a time, and a new one after it ends', async () => {
    let finish = () => {}
    invoke.mockImplementation(() => new Promise<void>(resolve => { finish = resolve }))
    const { installCoursePlugins } = useCourseDownloads()
    const first = installCoursePlugins('course-3')
    const second = installCoursePlugins('course-3')
    expect(invoke).toHaveBeenCalledTimes(1)
    finish()
    await Promise.all([first, second])
    void installCoursePlugins('course-3')
    expect(invoke).toHaveBeenCalledTimes(2)
    finish()
  })
})
