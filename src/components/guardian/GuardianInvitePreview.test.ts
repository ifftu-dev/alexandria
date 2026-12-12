import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'
import GuardianInvitePreview from './GuardianInvitePreview.vue'

it('shows the named learner and sample before the adult submits a code', () => {
  const code = Buffer.from(JSON.stringify({ child_did: 'did:peer:4zQmriver', display_name: 'Río' })).toString('base64url')
  const preview = mount(GuardianInvitePreview, { props: { code }, global: { mocks: { $t: (key: string) => key } } })
  expect(preview.text()).toContain('Río')
  expect(preview.text()).toContain('did:peer:4zQmriver')
  expect(preview.text()).toContain('learn.notebook.activeExample')
})
