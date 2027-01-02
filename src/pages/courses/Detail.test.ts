import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import Detail from './Detail.vue'
import type { Course } from '@/types'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn(), staffCourses: { value: [] as unknown[] } }))
vi.mock('@/composables/useSkillAtlas', () => ({ useSkillAtlas: () => ({
  ensureLoaded: vi.fn(),
  model: { value: { nodes: [
    { skill: { id: 'skill-http', name: 'HTTP Lifecycle', bloom_level: 'understand' }, status: 'earned', earnedBloom: { rank: 1, name: 'understand' } },
    { skill: { id: 'skill-sql', name: 'Parameterized SQL', bloom_level: 'apply' }, status: 'ready' },
  ] } },
}) }))
vi.mock('vue-router', () => ({ useRoute: () => ({ params: { id: 'course-1' } }), useRouter: () => ({ push: mocks.push }) }))
vi.mock('vue-i18n', async original => ({ ...await original<typeof import('vue-i18n')>(), useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({ stakeAddress: { value: 'author' } }), onProfileLocked: vi.fn() }))
vi.mock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({ staffCourses: mocks.staffCourses }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))
vi.mock('@/components/course/EnrollPluginDialog.vue', async () => {
  const { defineComponent, h } = await import('vue')
  return { default: defineComponent({
    name: 'EnrollPluginDialog',
    props: ['open', 'plugins', 'installing', 'progress', 'error', 'metered'],
    emits: ['continue', 'defer', 'cancel'],
    setup: () => () => h('div'),
  }) }
})

let course: Course
const mounted: ReturnType<typeof mount>[] = []
const render = () => {
  const wrapper = mount(Detail, { global: { mocks: { $t: (key: string) => key } } })
  mounted.push(wrapper)
  return wrapper
}
beforeEach(() => {
  course = { id: 'course-1', title: 'Draft', description: null, author_address: 'author', author_name: null,
    content_cid: null, thumbnail_cid: null, thumbnail_svg: null, tags: null, skill_ids: null,
    version: 1, status: 'draft', published_at: null, on_chain_tx: null, created_at: '', updated_at: '', kind: 'course' }
  mocks.invoke.mockReset().mockImplementation(async (command: string) => {
    switch (command) {
      case 'get_course': return { ...course }
      case 'list_chapters': case 'list_enrollments': case 'course_required_plugins': return []
      case 'prepare_local_course': course.content_cid = 'a'.repeat(64); return {}
      case 'enroll': return { id: 'enrollment', course_id: course.id, status: 'active' }
      default: throw new Error(`Unexpected command: ${command}`)
    }
  })
})
afterEach(() => { mounted.splice(0).forEach(w => w.unmount()); vi.clearAllMocks() })

