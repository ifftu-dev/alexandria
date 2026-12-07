import { mount } from '@vue/test-utils'
import { expect, test } from 'vitest'
import AppTabs from './AppTabs.vue'

test('arrow keys, Home and End move focus and selection across the tabs, wrapping at the ends', async () => {
  const keys = [{ key: 'a', label: 'A' }, { key: 'b', label: 'B' }, { key: 'c', label: 'C' }]
  const tabs = mount(AppTabs, {
    attachTo: document.body,
    props: { modelValue: 'a', tabs: keys, 'onUpdate:modelValue': (key: string) => { void tabs.setProps({ modelValue: key }) } },
  })
  const buttons = () => tabs.findAll('[role="tab"]')
  await buttons()[0]!.trigger('keydown', { key: 'ArrowRight' })
  expect(document.activeElement).toBe(buttons()[1]!.element)
  await buttons()[1]!.trigger('keydown', { key: 'End' })
  expect(document.activeElement).toBe(buttons()[2]!.element)
  await buttons()[2]!.trigger('keydown', { key: 'ArrowRight' })
  expect(document.activeElement).toBe(buttons()[0]!.element)
  await buttons()[0]!.trigger('keydown', { key: 'ArrowLeft' })
  await buttons()[2]!.trigger('keydown', { key: 'Home' })
  expect(tabs.emitted('update:modelValue')).toEqual([['b'], ['c'], ['a'], ['c'], ['a']])
  expect(buttons().map(tab => tab.attributes('aria-selected'))).toEqual(['true', 'false', 'false'])
  tabs.unmount()
})

test('in a right-to-left layout the left arrow moves to the next tab', async () => {
  document.documentElement.dir = 'rtl'
  const tabs = mount(AppTabs, { attachTo: document.body, props: { modelValue: 'a', tabs: [{ key: 'a', label: 'A' }, { key: 'b', label: 'B' }] } })
  await tabs.findAll('[role="tab"]')[0]!.trigger('keydown', { key: 'ArrowLeft' })
  expect(tabs.emitted('update:modelValue')).toEqual([['b']])
  tabs.unmount()
  document.documentElement.dir = ''
})
