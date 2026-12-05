import { createApp, h } from 'vue'
import { createMemoryHistory, createRouter, RouterView } from 'vue-router'
import { i18n, setActiveLocale } from '@/i18n'
import { loadLocaleMessages } from '@/i18n/loadLocale'
import { directionOf, isAppLocale } from '@/locales/meta'
import '@/assets/css/main.css'
import type { AppNotification, GoalTemplate, P2PStatus, PackageDescription, PersonhoodLabStatus } from '@/types'

const templates: GoalTemplate[] = [{
  id: 'audit-software-engineer',
  kind: 'job_role',
  key: 'software-engineer',
  label: 'Software engineer',
  skill_ids: ['test-skill'],
  ratified: true,
}]
const offlineNetwork: P2PStatus = {
  is_running: false, peer_id: null, listening_addresses: [], connected_peers: 0,
  subscribed_topics: [], nat_status: 'unknown', relay_addresses: [],
}
const disabledLab: PersonhoodLabStatus = {
  enabled: false, phase: 'idle', key_status: 'missing', downloaded_bytes: 0,
  total_bytes: 0, elapsed_ms: 0, error: null, result: null,
}

Object.defineProperty(window, '__TAURI_INTERNALS__', {
  configurable: true,
  value: {
    transformCallback: () => 1,
    invoke: async (command: string) => {
      if (command === 'list_goal_templates') return templates
      if (command === 'list_profiles') return new URLSearchParams(location.search).get('existing') === '1' ? [{ id: 'motion-test', display_name: 'Test learner', avatar: { kind: 'emoji', value: '🌱' }, color: '#6366f1', last_unlocked_at: null }] : []
      if (command === 'personhood_lab_status') return disabledLab
      if (command === 'plugin:event|listen') return 1
      if (command === 'plugin:biometry|status') return { isAvailable: false }
      if (['list_courses', 'list_enrollments', 'list_settings', 'get_reputation'].includes(command)) return []
      if (['get_my_skill_graph', 'get_local_did', 'check_my_username_conflict'].includes(command)) return null
      if (command === 'hydrate_catalog_courses') return 0
      if (command === 'p2p_status') return offlineNetwork
      // The progress specimens' plugin host: it loads, then waits for a plugin
      // that never handshakes, so its loading dots stay up.
      if (command === 'plugin_ensure_installed') return true
      if (command === 'plugin_resolve') return { plugin_cid: 'specimen-cid', plugin_id: 'did:key:specimen#specimen', name: 'Specimen', version: '0.1.0', enabled: true }
      if (command === 'plugin_get_manifest') return { name: 'Specimen', kinds: ['interactive'], grader: null, capabilities: [], entry: 'index.html', author_did: 'did:key:specimen' }
      if (command === 'plugin_get_settings') return {}
      if (['plugin_list', 'plugin_list_permissions'].includes(command)) return []
      if (['plugin_load_element_state', 'plugin_set_media_grants', 'plugin_clear_media_grants', 'frontend_log'].includes(command)) return null
      if (['p2p_start', 'claim_username'].includes(command)) return undefined
      throw new Error(`Unexpected fixture IPC command: ${command}`)
    },
  },
})