describe('course enrollment', () => {
  describe('with plugins', () => {
    const plugin = (id: string, size_bytes: number, installed = false, available = true) =>
      ({ plugin_id: id, min_version: '1.0.0', name: id, icon_path: null, scope: 'course', available, installed, size_bytes })
    const dialog = (w: ReturnType<typeof render>) => w.getComponent({ name: 'EnrollPluginDialog' })
    const calls = () => mocks.invoke.mock.calls.map(c => c[0])
    const enrollButton = (w: ReturnType<typeof render>) => w.findAll('button').find(b => b.text() === 'courses.detail.enroll')!
    let plugins: ReturnType<typeof plugin>[]
    let install: () => Promise<void>

    beforeEach(() => {
      course.status = 'published'; course.content_cid = 'b'.repeat(64)
      install = async () => {}
      const handler = mocks.invoke.getMockImplementation()!
      mocks.invoke.mockImplementation(async (command: string) => {
        if (command === 'course_required_plugins') return plugins
        if (command === 'network_is_metered') return false
        if (command === 'install_course_plugins') return install()
        if (command === 'get_progress') return []
        return handler(command)
      })
    })

    it('sets plugins up and enrolls without a dialog when nothing downloads', async () => {
      plugins = [plugin('chart', 0), plugin('mcq', 0, true)]
      let finish!: () => void
      install = () => new Promise(resolve => { finish = resolve })
      const wrapper = render(); await flushPromises()
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      expect(dialog(wrapper).props('open')).toBe(false)
      expect(enrollButton(wrapper).attributes('aria-busy')).toBe('true')
      expect(calls()).not.toContain('enroll')
      finish(); await flushPromises()
      expect(calls().indexOf('install_course_plugins')).toBeLessThan(calls().indexOf('enroll'))
      expect(dialog(wrapper).props('open')).toBe(false)
      expect(wrapper.text()).toContain('courses.detail.continueLearning')
    })

    it('opens the dialog with the error when setup fails, and retries from there', async () => {
      plugins = [plugin('chart', 0)]
      install = async () => { throw new Error('disk is read-only') }
      const wrapper = render(); await flushPromises()
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      expect(dialog(wrapper).props('open')).toBe(true)
      expect(dialog(wrapper).props('error')).toContain('disk is read-only')
      expect(calls()).not.toContain('enroll')
      expect(enrollButton(wrapper).attributes('disabled')).toBeUndefined()

      install = async () => {}
      dialog(wrapper).vm.$emit('continue'); await flushPromises()
      expect(calls()).toContain('enroll')
      expect(dialog(wrapper).props('open')).toBe(false)
    })

    it('still asks when nothing downloads but a plugin is unavailable', async () => {
      plugins = [plugin('chart', 0), plugin('gone', 0, false, false)]
      const wrapper = render(); await flushPromises()
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      expect(dialog(wrapper).props('open')).toBe(true)
      expect(calls()).not.toContain('install_course_plugins')
      expect(calls()).not.toContain('enroll')
    })

    it('asks first when something downloads', async () => {
      plugins = [plugin('workout', 7_300_000), plugin('chart', 0)]
      const wrapper = render(); await flushPromises()
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      expect(dialog(wrapper).props('open')).toBe(true)
      expect(calls()).not.toContain('install_course_plugins')
      expect(calls()).not.toContain('enroll')
    })

    it('enrolls directly when everything is installed', async () => {
      plugins = [plugin('mcq', 0, true)]
      const wrapper = render(); await flushPromises()
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      expect(calls()).toContain('enroll')
      expect(calls()).not.toContain('install_course_plugins')
    })

    it('shows a plugin as installed when it arrived after the page opened', async () => {
      plugins = [plugin('mcq', 10)]
      const wrapper = render(); await flushPromises()
      expect(wrapper.text()).not.toContain('courses.detail.pluginInstalled')
      plugins = [plugin('mcq', 10, true)]
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      expect(wrapper.text()).toContain('courses.detail.pluginInstalled')
    })

    it('starts a retry from the plugins still missing', async () => {
      plugins = [plugin('workout', 7_300_000), plugin('chart', 0)]
      const { listen } = await import('@tauri-apps/api/event')
      let report!: (e: { payload: unknown }) => void
      vi.mocked(listen).mockImplementation(async (_name, handler) => { report = handler as never; return () => {} })
      install = async () => {
        report({ payload: { course_id: course.id, plugin_id: 'workout', step: 'done', index: 1, total: 2 } })
        plugins = [plugin('chart', 0), plugin('workout', 0, true)]
        throw new Error('disk is read-only')
      }
      const wrapper = render(); await flushPromises()
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      dialog(wrapper).vm.$emit('continue'); await flushPromises()
      expect(dialog(wrapper).props('plugins')).toEqual(plugins)

      let end = () => {}
      install = () => new Promise(resolve => { end = resolve })
      dialog(wrapper).vm.$emit('continue'); await flushPromises()
      expect(dialog(wrapper).props('progress')).toEqual({})
      end(); await flushPromises()
    })

    it('follows its own batch while another course installs a plugin they share', async () => {
      plugins = [plugin('workout', 7_300_000), plugin('chart', 0)]
      const { listen } = await import('@tauri-apps/api/event')
      let send!: (e: { payload: unknown }) => void
      vi.mocked(listen).mockImplementation(async (_name, handler) => { send = handler as never; return () => {} })
      const report = (course_id: string, plugin_id: string, step: string, index: number, total: number) =>
        send({ payload: { course_id, plugin_id, step, index, total } })
      let end = () => {}
      install = () => new Promise(resolve => { end = resolve })
      const wrapper = render(); await flushPromises()
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      dialog(wrapper).vm.$emit('continue'); await flushPromises()

      report('course-2', 'chart', 'installing', 1, 1)
      report(course.id, 'workout', 'installing', 1, 2)
      report('course-2', 'chart', 'done', 1, 1)
      report('course-2', 'other', 'done', 3, 9)
      await flushPromises()
      expect(dialog(wrapper).props('progress')).toEqual({ workout: { step: 'installing', index: 1, total: 2 } })
      report(course.id, 'workout', 'done', 1, 2)
      report(course.id, 'chart', 'installing', 2, 2)
      report('course-2', 'chart', 'failed', 1, 1)
      await flushPromises()
      expect(dialog(wrapper).props('progress')).toEqual({
        workout: { step: 'done', index: 1, total: 2 }, chart: { step: 'installing', index: 2, total: 2 },
      })
      end(); await flushPromises()
    })

    it('shows a plugin the app does not have, and asks before enrolling without it', async () => {
      plugins = [plugin('gone', 0, false, false), plugin('mcq', 0, true)]
      const wrapper = render(); await flushPromises()
      expect(wrapper.text()).toContain('courses.enrollPlugins.status.unavailable')
      expect(wrapper.text()).not.toContain('courses.enrollPlugins.status.noDownload')
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      expect(dialog(wrapper).props('open')).toBe(true)
      expect(calls()).not.toContain('enroll')
      dialog(wrapper).vm.$emit('continue'); await flushPromises()
      expect(calls()).toContain('enroll')
    })

    it('updates the plugin list on the page after setup, also when it stops halfway', async () => {
      plugins = [plugin('workout', 7_300_000), plugin('chart', 0)]
      install = async () => {
        plugins = [plugin('chart', 0), plugin('workout', 0, true)]
        throw new Error('disk is read-only')
      }
      const wrapper = render(); await flushPromises()
      const count = (key: string) => wrapper.text().split(key).length - 1
      expect(count('courses.detail.pluginInstalled')).toBe(0)
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      dialog(wrapper).vm.$emit('continue'); await flushPromises()
      expect(count('courses.detail.pluginInstalled')).toBe(1)

      install = async () => { plugins = plugins.map(p => ({ ...p, installed: true })) }
      dialog(wrapper).vm.$emit('continue'); await flushPromises()
      expect(count('courses.detail.pluginInstalled')).toBe(2)
      expect(wrapper.text()).not.toContain('courses.enrollPlugins.status.noDownload')
    })

    it.each(['before', 'after'])('stops listening exactly once when the page closes %s the listener starts', async (when) => {
      plugins = [plugin('workout', 7_300_000)]
      const { listen } = await import('@tauri-apps/api/event')
      const unlisten = vi.fn()
      let listening!: (stop: () => void) => void
      vi.mocked(listen).mockImplementation(() => new Promise(resolve => { listening = resolve }))
      let finish!: () => void
      install = () => new Promise(resolve => { finish = resolve })
      const wrapper = render(); await flushPromises()
      await enrollButton(wrapper).trigger('click'); await flushPromises()
      dialog(wrapper).vm.$emit('continue'); await flushPromises()
      if (when === 'before') wrapper.unmount()
      listening(unlisten); await flushPromises()
      if (when === 'after') wrapper.unmount()
      finish(); await flushPromises()
      expect(unlisten).toHaveBeenCalledTimes(1)
    })

    it('does not say a plugin downloads when it needs no download', async () => {
      plugins = [plugin('chart', 0)]
      const wrapper = render(); await flushPromises()
      expect(wrapper.text()).toContain('courses.enrollPlugins.status.noDownload')
      expect(wrapper.text()).not.toContain('courses.detail.pluginDownloadNeeded')
    })
  })
  it('prepares an owned draft before enrolling and offers Continue learning', async () => {
    const wrapper = render(); await flushPromises()
    const button = wrapper.findAll('button').find(b => b.text().includes('prepareAndEnroll'))!
    await button.trigger('click'); await flushPromises()
    const commands = mocks.invoke.mock.calls.map(c => c[0])
    expect(commands.indexOf('prepare_local_course')).toBeLessThan(commands.indexOf('enroll'))
    expect(mocks.invoke).toHaveBeenCalledWith('prepare_local_course', { courseId: course.id })
    expect(wrapper.text()).toContain('courses.detail.continueLearning')
    expect(mocks.invoke).not.toHaveBeenCalledWith('publish_course', expect.anything())
  })
  it('shows preparation errors instead of silently failing', async () => {
    const handler = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'prepare_local_course') throw new Error('Signing failed')
      return handler(command)
    })
    const wrapper = render(); await flushPromises()
    await wrapper.findAll('button').find(b => b.text().includes('prepareAndEnroll'))!.trigger('click')
    await flushPromises()
    expect(wrapper.get('[role=alert]').text()).toContain('Signing failed')
    expect(mocks.invoke.mock.calls.some(c => c[0] === 'enroll')).toBe(false)
  })
  it('does not prepare another author’s unpublished draft', async () => {
    course.author_address = 'someone-else'
    const wrapper = render(); await flushPromises()
    const button = wrapper.findAll('button').find(b => b.text() === 'courses.detail.enroll')!
    expect(button.attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain('courses.detail.awaitingPublication')
    expect(mocks.invoke.mock.calls.some(c => c[0] === 'prepare_local_course')).toBe(false)
  })
  it('does not bypass a failed plugin pre-flight', async () => {
    course.status = 'published'; course.content_cid = 'b'.repeat(64)
    const handler = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'course_required_plugins') throw new Error('Plugin lookup failed')
      return handler(command)
    })
    const wrapper = render(); await flushPromises()
    await wrapper.findAll('button').find(b => b.text() === 'courses.detail.enroll')!.trigger('click')
    await flushPromises()
    expect(wrapper.get('[role=alert]').text()).toContain('Plugin lookup failed')
    expect(mocks.invoke.mock.calls.some(c => c[0] === 'enroll')).toBe(false)
  })
})

