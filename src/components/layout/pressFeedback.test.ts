import { flushPromises, mount } from '@vue/test-utils'
import { computed, ref } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { expect, test, vi } from 'vitest'
import { i18n } from '@/i18n'
import MobileTabBar from './MobileTabBar.vue'

const mode = ref<'learner' | 'instructor'>('learner')
vi.mock('@/composables/useMode', () => ({
  useMode: () => ({ mode: computed(() => mode.value), canSwitchModes: computed(() => true), setMode: async (next: 'learner' | 'instructor') => { mode.value = next } }),
}))

async function routerAt(path: string) {
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }] })
  await router.push(path)
  return router
}

test('instructor phone navigation links the course list, queue and teaching team', async () => {
  mode.value = 'instructor'
  const router = await routerAt('/instructor/review/attempt?course=course')
  const bar = mount(MobileTabBar, { global: { plugins: [i18n, router] } })
  const tabs = bar.findAll('button')
  expect(tabs.map(tab => tab.text())).toEqual(['Courses', 'Inbox', 'Team'])
  expect(tabs[1]!.attributes('aria-current')).toBe('page')
  await tabs[2]!.trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/instructor/team')
  bar.unmount()
  mode.value = 'learner'
})
