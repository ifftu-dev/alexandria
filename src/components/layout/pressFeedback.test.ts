import { flushPromises, mount } from '@vue/test-utils'
import { computed, ref } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { expect, test, vi } from 'vitest'
import { i18n } from '@/i18n'
import { useWorkspace } from '@/composables/useWorkspace'
import MobileTabBar from './MobileTabBar.vue'
import More from '@/pages/More.vue'

vi.mock('@/composables/useWorkspace', () => {
  const current = ref<'learn' | 'teach'>('teach')
  return { useWorkspace: () => ({
    current,
    added: computed(() => ['learn', 'teach']),
    extras: computed(() => ['teach']),
    isAdded: (id: string) => id === 'learn' || id === 'teach',
    open: (id: 'learn' | 'teach') => { current.value = id },
  }) }
})
vi.mock('@/composables/useWorkspacePending', () => ({
  useWorkspacePending: () => ({ counts: ref({ learn: 0, teach: 4, family: 0, hiring: 0 }) }),
  useLivePendingCounts: () => {},
}))

async function routerAt(path: string) {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }],
  })
  await router.push(path)
  return router
}

test('Teach on a phone shows Learn, Dashboard, Courses, Inbox, More; Inbox is active on a review; Team is under More; Learn goes back', async () => {
  const router = await routerAt('/instructor/review/attempt?course=course')
  const bar = mount(MobileTabBar, { global: { plugins: [i18n, router] } })
  const tabs = bar.findAll('button')
  expect(tabs.map((tab) => tab.text())).toEqual(['Learn', 'Dashboard', 'Courses', 'Inbox', 'More'])
  expect(tabs[3]!.attributes('aria-current')).toBe('page')

  await tabs[4]!.trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/more')

  const more = mount(More, { global: { plugins: [i18n, router] } })
  const teamCard = more.get('[data-testid="more-card-instructor-team"]')
  await teamCard.trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/instructor/team')

  await bar.findAll('button')[0]!.trigger('click')
  await flushPromises()
  expect(useWorkspace().current.value).toBe('learn')
  expect(router.currentRoute.value.path).toBe('/home')
  expect(more.get('[data-testid="more-workspace-teach"]').text()).toContain('4 waiting')

  more.unmount()
  bar.unmount()
})