describe('finished courses', () => {
  const finished = (status: string) => {
    course.status = 'published'; course.content_cid = 'b'.repeat(64)
    const handler = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      switch (command) {
        case 'list_enrollments': return [
          { id: 'old', course_id: course.id, status },
          { id: 'other', course_id: 'course-2', status: 'active' },
        ]
        case 'course_required_plugins': return [{ plugin_id: 'p', min_version: '1.0.0', name: 'Chart Maker', available: true, installed: true, size_bytes: 0 }]
        case 'restart_course': return { id: args?.enrollmentId, course_id: course.id, status: 'active' }
        case 'leave_course': return { id: args?.enrollmentId, course_id: course.id, status: 'dropped' }
        default: return handler(command)
      }
    })
  }

  it('restarts a completed course instead of enrolling again', async () => {
    finished('completed')
    const wrapper = render(); await flushPromises()
    expect(wrapper.get('[data-testid="enrollment-status"]').text()).toBe('courses.leave.statusCompleted')
    await wrapper.get('[data-testid="restart-course"]').trigger('click'); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('restart_course', { enrollmentId: 'old' })
    expect(mocks.invoke.mock.calls.some(c => c[0] === 'enroll')).toBe(false)
    expect(wrapper.text()).toContain('courses.detail.continueLearning')
  })

  it('leaves a completed course after confirming, and a left course offers only a restart', async () => {
    finished('completed')
    const wrapper = render(); await flushPromises()
    await wrapper.get('[data-testid="leave-course"]').trigger('click'); await flushPromises()
    expect(document.body.textContent).toContain('Chart Maker')
    ;(document.body.querySelector('[data-testid="leave-course-confirm"]') as HTMLElement).click()
    await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('leave_course', { enrollmentId: 'old' })
    expect(wrapper.get('[data-testid="enrollment-status"]').text()).toBe('courses.leave.statusLeft')
    expect(wrapper.find('[data-testid="leave-course"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="restart-course"]').exists()).toBe(true)
  })
})

