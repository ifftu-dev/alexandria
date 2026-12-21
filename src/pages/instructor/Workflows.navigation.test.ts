import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import { createRouter, createWebHistory, RouterView } from 'vue-router'
import Workflows from './Workflows.vue'
import { ConfirmDialog } from '@/components/ui'
import en from '@/locales/en'

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: async () => [] }) }))

it('keeps a workflow draft when Back is cancelled and asks again before Forward', async () => {
  const workflowPath = '/instructor/workflows'
  const history = createWebHistory()
  const router = createRouter({ history, routes: [
    { path: workflowPath, component: Workflows },
    { path: '/left', component: { template: '<div />' } },
    { path: '/right', component: { template: '<div />' } },
  ] })
  await router.replace('/left')
  await router.push(workflowPath)
  await router.push('/right')
  router.back()
  await vi.waitFor(() => expect(router.currentRoute.value.path).toBe(workflowPath))
  const page = mount(RouterView, { global: {
    plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: { teleport: true },
  } })
  try {
    await flushPromises()
    await page.get('header button').trigger('click')
    await page.get('input').setValue('Unsaved workflow')

    window.history.back()
    const dialog = page.getComponent(ConfirmDialog)
    await vi.waitFor(() => expect(dialog.props('open')).toBe(true))
    expect(await router.push('/right')).toBeTruthy()
    dialog.vm.$emit('cancel')
    await vi.waitFor(() => expect(window.location.pathname).toBe(workflowPath))
    expect(router.currentRoute.value.path).toBe(workflowPath)
    expect(page.get('input').element.value).toBe('Unsaved workflow')

    window.history.forward()
    await vi.waitFor(() => expect(dialog.props('open')).toBe(true))
    dialog.vm.$emit('confirm')
    await vi.waitFor(() => expect(router.currentRoute.value.path).toBe('/right'))
    expect(window.location.pathname).toBe('/right')
  } finally {
    page.unmount()
    history.destroy()
  }
})