const params = new URLSearchParams(location.search)
document.documentElement.classList.toggle('dark', params.get('theme') === 'dark')
const requestedLocale = params.get('locale')
if (isAppLocale(requestedLocale)) {
  await loadLocaleMessages(requestedLocale)
  setActiveLocale(requestedLocale)
  document.documentElement.lang = requestedLocale
  document.documentElement.dir = directionOf(requestedLocale)
}
const screen = params.get('screen')
if (screen === 'motion') {
  const { default: MotionFixture } = await import('./MotionFixture.vue')
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:pathMatch(.*)*', component: MotionFixture }] })
  await router.push('/')
  createApp(MotionFixture).use(i18n).use(router).mount('#app')
} else if (screen === 'personal-atlas') {
  const { atlasBackend } = await import('./atlasBackend')
  const scenario = params.get('scenario')
  const { isSkillGraphView } = await import('@/composables/useSkillGraphView')
  const view = params.get('view'), expanded = params.get('expanded')
  // `view` seeds the first profile's remembered page view, `expanded` its expanded graph's view.
  const backend = atlasBackend(scenario === 'stress' || scenario === 'scale' ? scenario : null, {
    views: isSkillGraphView(view) ? { 'profile-a': view } : {},
    expandedViews: isSkillGraphView(expanded) ? { 'profile-a': expanded } : {},
  })
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: backend.invoke, transformCallback: () => 1, unregisterCallback: () => {},
  } })
  const { default: PersonalAtlasFixture } = await import('./PersonalAtlasFixture.vue')
  const { default: Skills } = await import('@/pages/skills/Index.vue')
  const { default: Detail } = await import('@/pages/skills/Detail.vue')
  const { default: Goals } = await import('@/pages/goals/Index.vue')
  const { useProfiles } = await import('@/composables/useProfiles')
  await useProfiles().initialize()
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/courses', component: (await import('@/pages/courses/Index.vue')).default },
    { path: '/courses/:id', component: (await import('@/pages/courses/Detail.vue')).default },
    { path: '/skills', component: Skills }, { path: '/skills/:id', component: Detail }, { path: '/goals', component: Goals },
  ] })
  await router.push('/skills')
  createApp(PersonalAtlasFixture, { backend }).use(i18n).use(router).mount('#app')
} else if (screen === 'notification-links') {
  // The real router and deep-link runtime over an unlocked profile whose inbox
  // holds one unread row. Every IPC call is recorded for the spec to inspect.
  const calls: string[] = []
  const row = { id: 'n-1', kind: 'offer_sent', title: '', body: '', route: '/settings/organisations',
    source: 'local', created_at: '2026-11-04T00:00:00Z', read_at: null, payload: null }
  const answers: Record<string, unknown> = {
    get_incompatible_profile_data: null, get_profile_cleanup_required: false, list_profiles: [],
    get_active_profile_id: 'profile-a', get_profile_session_token: 'session-a',
    get_account_status: { account_roles: ['learner'], activation_state: 'active' },
    notifications_list: [row], notifications_unread_count: 1, 'plugin:event|listen': 1,
  }
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    transformCallback: () => 1, unregisterCallback: () => {},
    invoke: async (command: string) => {
      calls.push(command)
      return command in answers ? structuredClone(answers[command]) : null
    },
  } })
  const { default: router } = await import('@/router')
  const { useProfiles } = await import('@/composables/useProfiles')
  const { useDeepLinks } = await import('@/deeplink/useDeepLinks')
  await useProfiles().initialize()
  router.addRoute({ path: '/fixture-start', component: { render: () => h('p', 'Fixture start') } })
  await router.push('/fixture-start')
  createApp({ render: () => h(RouterView) }).use(i18n).use(router).mount('#app')
  Object.assign(window, { notificationLinks: {
    calls,
    path: () => router.currentRoute.value.fullPath,
    openLink: (url: string) => useDeepLinks().openLink(url),
  } })
} else if (screen === 'motion-surfaces') {
  const { motionBackend } = await import('./motionBackend')
  const backend = motionBackend()
  // Backend events: listeners are kept by event name, so the spec can emit.
  const callbacks = new Map<number, (message: unknown) => void>()
  const listeners = new Map<string, number[]>()
  let nextCallback = 1
  const emit = (event: string, payload: unknown) => {
    for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload })
  }
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: async (command: string, args?: Record<string, unknown>) => {
      if (command !== 'plugin:event|listen') return backend.invoke(command, args)
      const { event, handler } = args as { event: string, handler: number }
      listeners.set(event, [...(listeners.get(event) ?? []), handler])
      return handler
    },
    transformCallback: (callback?: (message: unknown) => void) => {
      const id = nextCallback++
      if (callback) callbacks.set(id, callback)
      return id
    },
    unregisterCallback: (id: number) => callbacks.delete(id),
  } })
  const { useProfiles } = await import('@/composables/useProfiles')
  const { useSettings } = await import('@/composables/useSettings')
  const { useAccountStatus } = await import('@/composables/useAccountStatus')
  const { useNotifications } = await import('@/composables/useNotifications')
  const { getProfileSessionToken } = await import('@/composables/profileSession')
  await useProfiles().initialize()
  await Promise.all([useSettings().initialize(), useAccountStatus().refreshAccountStatus(), useNotifications().init()])
  const page = { render: () => h('p', 'Fixture page') }
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/home', component: (await import('@/pages/Home.vue')).default },
    { path: '/goals', component: (await import('@/pages/goals/Index.vue')).default },
    { path: '/courses', component: (await import('@/pages/courses/Index.vue')).default },
    { path: '/learn/:id', component: (await import('@/pages/learn/Player.vue')).default },
    { path: '/settings/:section?', name: 'settings', component: (await import('@/pages/Settings.vue')).default },
    { path: '/chat', component: (await import('./ChatFixture.vue')).default },
    { path: '/tutoring/:id', name: 'tutoring-session', component: (await import('@/pages/tutoring/Session.vue')).default },
    { path: '/classrooms', component: (await import('@/pages/classrooms/Index.vue')).default },
    { path: '/classrooms/:id', name: 'classroom', component: (await import('@/pages/classrooms/Classroom.vue')).default },
    { path: '/classrooms/:id/requests', name: 'classroom-requests', component: page },
    { path: '/classrooms/:id/settings', name: 'classroom-settings', component: page },
    { path: '/guardian', component: (await import('@/pages/guardian/Children.vue')).default },
    { path: '/guardian/child/:linkId', component: (await import('@/pages/guardian/ChildDetail.vue')).default },
    { path: '/instructor/courses', component: (await import('@/pages/instructor/MyCourses.vue')).default },
    { path: '/instructor/composer/:id', component: (await import('@/pages/instructor/Composer.vue')).default },
    { path: '/notifications', component: (await import('@/pages/Notifications.vue')).default },
    { path: '/:pathMatch(.*)*', component: page },
  ] })
  await router.push(params.get('path') ?? '/home')
  const { default: MotionSurfacesFixture } = await import('./MotionSurfacesFixture.vue')
  createApp(MotionSurfacesFixture).use(i18n).use(router).mount('#app')
  const session = getProfileSessionToken()
  Object.assign(window, { motionFixture: {
    unexpected: backend.unexpected,
    navigate: (path: string) => router.push(path),
    notify: (kind: AppNotification['kind']) => emit('notifications:new', { session, row: backend.notify(kind) }),
    removeNotification: (kind: AppNotification['kind']) => emit('notifications:changed', { session, unread: backend.removeNotification(kind) }),
  } })
} else if (screen === 'interviewer-list') {
  const { interviewerListBackend } = await import('./interviewerListBackend')
  const backend = interviewerListBackend({
    empty: params.get('empty') === '1',
    hold: params.get('hold') === '1',
  })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: backend.invoke, transformCallback: () => 1, unregisterCallback: () => {},
  } })
  const { default: InterviewsIndex } = await import('@/pages/interviews/Index.vue')
  const placeholder = { render: () => h('p', 'Interview route') }
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/interviews', component: InterviewsIndex },
    { path: '/interviews/:id', component: placeholder },
    { path: '/interviews/:id/review', component: placeholder },
    { path: '/:pathMatch(.*)*', component: InterviewsIndex },
  ] })
  await router.push('/interviews')
  createApp({ render: () => h('div', { class: 'p-4 sm:p-6' }, [h(RouterView)]) }).use(i18n).use(router).mount('#app')
  Object.assign(window, { interviewerListFixture: {
    release: backend.release,
    path: () => router.currentRoute.value.fullPath,
  } })
} else if (screen === 'activity-log') {
  // The real activity log page over an in-memory log. `?records=<n>` seeds n
  // launches instead of the four mixed records. Calls are recorded.
  const { activityLogBackend } = await import('./activityLogBackend')
  const count = params.get('records')
  const backend = activityLogBackend(count === null ? null : Number(count))
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: backend.invoke, transformCallback: () => 1, unregisterCallback: () => {},
  } })
  const { default: ActivityLog } = await import('@/pages/dashboard/ActivityLog.vue')
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:pathMatch(.*)*', component: ActivityLog }] })
  await router.push('/activity-log')
  createApp({ render: () => h('div', { class: 'p-6' }, [h(RouterView)]) }).use(i18n).use(router).mount('#app')
  Object.assign(window, { activityLogFixture: { calls: backend.calls } })
} else if (screen === 'package-player') {
  // The real course player over a course whose only element is the SCORM 1.2
  // fixture package, with a fake host bridge. The spec serves the package
  // origin itself and reads what the host received from `packageFixture`.
  // `?package=` picks another fixture package (see `packageBackend.ts`);
  // `?adl=<id>` one of the SCORM 2004 test suite's LMS test packages.
  // `?flow=off` turns a SCORM 2004 package's flow control off at its root, so
  // starting delivers nothing and the learner chooses a lesson.
  // `?choice-exit=off` forbids a choice that leaves the package's first
  // lesson while it runs (its choiceExit control off).
  const { packageBackend, isPackageFixtureName, packageDescriptionOf } = await import('./packageBackend')
  const requested = params.get('package')
  const adl = params.get('adl')
  const adlDescriptions = adl
    ? (await import('./scorm2004-conformance/adl/descriptions.json')).default as unknown as Record<string, PackageDescription>
    : null
  const packageDescription = adlDescriptions && adl && adlDescriptions[adl]
    ? adlDescriptions[adl]
    : packageDescriptionOf(isPackageFixtureName(requested) ? requested : 'package-player')
  const controlMode = packageDescription.tree.sequencing?.control_mode
  if (params.get('flow') === 'off' && controlMode) controlMode.flow = false
  const first = packageDescription.tree.children?.[0]
  if (params.get('choice-exit') === 'off' && controlMode && first?.sequencing) first.sequencing.control_mode = { ...controlMode, choice_exit: false }
  const backend = packageBackend({ description: packageDescription })
  // The launch's extraction progress channel, so the spec can report what
  // the host's extraction would after the lesson opened (`unpack`).
  const callbacks = new Map<number, (message: unknown) => void>()
  let nextCallback = 1
  let progress: { id: number, index: number } | null = null
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: (command: string, args?: Record<string, unknown>) => {
      const channel = args?.onProgress as { id?: unknown } | undefined
      if (command === 'package_launch_open' && typeof channel?.id === 'number') progress = { id: channel.id, index: 0 }
      return backend.invoke(command, args)
    },
    transformCallback: (callback?: (message: unknown) => void) => {
      const id = nextCallback++
      if (callback) callbacks.set(id, callback)
      return id
    },
    unregisterCallback: (id: number) => callbacks.delete(id),
  } })
  const { useProfiles } = await import('@/composables/useProfiles')
  await useProfiles().initialize()
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/learn/:id', component: (await import('@/pages/learn/Player.vue')).default },
    { path: '/:pathMatch(.*)*', component: { render: () => h('p', 'Elsewhere') } },
  ] })
  await router.push('/learn/course-safety')
  createApp({ render: () => h('div', { class: 'flex h-dvh flex-col' }, [h(RouterView)]) }).use(i18n).use(router).mount('#app')
  Object.assign(window, { packageFixture: {
    commits: backend.commits,
    commitTimes: backend.commitTimes,
    sequencing: backend.sequencing,
    openLaunches: () => [...backend.openLaunches],
    control: backend.control,
    called: (command: string) => backend.called(command).length,
    navigate: (path: string) => router.push(path),
    unpack: (report: { files_done: number, files_total: number, failed?: string | null }) => {
      if (!progress) throw new Error('no launch is open')
      const message = { hash: 'ab'.repeat(32), bytes_done: 0, bytes_total: 0, failed: null, ...report }
      callbacks.get(progress.id)?.({ index: progress.index++, message })
    },
  } })
} else if (screen === 'course-editor') {
  // The real course editor over an instructor's draft holding a package
  // element, with a fake host. The spec serves the package origin for the
  // preview and reads what the host received from `courseEditorFixture`.
  // `?package=` puts another fixture package in the package element;
  // `?package=cmi5` the cmi5 fixture, whose session endpoint the spec routes
  // the loopback address to (`cmi5Fixture.endpoint`).
  const { courseEditorBackend } = await import('./courseEditorBackend')
  const { isPackageFixtureName } = await import('./packageBackend')
  const requested = params.get('package')
  const backend = courseEditorBackend({ fixture: isPackageFixtureName(requested) ? requested : undefined, cmi5: requested === 'cmi5' })
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: (command: string, args?: Record<string, unknown>) => backend.invoke(command, args),
    transformCallback: () => 1, unregisterCallback: () => {},
  } })
  const { useProfiles } = await import('@/composables/useProfiles')
  await useProfiles().initialize()
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/instructor/composer/:id', component: (await import('@/pages/instructor/Composer.vue')).default },
    { path: '/:pathMatch(.*)*', component: { render: () => h('p', 'Elsewhere') } },
  ] })
  await router.push('/instructor/composer/course-induction')
  createApp({ render: () => h('div', { class: 'p-6' }, [h(RouterView)]) }).use(i18n).use(router).mount('#app')
  Object.assign(window, { courseEditorFixture: {
    control: backend.control,
    called: (command: string) => backend.called(command),
  } })
  if (backend.endpoint) Object.assign(window, { cmi5Fixture: { endpoint: backend.endpoint } })
} else if (screen === 'cmi5-player') {
  // The real course player over the cmi5 fixture package, with a fake host
  // bridge and a fake session endpoint the spec routes the loopback address to.
  const { cmi5Backend } = await import('./cmi5Backend')
  const backend = cmi5Backend()
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: (command: string, args?: Record<string, unknown>) => backend.invoke(command, args),
    transformCallback: () => 1, unregisterCallback: () => {},
  } })
  const { useProfiles } = await import('@/composables/useProfiles')
  await useProfiles().initialize()
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/learn/:id', component: (await import('@/pages/learn/Player.vue')).default },
    { path: '/:pathMatch(.*)*', component: { render: () => h('p', 'Elsewhere') } },
  ] })
  await router.push('/learn/course-forklift')
  createApp({ render: () => h('div', { class: 'flex h-dvh flex-col' }, [h(RouterView)]) }).use(i18n).use(router).mount('#app')
  Object.assign(window, { cmi5Fixture: {
    endpoint: backend.endpoint,
    statements: backend.statements,
    called: backend.called,
    notEndedByPlayer: backend.notEndedByPlayer,
    navigate: (path: string) => router.push(path),
  } })
} else if (screen === 'interview-review') {
  const { interviewReviewBackend } = await import('./interviewReviewBackend')
  const mode = params.get('mode') === 'own' ? 'own' : 'panel'
  const backend = interviewReviewBackend({
    mode,
    offline: params.get('offline') === '1',
    notFound: params.get('notfound') === '1',
  })
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: (command: string, args?: Record<string, unknown>) => backend.invoke(command, args),
    transformCallback: () => 1,
    unregisterCallback: () => {},
  } })
  const Review = (await import('@/pages/interviews/Review.vue')).default
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/panel/:id/review', component: Review },
    { path: '/interviews/:id/review', component: Review },
    { path: '/interviews', component: { render: () => h('p', 'Interviews list') } },
    { path: '/:pathMatch(.*)*', component: { render: () => h('p', 'Elsewhere') } },
  ] })
  await router.push(mode === 'own' ? `/interviews/${backend.sessionId}/review` : `/panel/${backend.sessionId}/review`)
  const MobileTabBar = (await import('@/components/layout/MobileTabBar.vue')).default
  createApp({ render: () => h('div', { class: 'flex h-full flex-col overflow-hidden bg-background' }, [
    h('main', { class: 'mobile-content-padding min-h-0 flex-1 overflow-y-auto' }, [
      h('div', { class: 'px-4 pt-6 pb-8 sm:px-6 lg:px-8' }, [h(RouterView)]),
    ]),
    h(MobileTabBar),
  ]) })
    .use(i18n)
    .use(router)
    .mount('#app')
} else if (screen === 'call') {
  // A live interview call inside the real app layout, over a fake host (see
  // `callBackend.ts`). `?seat=own|panel|candidate|tutoring` picks the
  // interviewer's own interview, a panel seat, the candidate's side or open
  // tutoring; `?checks=true` starts the candidate's integrity check; `?people=<n>` the people in the call (this
  // device included, default 2), `?transcript=<n>` the segments already said.
  // Nothing here opens a camera, a microphone, a room or the network:
  // `callFixture.forbidden` and `callFixture.media` record any attempt.
  const { installKeyboardViewport } = await import('@/utils/keyboardViewport')
  installKeyboardViewport()
  const { callBackend } = await import('./callBackend')
  const lobbyParam = params.get('lobby') === '1' || params.get('lobby') === 'true'
  const backend = callBackend({
    lobby: lobbyParam,
    seat: (['panel', 'candidate', 'tutoring'] as const).find(seat => seat === params.get('seat')) ?? 'own',
    people: Number(params.get('people') ?? 2),
    transcript: Number(params.get('transcript') ?? 0),
    collapsed: params.get('collapsed') === 'true',
    voiceChecks: params.get('voiceChecks') === 'true',
    checks: params.get('checks') === 'true',
  })
  const media: string[] = []
  const refuse = (name: string) => async () => {
    media.push(name)
    throw new DOMException('The call fixture opens no device', 'NotAllowedError')
  }
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: {
    getUserMedia: lobbyParam ? async (constraints: MediaStreamConstraints) => {
      media.push('getUserMedia')
      const problem = params.get('permission')
      if (problem) throw new DOMException('fixture', problem)
      const stream = new MediaStream()
      if (constraints.video) {
        const canvas = document.createElement('canvas')
        canvas.width = 160
        canvas.height = 90
        const context = canvas.getContext('2d')!
        const video = canvas.captureStream(1)
        video.getTracks().forEach(track => stream.addTrack(track))
        context.fillStyle = '#396587'
        context.fillRect(0, 0, 160, 90)
      }
      if (constraints.audio) {
        const audio = new AudioContext()
        const tone = audio.createOscillator()
        const destination = audio.createMediaStreamDestination()
        tone.connect(destination)
        tone.start()
        await audio.resume()
        destination.stream.getTracks().forEach(track => stream.addTrack(track))
      }
      return stream
    } : refuse('getUserMedia'),
    getDisplayMedia: refuse('getDisplayMedia'),
    enumerateDevices: async () => [], addEventListener: () => {}, removeEventListener: () => {},
  } })
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: backend.unregisterListener } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: backend.invoke, transformCallback: backend.transformCallback, unregisterCallback: backend.unregisterCallback,
  } })
  const { useProfiles } = await import('@/composables/useProfiles')
  await useProfiles().initialize()
  if (params.get('checks') === 'true') {
    // The candidate chose the integrity check in the waiting room (without
    // camera or voice checks, so no device opens).
    const { useInterviewCheck } = await import('@/composables/useInterviewCheck')
    await useInterviewCheck().begin({ interviewId: backend.cloudInterviewId, cloud: backend.cloud, camera: false })
  }
  const { default: AppLayout } = await import('@/layouts/AppLayout.vue')
  const { default: Session } = await import('@/pages/interviews/Session.vue')
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/interviews/:id', name: 'interview-session', component: Session },
    { path: '/interview-room/:id', name: 'interview-room', component: (await import('@/pages/interviews/CandidateRoom.vue')).default },
    { path: '/previous', component: { render: () => h('p', 'Previous page') } },
    { path: '/panel/:id', name: 'panel-session', component: Session },
    { path: '/interview-call/:id', name: 'interview-call', component: () => import('@/pages/tutoring/Session.vue') },
    { path: '/tutoring/:id', name: 'tutoring-session', component: () => import('@/pages/tutoring/Session.vue') },
    { path: '/:pathMatch(.*)*', component: { render: () => h('p', 'Elsewhere') } },
  ] })
  await router.push('/previous')
  // The candidate's lobby is their waiting room; in the call they are on the tutoring call screen.
  const path = params.get('seat') === 'candidate' && lobbyParam ? '/interview-room/fixture'
    : params.get('missing') === '1' ? '/panel/missing' : backend.path
  // Memory history doesn't populate the browser history adapter's back link.
  await router.push({ path, state: { back: '/previous' } })
  // As in `App.vue`, the layout is the root and fills the window.
  createApp({ render: () => h(AppLayout, null, { default: () => h(RouterView) }) }).use(i18n).use(router).mount('#app')
  Object.assign(window, { callFixture: {
    people: backend.people,
    calls: backend.calls,
    unexpected: backend.unexpected,
    forbidden: backend.forbidden,
    media,
    emit: backend.room.emit,
    showVideo: backend.room.showVideo,
    endRoom: backend.room.end,
    navigate: (path: string) => router.push(path),
  } })
} else if (screen === 'confirm-dialog') {
  const { default: ConfirmDialogFixture } = await import('./ConfirmDialogFixture.vue')
  createApp(ConfirmDialogFixture).use(i18n).mount('#app')
} else if (screen === 'skill-atlas') {
  // Keep the props-only fixture free of unrelated page lifecycle and global CSS.
  const { default: SkillAtlasFixture } = await import('./SkillAtlasFixture.vue')
  createApp(SkillAtlasFixture).use(i18n).mount('#app')
} else {
  const { default: Fixture } = await import('./Fixture.vue')
  const { default: Onboarding } = await import('@/pages/Onboarding.vue')
  const { default: BlankLayout } = await import('@/layouts/BlankLayout.vue')
  const { default: Home } = await import('@/pages/Home.vue')
  const { default: Goals } = await import('@/pages/goals/Index.vue')
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/', component: Home },
    { path: '/goals', component: Goals },
    { path: '/:pathMatch(.*)*', component: Fixture },
  ] })
  const root = screen === 'onboarding'
    ? { render: () => h(BlankLayout, null, { default: () => h(Onboarding) }) }
    : screen === 'home'
    ? { render: () => h(BlankLayout, null, { default: () => h('div', { class: 'p-6' }, [h(RouterView)]) }) }
    : Fixture
  createApp(root).use(i18n).use(router).mount('#app')
}