describe('editing', () => {
  const edit = (w: ReturnType<typeof render>) => w.findAll('button').some(b => b.text() === 'courses.detail.editCourse')

  it('offers Edit Course to the author only', async () => {
    const mine = render(); await flushPromises()
    expect(edit(mine)).toBe(true)
    course.author_address = 'someone-else'
    const theirs = render(); await flushPromises()
    expect(edit(theirs)).toBe(false)
  })

  it('offers it to a teacher the author lets edit the course', async () => {
    course.author_address = 'someone-else'
    mocks.staffCourses.value = [{ course_id: 'course-1', capabilities: { can_edit_course: true } }]
    const wrapper = render(); await flushPromises()
    expect(edit(wrapper)).toBe(true)
    mocks.staffCourses.value = []
  })
})

describe('course overview', () => {
  it('filters lessons by element type and jumps directly to a lesson when actively enrolled', async () => {
    course.status = 'published'
    course.content_cid = 'c'.repeat(64)
    const handler = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (command: string) => {
      switch (command) {
        case 'list_chapters':
          return [{ id: 'ch-1', course_id: course.id, title: 'Video lessons', description: null, position: 0 }]
        case 'list_elements':
          return [
            { id: 'el-1', chapter_id: 'ch-1', title: 'Request & response', element_type: 'video', content_cid: null, content_inline: null, position: 0, duration_seconds: 135 },
            { id: 'el-2', chapter_id: 'ch-1', title: 'Request transcript', element_type: 'text', content_cid: null, content_inline: null, position: 1, duration_seconds: 120 },
          ]
        case 'list_enrollments':
          return [{ id: 'enr-1', course_id: course.id, status: 'active' }]
        case 'get_progress':
          return [{ id: 'p-1', enrollment_id: 'enr-1', element_id: 'el-1', status: 'completed', score: null, time_spent: 135, completed_at: '2026-12-08T00:00:00Z', updated_at: '2026-12-08T00:00:00Z' }]
        default:
          return handler(command)
      }
    })

    const wrapper = render()
    await flushPromises()

    expect(wrapper.text()).toContain('50%')
    expect(wrapper.text()).toContain('Request & response')
    expect(wrapper.text()).toContain('Request transcript')
    expect(wrapper.text()).toContain('2:15')

    const videoFilter = wrapper.findAll('button.cd-filter-pill').find(b => b.text().includes('courses.detail.elementTypes.video'))!
    await videoFilter.trigger('click')
    expect(wrapper.text()).toContain('Request & response')
    expect(wrapper.text()).not.toContain('Request transcript')

    const lessonButton = wrapper.findAll('button.cd-lesson-row').find(b => b.text().includes('Request & response'))!
    await lessonButton.trigger('click')
    expect(mocks.push).toHaveBeenCalledWith({ path: `/learn/${course.id}`, query: { element: 'el-1' } })
  })

  it('resolves linked skills with earned/ready states, never names the author by address, and lists required tools', async () => {
    course.status = 'published'
    course.content_cid = 'd'.repeat(64)
    course.author_address = 'stake_test1uzfnxnht5zu45z17z5vnyfxkf6l0ws6nyc4n33td8g7xumqutuvsr'
    course.skill_ids = ['skill-http', 'skill-sql']
    const handler = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (command: string) => {
      switch (command) {
        case 'course_required_plugins':
          return [{ plugin_id: 'p-1', min_version: '1.0.0', name: 'SQL Sandbox', available: true, installed: true, size_bytes: 0 }]
        default:
          return handler(command)
      }
    })

    const wrapper = render()
    await flushPromises()

    expect(wrapper.text()).toContain('HTTP Lifecycle')
    expect(wrapper.text()).toContain('Parameterized SQL')
    // Each linked skill shows its Bloom steps: HTTP earned at Understand, SQL not yet earned with Apply as its aim.
    const [http, sql] = wrapper.findAll('button.cd-skill-row').map(row => row.find('[data-bloom-steps]'))
    expect(http!.findAll('i.on')).toHaveLength(2)
    expect(http!.find('i.current').exists()).toBe(true)
    expect(http!.text()).toContain('common.bloom.understand')
    expect(sql!.findAll('i.on')).toHaveLength(0)
    expect(sql!.findAll('i').findIndex(step => step.classes('aim'))).toBe(2)
    expect(sql!.text()).toContain('skills.bloomSteps.notEarned')
    expect(wrapper.text()).toContain('SQL Sandbox')
    expect(wrapper.text()).not.toContain('stake_test1u…utuvsr')
    expect(wrapper.text()).toContain('common.byline.fallback.instructor')

    const skillButton = wrapper.findAll('button.cd-skill-row').find(b => b.text().includes('HTTP Lifecycle'))!
    await skillButton.trigger('click')
    expect(mocks.push).toHaveBeenCalledWith('/skills/skill-http')
  })

  it('clamps long course descriptions behind a Show more / Show less toggle', async () => {
    course.description = 'A'.repeat(180)
    const wrapper = render()
    await flushPromises()

    const desc = wrapper.findAll('p').find(p => p.text() === course.description)!
    expect(desc.classes()).toContain('line-clamp-3')

    const toggle = wrapper.findAll('button').find(b => b.text() === 'courses.detail.showMore')!
    expect(toggle.exists()).toBe(true)

    await toggle.trigger('click')
    expect(desc.classes()).not.toContain('line-clamp-3')
    expect(toggle.text()).toBe('courses.detail.showLess')

    await toggle.trigger('click')
    expect(desc.classes()).toContain('line-clamp-3')
    expect(toggle.text()).toBe('courses.detail.showMore')
  })

  it('omits the Show more toggle when the course description is short', async () => {
    course.description = 'Short summary.'
    const wrapper = render()
    await flushPromises()

    expect(wrapper.findAll('button').some(b => b.text() === 'courses.detail.showMore')).toBe(false)
    const desc = wrapper.findAll('p').find(p => p.text() === 'Short summary.')!
    expect(desc.classes()).not.toContain('line-clamp-3')
  })
})

