// The commands that are there on every page. Pages add their own with
// `provideCommands`.

import { computed } from 'vue'
import { useRouter } from 'vue-router'
import { i18n } from '@/i18n'
import type { MessageKey } from '@/i18n/keys'
import { useChatEntry } from '@/composables/useDisplayChoices'
import { COMMAND_ICONS, named, provideCommands, type Command } from '@/composables/useCommands'
import { canDispatch, useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { useMotion, type MotionPreference } from '@/composables/useMotion'
import { getDestination, type NavDestinationId } from '@/composables/useNavigationLayout'
import { useOmniSearch } from '@/composables/useOmniSearch'
import { usePlatform } from '@/composables/usePlatform'
import { usePhoneShell } from '@/composables/usePhoneLayout'
import { useTheme } from '@/composables/useTheme'
import { useWorkspace } from '@/composables/useWorkspace'
import { hasRouteRight } from '@/router/routeRights'
import { WORKSPACES } from '@/workspaces/registry'

export function useAppCommands(): void {
  const { t } = i18n.global
  const router = useRouter()
  const { dispatchAction } = useKeyboardShortcuts()
  const { resumable } = useOmniSearch()
  const { added } = useWorkspace()
  const { theme, setTheme } = useTheme()
  const motion = useMotion()
  const chatEntry = useChatEntry()
  const { isMobilePlatform } = usePlatform()
  const phone = usePhoneShell()
  const sidebar = computed(() => !isMobilePlatform && !phone.value)

  const icon = (id: NavDestinationId) => getDestination(id)?.icon ?? ''
  /** One that its shortcut also runs, under the shortcut's own name. */
  const action = (id: string, group: string, symbol: string, ...also: MessageKey[]): Command | false => canDispatch(id) && ({
    id, group, icon: symbol, run: () => dispatchAction(id),
    ...named(`settings.personalization.shortcutNames.${id}` as MessageKey, ...also),
  })
  const page = (id: string, key: MessageKey, group: string, symbol: string, to: string): Command =>
    ({ id, group, icon: symbol, run: () => router.push(to), ...named(key) })

  provideCommands(() => {
    const learn = t(WORKSPACES.learn.nameKey)
    const teach = t(WORKSPACES.teach.nameKey)
    const family = t(WORKSPACES.family.nameKey)
    const hiring = t(WORKSPACES.hiring.nameKey)
    const settings = t('settings.nav.heading')
    const app = t('omni.app')
    const current = (on: boolean) => on ? t('omni.current') : undefined
    return [
      resumable.value.length > 0 && {
        id: 'resume', group: learn, icon: COMMAND_ICONS.resume, ...named('omni.do.resume'),
        run: {
          placeholder: t('omni.do.findCourse'),
          choices: () => resumable.value.map(({ course, progress }) => ({
            id: course.id,
            title: course.title,
            subtitle: progress?.next_element_title ?? undefined,
            cover: course,
            run: () => router.push({ name: 'learn', params: { id: course.id }, query: progress?.next_element_id ? { element: progress.next_element_id } : {} }),
          })),
        },
      },
      action('quick-note', learn, COMMAND_ICONS.note, 'omni.words.note'),
      page('notebook', 'omni.do.notebook', learn, COMMAND_ICONS.notebook, '/learning/notebook'),
      page('goals', 'omni.do.goals', learn, '', '/goals'),
      ...added.value.includes('teach') ? [
        hasRouteRight('author') && page('create-course', 'omni.do.createCourse', teach, COMMAND_ICONS.plus, '/instructor/composer/new'),
        hasRouteRight('teach') && page('my-courses', 'omni.do.myCourses', teach, icon('instructor-courses'), '/instructor/courses'),
        hasRouteRight('teach') && page('inbox', 'omni.do.inbox', teach, icon('instructor-inbox'), '/instructor/inbox'),
      ] : [],
      ...added.value.includes('family') && hasRouteRight('family') ? [
        page('children', 'omni.do.children', family, icon('guardian-children'), '/guardian?tab=notebooks'),
        page('planner', 'omni.do.planner', family, icon('guardian-family'), '/guardian?tab=planner'),
        page('progress', 'omni.do.progress', family, icon('guardian-progress'), '/guardian?tab=progress'),
        page('alerts', 'omni.do.alerts', family, icon('guardian-alerts'), '/guardian?tab=alerts'),
      ] : [],
      ...added.value.includes('hiring') ? [
        page('interviews', 'omni.do.interviews', hiring, icon('interviews'), '/interviews'),
        page('new-interview', 'omni.do.newInterview', hiring, COMMAND_ICONS.plus, '/interviews?new=1'),
      ] : [],
      {
        id: 'theme', group: settings, icon: COMMAND_ICONS.theme, ...named('omni.do.theme', 'omni.words.theme'),
        run: {
          placeholder: t('omni.do.filter'),
          choices: () => (['light', 'dark', 'system'] as const).map(id => ({
            id, title: t(`nav.theme.${id}`), subtitle: current(theme.value === id), icon: COMMAND_ICONS[id], run: () => setTheme(id),
          })),
        },
      },
      {
        id: 'motion', group: settings, icon: COMMAND_ICONS.motion, ...named('omni.do.motion', 'omni.words.motion'),
        run: {
          placeholder: t('omni.do.filter'),
          choices: () => (['system', 'reduced', 'off'] satisfies MotionPreference[]).map(id => ({
            id, title: t(`settings.motion.${id}`), subtitle: current(motion.preference.value === id), icon: COMMAND_ICONS.motion, run: () => motion.setPreference(id),
          })),
        },
      },
      page('edit-shortcuts', 'omni.do.editShortcuts', settings, COMMAND_ICONS.keys, '/settings/personalization?group=input'),
      page('settings', 'settings.personalization.shortcutNames.settings', app, icon('settings'), '/settings'),
      action('shortcuts-help', app, COMMAND_ICONS.keys),
      action('find', app, COMMAND_ICONS.find),
      action('nav-back', app, COMMAND_ICONS.back),
      action('nav-forward', app, COMMAND_ICONS.forward),
      sidebar.value && action('toggle-sidebar', app, COMMAND_ICONS.sidebar),
      chatEntry.value !== 'hidden' && action('toggle-chat', app, icon('discussions')),
      added.value.length > 1 && action('next-workspace', app, 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z'),
      action('switch-profile', app, COMMAND_ICONS.lock, 'omni.words.lock'),
    ]
  }, 'app')
}
