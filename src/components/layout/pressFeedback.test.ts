import { flushPromises, mount } from '@vue/test-utils'
import { computed, ref } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { expect, test, vi } from 'vitest'
import { i18n } from '@/i18n'
import MobileTabBar from './MobileTabBar.vue'
import More from '@/pages/More.vue'

const mode = ref<'learner' | 'instructor' | 'guardian'>('learner')
const isInstructor = ref(true)
const isParent = ref(false)

vi.mock('@/composables/useMode', () => ({
  useMode: () => ({
    mode: computed(() => mode.value),
    isInstructorMode: computed(() => mode.value === 'instructor'),
    isGuardianMode: computed(() => mode.value === 'guardian'),
    availableModes: computed(() => ['learner', 'instructor'] as const),
    canSwitchModes: computed(() => true),
    setMode: async (next: 'learner' | 'instructor' | 'guardian') => { mode.value = next },
  }),
}))

vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({
    isInstructor,
    isParent,
    staffCourses: ref([]),
  }),
}))

async function routerAt(path: string) {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }],
  })
  await router.push(path)
  return router
}

test('instructor phone navigation shows Dashboard, My Courses, Ask, Inbox, More; Inbox active on review; Team via More', async () => {
  mode.value = 'instructor'
  const router = await routerAt('/instructor/review/attempt?course=course')
  const bar = mount(MobileTabBar, { global: { plugins: [i18n, router] } })
  const tabs = bar.findAll('button')
  expect(tabs.map((tab) => tab.text())).toEqual(['Dashboard', 'My Courses', 'Ask', 'Inbox', 'More'])
  expect(tabs[3]!.attributes('aria-current')).toBe('page')

  await tabs[4]!.trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/more')

  const more = mount(More, { global: { plugins: [i18n, router] } })
  const teamCard = more.get('[data-testid="more-card-instructor-team"]')
  await teamCard.trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/instructor/team')

  more.unmount()
  bar.unmount()
  mode.value = 'learner'
})
