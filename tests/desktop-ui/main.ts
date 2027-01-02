import './platformStub'
import { createApp, h } from 'vue'
import { createMemoryHistory, createWebHashHistory, createRouter, RouterView } from 'vue-router'
import { i18n, setActiveLocale } from '@/i18n'
import { loadLocaleMessages } from '@/i18n/loadLocale'
import { directionOf, isAppLocale } from '@/locales/meta'
import '@/assets/fonts.css'
import '@/assets/scriptFonts'
import '@/assets/css/main.css'
import type { Channel } from '@tauri-apps/api/core'
import type { AppNotification, GoalTemplate, P2PStatus, PackageDescription, PersonhoodLabStatus } from '@/types'
import { onboardingCalls, onboardingCommand } from './onboardingBackend'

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
    invoke: async (command: string, args?: Record<string, unknown>) => {
      const onboarding = onboardingCommand(command, args)
      if (onboarding) return onboarding.value
      if (command === 'family_planner_week') return (await import('./familyPlannerFixture')).familyPlannerFixture()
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
const usesAppLayout = screen === 'app-layout' || screen === 'main-app'
if (sessionStorage.getItem('instructor-ui-fixture')) {
  const { reviewBackend } = await import('./reviewBackend')
  const theme = sessionStorage.getItem('fixture-theme') === 'dark' ? 'dark' : 'light'
  document.documentElement.classList.toggle('dark', theme === 'dark')
  const actor = sessionStorage.getItem('instructor-ui-fixture')!
  const backend = reviewBackend(theme, actor)
  const native = (window as Window & { reviewCommand?: (name: string, args: unknown) => Promise<unknown> }).reviewCommand
  const invoke = native ? (await import('./reviewNativeBackend')).reviewNativeBackend(native) : actor === 'learner' ? (await import('./learnerReviewBackend')).learnerReviewBackend(backend) : backend
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    metadata: { currentWindow: { label: 'main' } }, transformCallback: () => 1, unregisterCallback: () => {}, invoke,
  } })
  const { useProfiles } = await import('@/composables/useProfiles')
  const { useSettings } = await import('@/composables/useSettings')
  const { useAccountStatus } = await import('@/composables/useAccountStatus')
  await useProfiles().initialize()
  await Promise.all([useSettings().initialize(), useAccountStatus().refreshAccountStatus()])
  const { default: router } = await import('@/router')
  const { default: AppLayout } = await import('@/layouts/AppLayout.vue')
  await router.push(location.pathname + location.search)
  createApp({ render: () => h(AppLayout, null, () => h(RouterView)) }).use(i18n).use(router).mount('#app')
} else if (screen === 'cold-boot') {
  // Real production App.vue + production src/router/index.ts cold boot from `/`,
  // exercising the real `/` -> `/home` redirect and lazy `Home.vue` import with
  // fixture-backed profile IPC (`?profiles=none` or `?profiles=locked`).
  const mode = params.get('profiles') === 'locked' ? 'locked' : 'none'
  const invoked: string[] = []
  const logs: string[] = []
  let nextCb = 1
  const lockedProfiles = mode === 'locked'
    ? [{
        id: 'profile-cold-boot',
        username: 'ada',
        display_name: 'Ada Lovelace',
        avatar: { kind: 'emoji', value: '🦉' },
        unlock_mode: 'password',
        roles: ['learner'],
        management_mode: 'self_managed',
        local_child: false,
        is_active: false,
        has_biometric: false,
      }]
    : []
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', {
    configurable: true,
    value: { unregisterListener: () => {} },
  })
  Object.defineProperty(window, '__TAURI_INTERNALS__', {
    configurable: true,
    value: {
      metadata: { currentWindow: { label: 'main' } },
      transformCallback: () => nextCb++,
      unregisterCallback: () => {},
      invoke: async (command: string, args?: Record<string, unknown>) => {
        invoked.push(command)
        switch (command) {
          case 'get_incompatible_profile_data': return null
          case 'list_profiles': return lockedProfiles
          case 'get_profile_cleanup_required': return false
          case 'get_active_profile_id': return null
          case 'notifications_pending_open': return null
          case 'personhood_lab_status': return null
          case 'fetch_update_manifest': return null
          case 'frontend_log':
            logs.push(String(args?.message ?? ''))
            return null
          case 'plugin:event|listen': return nextCb++
          default: return null
        }
      },
    },
  })
  // Reset URL to `/` before creating the production web-history router so cold
  // boot starts on `/` -> `/home` identically to the native WebView launch.
  window.history.replaceState({}, '', '/')
  const [{ default: App }, { default: router }] = await Promise.all([
    import('@/App.vue'),
    import('@/router'),
  ])
  Object.assign(window, {
    coldBootFixture: {
      path: () => router.currentRoute.value.fullPath,
      name: () => String(router.currentRoute.value.name ?? ''),
      invoked,
      logs,
    },
  })
  createApp(App).use(router).use(i18n).mount('#app')
} else if (screen === 'motion') {
  const { default: MotionFixture } = await import('./MotionFixture.vue')
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:pathMatch(.*)*', component: MotionFixture }] })
  await router.push('/')
  createApp(MotionFixture).use(i18n).use(router).mount('#app')
} else if (screen === 'family-planner') {
  const { default: FamilyWeekPlanner } = await import('@/components/guardian/FamilyWeekPlanner.vue')
  createApp(FamilyWeekPlanner).use(i18n).mount('#app')
} else if (screen === 'personal-atlas') {
  const { atlasBackend } = await import('./atlasBackend')
  const scenario = params.get('scenario')
  const { isSkillGraphView } = await import('@/composables/useSkillGraphView')
  const view = params.get('view'), expanded = params.get('expanded')
  // `view` seeds the first profile's remembered page view, `expanded` its expanded graph's view.
  const backend = atlasBackend(scenario === 'stress' || scenario === 'scale' ? scenario : null, {
    failFirstDerivedRead: scenario === 'credentials-retry',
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
} else if (screen === 'motion-surfaces' || screen === 'system-settings' || usesAppLayout) {
  // `motion-surfaces`: the step 2 motion surfaces in a slim test frame.
  // `app-layout` and `main-app`: the same pages and the call routes inside the real
  // `AppLayout` (top bar, tab bar, chat host), for the phone chrome and window drag specs.
  // Both run over `motionBackend` and take `?path=` (default `/home`);
  // `?call=off` leaves this device out of the fixture's live call;
  // `?motion=system|reduced|off` stores and applies a motion preference.
  const { motionBackend } = await import('./motionBackend')
  // `?covers` borrows the demo world's seeded cover artwork for the fixture courses.
  const demoCovers = async (): Promise<Record<string, string>> => {
    const corpus: unknown = await fetch('/demo-world/content/courses.json').then(response => response.json())
    const listed = typeof corpus === 'object' && corpus !== null && 'courses' in corpus ? corpus.courses : null
    const svgOf = (id: string) => {
      if (!Array.isArray(listed)) return ''
      const found: unknown = listed.find((item: unknown) => typeof item === 'object' && item !== null && 'id' in item && item.id === id)
      return typeof found === 'object' && found !== null && 'thumbnail_svg' in found && typeof found.thumbnail_svg === 'string' ? found.thumbnail_svg : ''
    }
    return {
      'course-sorting': svgOf('course_algo_101'), 'course-graphs': svgOf('course_web_fullstack'),
      'course-discrete': svgOf('course_math_discrete'), 'tutorial-recursion': svgOf('course_tut_asyncawait'),
      'tutorial-big-o': svgOf('course_tut_bigO'),
    }
  }
  const motion = params.get('motion')
  const initialPath = params.get('path') ?? '/home'
  const callKind = initialPath.startsWith('/interview-call/') ? 'interview_candidate'
    : initialPath.startsWith('/panel/') ? 'interview_panel'
    : initialPath.startsWith('/interviews/') ? 'interview_assistant' : 'tutoring'
  const surfaces = motionBackend({
    tour: params.has('tour'),
    tourSeen: params.get('tourSeen')?.split(',').filter(Boolean) ?? [],
    // `?workspace=` is the open one; `?workspaces=` lists every one added here.
    guardian: params.get('workspace') === 'family',
    workspace: params.get('workspace') ?? undefined,
    roles: params.get('roles')?.split(','),
    workspaces: params.get('workspaces')?.split(',').filter(Boolean),
    developerBuild: params.has('developer'), publishedTestData: params.has('testData'), previewPack: params.get('previewPack'),
    callKind,
    inCall: params.get('call') !== 'off',
    theme: params.get('theme') === 'dark' ? 'dark' : 'light',
    locale: isAppLocale(requestedLocale) ? requestedLocale : 'en',
    instructor: params.get('workspace') === 'teach',
    motion: motion === 'system' || motion === 'reduced' || motion === 'off' ? motion : undefined,
    persistSettingsKey: params.get('persistSettings') === '1' ? 'alexandria-fixture-settings' : null,
    chatEntry: params.get('chatEntry') ?? undefined,
    homeLayout: params.get('homeLayout') ?? undefined,
    started: params.has('started'),
    homeHistory: params.has('homeHistory'),
    teachingSeeds: params.has('teachingSeeds'),
    resume: params.has('resume'),
    resumeCount: params.get('resume') ? Number(params.get('resume')) : null,
    covers: params.has('covers') ? await demoCovers() : null,
  })
  const { withSearchHistory } = await import('./searchHistoryBackend')
  const seed = params.get('history')
  const searchHistory = seed === 'some' || seed === 'none' ? withSearchHistory(surfaces, seed) : null
  const { withCommunity } = await import('./communityBackend')
  const { withPresence } = await import('./presenceBackend')
  const { withOpportunities, opportunityGoal } = await import('./opportunitiesBackend')
  // `?opportunities=filled|empty|failed|gone|offline`: see `opportunitiesBackend.ts`.
  const opportunityScenario = params.get('opportunities')
  const { withApplications } = await import('./applicationsBackend')
  // `?applications=<scenario>` (ready, backup, pending, withdrawn, due, overdue,
  // feedback, strengths, noshow): see `applicationsBackend.ts`.
  const { withOrganisations, isOrganisationsScenario } = await import('./organisationsBackend')
  // `?organisations=off|granted`: see `organisationsBackend.ts`.
  const organisationsScenario = params.get('organisations')
  const { withGoalSetup } = await import('./goalSetupBackend')
  // `?goalSetup=returning|child`: see `goalSetupBackend.ts`.
  const goalSetupScenario = params.get('goalSetup')
  const { withNotes } = await import('./notesBackend')
  const baseInvoke = withGoalSetup(withOrganisations(withApplications(withOpportunities(withPresence(withCommunity(withNotes(searchHistory?.invoke ?? surfaces.invoke, params.get('notes')), params.get('community'), params.get('council'), params.has('reports')), params), opportunityScenario), params.get('applications')), organisationsScenario), goalSetupScenario)
  if (opportunityScenario === 'filled') {
    const settings = await baseInvoke('list_settings') as { key: string; current_value: string }[]
    const targets = JSON.parse(settings.find(entry => entry.key === 'learner.targets')?.current_value ?? '[]') as unknown[]
    await baseInvoke('set_setting', { key: 'learner.targets', value: JSON.stringify([opportunityGoal(), ...targets]) })
  }
  // `?skills=full|empty`: a learner with earned and self-reported skills (or none) on the real skill pages.
  const skillsData = params.get('skills')
  const instructorCalls: import('./instructorScreensBackend').InstructorScreensCall[] = []
  const instructorInvoke = params.has('instructorScreens')
    ? await (await import('./instructorScreensBackend')).instructorScreens(baseInvoke, instructorCalls)
    : null
  const backend = { ...surfaces, invoke: instructorInvoke ?? (skillsData === 'full' || skillsData === 'empty'
    ? (await import('./skillsBackend')).skillsBackend(baseInvoke, skillsData === 'empty') : baseInvoke) }
  // A full skill atlas with a third of the first 90 skills earned, so the
  // sidebar graph and its legend render at realistic density.
  if (params.has('richAtlas')) {
    const { atlasBackend } = await import('./atlasBackend')
    const atlas = atlasBackend(null)
    const ATLAS = new Set(['list_subject_fields', 'list_subjects', 'list_skills', 'list_skill_graph_edges', 'list_skill_graph_relations', 'get_my_skill_graph', 'list_derived_states', 'list_credentials', 'get_skill', 'get_local_did'])
    const inner = backend.invoke
    const earned = atlas.skills.filter((_, i) => i < 90 && i % 3 === 0)
    const vc = (skillId: string) => ({ '@context': [], id: `vc-${skillId}`, type: ['VerifiableCredential'], issuer: 'did:fixture:issuer', validFrom: '2026-10-27T00:00:00Z',
      credentialSubject: { id: 'did:fixture:profile-a', skillId, level: 3, score: 1 },
      proof: [{ type: '', cryptosuite: '', created: '', verificationMethod: '', proofPurpose: '', proofValue: '' }] })
    backend.invoke = (command: string, args?: Record<string, unknown>) => {
      if (command === 'list_derived_states') return Promise.resolve(earned.map(s => ({ skill_id: s.id, level: 3, confidence: 0.8, trust_score: 0.7, unique_issuer_clusters: 1, active_evidence_count: 1, sources: [`vc-${s.id}`] })))
      if (command === 'list_credentials') return Promise.resolve(earned.filter(s => !args?.skillId || s.id === args.skillId).map(s => vc(s.id)))
      return ATLAS.has(command) ? atlas.invoke(command, args) : inner(command, args)
    }
  }
  // `?fresh=learner|instructor|parent|both`: a wallet made a moment ago. One goal,
  // nothing started; a parent has no children linked yet. `&handover` makes the
  // profile an adult-managed notebook.
  const fresh = params.get('fresh')
  if (fresh) {
    const inner = backend.invoke
    const roles = fresh === 'learner' ? ['learner'] : fresh === 'both' ? ['learner', 'instructor', 'parent'] : ['learner', fresh]
    let me = { id: 'profile-motion', username: 'asha_rao', display_name: 'Asha Rao', avatar: { kind: 'folio', value: { seed: 'ax-3f9a2c71be04d5e2' } }, color: '#6366f1', management_mode: params.has('handover') ? 'adult_managed' : 'self_managed' }
    backend.invoke = async (command: string, args?: Record<string, unknown>) => {
      if (command === 'list_profiles') return [me]
      if (command === 'set_profile_avatar') {
        // `&avatar=fail-once`: the first save is refused, the next one works.
        if (params.get('avatar') === 'fail-once') { params.delete('avatar'); throw new Error('disk full') }
        me = { ...me, avatar: args?.avatar as typeof me.avatar }
        return me
      }
      if (command === 'get_account_status') return { roles, activation_state: 'active', is_minor: false }
      if (command === 'get_profile') return { ...await inner(command, args) as object, display_name: 'Asha Rao', name: 'Asha Rao', username: 'asha_rao' }
      if (['list_enrollments', 'guardian_list_links', 'guardian_list_children', 'guardian_activation_list', 'guardian_list_requests', 'notifications_list', 'list_tutoring_sessions', 'classroom_list'].includes(command)) return []
      if (command === 'notifications_unread_count') return 0
      if (command === 'guardian_preview_assessment_disclosure') return [{ link_id: 'one', recipient_name: 'Ari', link_status: 'active', will_share: true, disclosure_scope: 'outcome_only' }]
      if (command === 'guardian_preview_pause_link') return { pending_discard_count: 0, already_delivered_count: 1 }
      const value = await inner(command, args)
      if (command !== 'list_settings') return value
      return (value as { key: string; current_value: string }[]).map(entry => entry.key === 'learner.targets'
        ? { ...entry, current_value: JSON.stringify((JSON.parse(entry.current_value) as unknown[]).slice(0, 1)) } : entry)
    }
  }
  // Backend events: listeners are kept by event name, so the spec can emit.
  const callbacks = new Map<number, (message: unknown) => void>()
  const listeners = new Map<string, number[]>()
  const backListeners = new Map<number, Channel<{ canGoBack: boolean }>>()
  let nextCallback = 1
  const emit = (event: string, payload: unknown) => {
    for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload })
  }
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: () => {} } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    metadata: { currentWindow: { label: 'main' } },
    invoke: async (command: string, args?: Record<string, unknown>) => {
      if (args?.event === 'back-button') {
        if (command === 'plugin:app|register_listener') {
          const channel = args.handler as Channel<{ canGoBack: boolean }>
          backListeners.set(channel.id, channel)
          return
        }
        if (command === 'plugin:app|remove_listener') {
          backListeners.delete(Number(args.channelId))
          return
        }
      }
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
  const { useAccountStatus } = await import('@/composables/useAccountStatus')
  const { useNotifications } = await import('@/composables/useNotifications')
  const { getProfileSessionToken } = await import('@/composables/profileSession')
  await useProfiles().initialize()
  const { initAppearanceFromSettings } = await import('@/composables/useAppearance')
  await Promise.all([initAppearanceFromSettings(), useAccountStatus().refreshAccountStatus(), useNotifications().init()])
  if (motion) (await import('@/composables/useMotion')).initMotion()
  if (params.has('arrival')) (await import('@/composables/useArrival')).useArrival().begin()
  const page = { render: () => h('p', 'Fixture page') }
  // Route names match the app router's: the shell keys its layout rules on them.
  const history = usesAppLayout ? createWebHashHistory() : createMemoryHistory()
  const router = createRouter({ history, routes: [
    { path: '/home', name: 'home', component: () => import('@/pages/Home.vue') },
    { path: '/learn', name: 'learn-hub', component: () => import('@/pages/learn/Index.vue') },
    { path: '/live', name: 'live-hub', component: () => import('@/pages/live/Index.vue') },
    { path: '/more', name: 'more', component: () => import('@/pages/More.vue') },
    { path: '/goals', name: 'goals', component: () => import('@/pages/goals/Index.vue') },
    { path: '/courses', name: 'courses', component: () => import('@/pages/courses/Index.vue') },
    { path: '/u/:id/teaching', name: 'public-instructor-profile', component: () => import('@/pages/u/TeachingProfile.vue') },
    // The shell's routes beyond the motion surfaces: the course page and every call.
    ...usesAppLayout ? [
      { path: '/courses/:id/report', name: 'course-report', component: () => import('@/pages/governance/council/ReportCopying.vue') },
      { path: '/courses/:id', name: 'course-detail', component: () => import('@/pages/courses/Detail.vue') },
      ...skillsData ? [
        { path: '/skills', name: 'skills', component: () => import('@/pages/skills/Index.vue') },
        { path: '/skills/import', name: 'skills-import', component: page },
        { path: '/skills/:id', name: 'skill-detail', component: () => import('@/pages/skills/Detail.vue') },
        { path: '/credentials/:id', name: 'credential-detail', component: page },
        { path: '/profile', name: 'my-profile', component: () => import('@/pages/ProfileMe.vue') },
      ] : [
        { path: '/skills', name: 'skills', component: page },
        ...fresh ? [{ path: '/profile', name: 'my-profile', component: () => import('@/pages/ProfileMe.vue') }] : [],
        ...goalSetupScenario ? [{ path: '/skills/import', name: 'skills-import', component: () => import('@/pages/skills/BootstrapUpload.vue') }] : [],
      ],
      { path: '/safety/help', name: 'safety-help', component: () => import('@/pages/safety/Help.vue') },
      ...opportunityScenario ? [
        { path: '/opportunities', name: 'opportunities', component: () => import('@/pages/opportunities/Index.vue') },
        { path: '/opportunities/open', name: 'opportunity-open', component: () => import('@/pages/opportunities/Detail.vue'), props: { opening: true } },
        { path: '/opportunities/:id', name: 'opportunity', component: () => import('@/pages/opportunities/Detail.vue') },
        { path: '/opportunities/:id/gap', name: 'opportunity-gap', component: () => import('@/pages/opportunities/Gap.vue') },
        { path: '/applications/:id', name: 'application', component: () => import('@/pages/applications/Application.vue') },
        { path: '/settings/organisations/:org/openings', name: 'org-openings', component: () => import('@/pages/opportunities/OrgOpenings.vue') },
        // The organisations scenarios leave it to `/settings/:section?`: the
        // real Settings → Organisations.
        ...isOrganisationsScenario(organisationsScenario) ? [] : [{ path: '/settings/organisations', name: 'settings-organisations', component: page }],
      ] : [],
      { path: '/network', name: 'network-status', component: page },
      { path: '/interview-call/:id', name: 'interview-call', component: () => import('@/pages/tutoring/Session.vue') },
      { path: '/interviews', name: 'interviews', component: () => import('@/pages/interviews/Index.vue') },
      { path: '/interviews/:id', name: 'interview-session', component: () => import('@/pages/interviews/Session.vue') },
      { path: '/panel/:id', name: 'panel-session', component: () => import('@/pages/interviews/Session.vue') },
    ] : [],
    { path: '/learning/notebook', name: 'learner-notebook', component: () => import('@/pages/learn/LearnerNotebook.vue') },
    { path: '/learn/:id', name: 'learn', component: () => import('@/pages/learn/Player.vue') },
    { path: '/settings/:section?/:cid?', name: 'settings', component: () => import('@/pages/Settings.vue') },
    { path: '/chat-host', component: () => import('./ChatFixture.vue'), props: { host: true } },
    { path: '/chat', component: () => import('./ChatFixture.vue') },
    { path: '/tutoring/:id', name: 'tutoring-session', component: () => import('@/pages/tutoring/Session.vue') },
    { path: '/classrooms', name: 'classrooms', component: () => import('@/pages/classrooms/Index.vue') },
    { path: '/classrooms/:id', name: 'classroom', component: () => import('@/pages/classrooms/Classroom.vue') },
    { path: '/classrooms/:id/requests', name: 'classroom-requests', component: () => import('@/pages/classrooms/JoinRequests.vue') },
    { path: '/classrooms/:id/settings', name: 'classroom-settings', component: () => import('@/pages/classrooms/Settings.vue') },
    { path: '/guardian', component: () => import('@/pages/guardian/Children.vue') },
    { path: '/guardian/local-child', name: 'local-child-create', component: () => import('@/pages/LocalChildCreate.vue') },
    { path: '/profile/handover', component: () => import('@/pages/ProfileHandover.vue') },
    { path: '/guardian/child/:linkId', component: () => import('@/pages/guardian/ChildDetail.vue') },
    { path: '/safety/contacts', name: 'safety-contacts', component: () => import('@/pages/safety/Contacts.vue') },
    { path: '/instructor', name: 'instructor-dashboard', component: () => import('@/pages/instructor/Dashboard.vue') },
    { path: '/instructor/composer/new', name: 'composer-new', component: () => import('@/pages/instructor/Composer.vue') },
    { path: '/tutoring', name: 'tutoring', component: () => import('@/pages/tutoring/Index.vue') },
    { path: '/discussions', name: 'opinions', component: () => import('@/pages/opinions/Index.vue') },
    { path: '/discussions/new', name: 'opinion-create', component: () => import('@/pages/opinions/New.vue') },
    { path: '/discussions/:id', name: 'opinion-detail', component: () => import('@/pages/opinions/Detail.vue') },
    { path: '/community', name: 'community', component: () => import('@/pages/governance/council/Community.vue') },
    { path: '/community/proposals/new', name: 'community-new', component: () => import('@/pages/governance/council/NewProposal.vue') },
    { path: '/community/proposals/:id', name: 'community-proposal', component: () => import('@/pages/governance/council/Proposal.vue') },
    { path: '/community/reports/:id', name: 'community-report', component: () => import('@/pages/governance/council/Report.vue') },
    { path: '/community/setup', name: 'community-setup', component: () => import('@/pages/governance/council/SetUp.vue') },
    { path: '/community/council', name: 'community-council', component: () => import('@/pages/governance/council/Members.vue') },
    { path: '/instructor/courses', component: () => import('@/pages/instructor/MyCourses.vue') },
    { path: '/instructor/team', name: 'instructor-team', component: () => import('@/pages/instructor/TeachingTeam.vue') },
    { path: '/instructor/inbox', name: 'instructor-inbox', component: () => import('@/pages/instructor/Inbox.vue') },
    { path: '/instructor/composer/:id', component: () => import('@/pages/instructor/Composer.vue') },
    { path: '/notifications', component: () => import('@/pages/Notifications.vue') },
    { path: '/:pathMatch(.*)*', component: page },
  ] })
  // Each screen belongs to the same workspace, and needs the same right, as in the app.
  const { default: appRouter } = await import('@/router')
  for (const route of router.getRoutes()) {
    Object.assign(route.meta, appRouter.resolve(route.path.replace(/:\w+\??/g, 'x')).meta)
  }
  await router.push(initialPath)
  if (usesAppLayout) {
    const { default: AppLayout } = await import('@/layouts/AppLayout.vue')
    // The link question sheet App.vue mounts, for opportunity links.
    const LinkConfirm = opportunityScenario ? (await import('@/components/organisations/InterviewLinkConfirm.vue')).default : null
    createApp({ render: () => [h(AppLayout, null, { default: () => h(RouterView) }), LinkConfirm ? h(LinkConfirm) : null] }).use(i18n).use(router).mount('#app')
  } else if (screen === 'system-settings') {
    createApp({ render: () => h('main', { class: 'h-dvh' }, [h(RouterView)]) }).use(i18n).use(router).mount('#app')
  } else {
    const { default: MotionSurfacesFixture } = await import('./MotionSurfacesFixture.vue')
    createApp(MotionSurfacesFixture).use(i18n).use(router).mount('#app')
  }
  const session = getProfileSessionToken()
  const fixture = {
    unexpected: backend.unexpected,
    instructorCalls,
    backListenerCount: () => backListeners.size,
    pressBack: () => {
      for (const channel of backListeners.values()) channel.onmessage({ canGoBack: true })
    },
    path: () => router.currentRoute.value.fullPath,
    navigate: (path: string) => router.push(path),
    notify: (kind: AppNotification['kind']) => emit('notifications:new', { session, row: backend.notify(kind) }),
    removeNotification: (kind: AppNotification['kind']) => emit('notifications:changed', { session, unread: backend.removeNotification(kind) }),
  }
  Object.assign(window, screen === 'app-layout' ? { appLayoutFixture: fixture } : { motionFixture: fixture })
  if (searchHistory) Object.assign(window, { searchHistoryFixture: searchHistory })
} else if (screen === 'candidate-interviews') {
  // The candidate's Interviews page inside the app layout, over the fake host
  // in `candidateInterviewsBackend.ts`. `?path=` is the first route (default
  // the page); `?empty=1` holds nothing. No Cloud, room or device is touched.
  const { candidateInterviewsBackend } = await import('./candidateInterviewsBackend')
  const backend = candidateInterviewsBackend({ empty: params.get('empty') === '1', theme: params.get('theme') === 'dark' ? 'dark' : 'light' })
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', { value: { unregisterListener: backend.unregisterListener } })
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: backend.invoke, transformCallback: backend.transformCallback, unregisterCallback: backend.unregisterCallback,
  } })
  const { useProfiles } = await import('@/composables/useProfiles')
  await useProfiles().initialize()
  const { default: AppLayout } = await import('@/layouts/AppLayout.vue')
  const placeholder = (text: string) => ({ render: () => h('p', text) })
  const router = createRouter({ history: createMemoryHistory(), routes: [
    { path: '/my-interviews', name: 'candidate-interviews', component: () => import('@/pages/interviews/Mine.vue') },
    { path: '/home', component: placeholder('Home route') },
    { path: '/interview-room/:id', component: placeholder('Interview lobby') },
    { path: '/panel/:id', component: placeholder('Panel seat') },
    { path: '/:pathMatch(.*)*', component: placeholder('Elsewhere') },
  ] })
  await router.push(params.get('path') ?? '/my-interviews')
  createApp({ render: () => h(AppLayout, null, { default: () => h(RouterView) }) }).use(i18n).use(router).mount('#app')
  Object.assign(window, { candidateInterviewsFixture: {
    path: () => router.currentRoute.value.fullPath,
    unexpected: backend.unexpected,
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
  // The app shell's own phone marker, which the page lays itself out by.
  const { usePhoneShell } = await import('@/composables/usePhoneLayout')
  createApp({
    setup: () => {
      const phone = usePhoneShell()
      return () => h('div', { class: 'p-4 sm:p-6', 'data-phone-shell': phone.value || undefined }, [h(RouterView)])
    },
  }).use(i18n).use(router).mount('#app')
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
    { path: '/learning/notebook', name: 'learner-notebook', component: () => import('@/pages/learn/LearnerNotebook.vue') },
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
    { path: '/learning/notebook', name: 'learner-notebook', component: () => import('@/pages/learn/LearnerNotebook.vue') },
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
} else if (screen === 'chat-connection') {
  const withSmall = params.get('small') !== '0'
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    transformCallback: () => 1,
    unregisterCallback: () => {},
    invoke: async (command: string) => {
      if (command === 'chat_preview_models') {
        return withSmall
          ? { models: ['claude-opus-5-5', 'claude-haiku-5-5', 'claude-sonnet-5-5'], suggested: 'claude-haiku-5-5' }
          : { models: ['claude-opus-5-5', 'claude-sonnet-5-5'], suggested: null }
      }
      return null
    },
  } })
  const { default: ChatConnectionForm } = await import('@/components/chat/ChatConnectionForm.vue')
  createApp({
    render: () => h('div', { class: 'min-h-dvh bg-background p-4 text-foreground sm:p-6' }, [
      h('div', { class: 'mx-auto max-w-md rounded-xl border border-border bg-card p-5' }, [
        h(ChatConnectionForm),
      ]),
    ]),
  }).use(i18n).mount('#app')
} else if (screen === 'omni-history') {
  // The search palette with remembered rows over an in-memory history store.
  const { omniHistoryBackend } = await import('./omniHistoryBackend')
  const backend = omniHistoryBackend()
  Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {
    invoke: backend.invoke, transformCallback: () => 1, unregisterCallback: () => {},
  } })
  Object.assign(window, { omniHistory: backend })
  const { default: OmniHistoryFixture } = await import('./OmniHistoryFixture.vue')
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }] })
  await router.push('/')
  createApp(OmniHistoryFixture).use(i18n).use(router).mount('#app')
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
  // tutoring; `?calendar=native` gives the candidate a device calendar to allow; `?checks=true` starts the candidate's integrity check; `?choicesPending=true` leaves
  // everyone but this device without choices until `callFixture.consent` delivers them; `?people=<n>` the people in the call (this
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
    choicesPending: params.get('choicesPending') === 'true',
    theme: params.get('theme') === 'dark' ? 'dark' : 'light',
    calendar: params.get('calendar') === 'native' ? 'native' : 'file',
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
  // Resolve first: an object push ignores a query written into `path`.
  const target = router.resolve(path)
  await router.push({ path: target.path, query: target.query, state: { back: '/previous' } })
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
    setAudio: backend.room.setAudio,
    consent: backend.room.consent,
    sentConsent: backend.sentConsent,
    endRoom: backend.room.end,
    navigate: (path: string) => router.push(path),
  } })
} else if (screen === 'confirm-dialog') {
  const { default: ConfirmDialogFixture } = await import('./ConfirmDialogFixture.vue')
  createApp(ConfirmDialogFixture).use(i18n).mount('#app')
} else if (screen === 'lock') {
  // The lock screen App.vue shows while a profile locks; `?lock=failed` the
  // state after cleanup failed, with its retry button.
  const { default: AppLockScreen } = await import('@/components/auth/AppLockScreen.vue')
  const state = params.get('lock') === 'failed' ? 'failed' : 'locking'
  const profiles = onboardingCommand('list_profiles')?.value as import('@/types').ProfileSummary[] | undefined
  createApp({ render: () => h(AppLockScreen, { state, profiles }) }).use(i18n).mount('#app')
} else if (screen === 'startup') {
  // The startup screen App.vue shows until the boot route is resolved.
  const { default: AppStartupStatus } = await import('@/components/auth/AppStartupStatus.vue')
  createApp(AppStartupStatus).use(i18n).mount('#app')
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
  const { default: ProfileSelect } = await import('@/pages/ProfileSelect.vue')
  Object.assign(window, { onboardingFixture: { calls: onboardingCalls, path: () => router.currentRoute.value.path } })
  const root = screen === 'onboarding'
    ? { render: () => h(BlankLayout, null, { default: () => h(Onboarding) }) }
    : screen === 'profiles'
    ? { render: () => h(BlankLayout, null, { default: () => h(ProfileSelect) }) }
    : screen === 'home'
    ? { render: () => h(BlankLayout, null, { default: () => h('div', { class: 'p-6' }, [h(RouterView)]) }) }
    : Fixture
  createApp(root).use(i18n).use(router).mount('#app')
}
