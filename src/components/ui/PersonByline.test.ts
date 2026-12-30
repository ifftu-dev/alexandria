import { mount } from '@vue/test-utils'
import { nextTick, ref } from 'vue'
import { expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import PersonByline from './PersonByline.vue'
import ProfileAvatar from '@/components/profile/ProfileAvatar.vue'
import ProfileHeader from '@/components/profile/ProfileHeader.vue'

const activeIdentity = ref<{ visibility: string } | null>(null)
const activeProfile = ref({
  id: 'local-id', display_name: 'Ada', color: '#123456',
  avatar: { kind: 'emoji' as const, value: '🦉' },
})
vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({ activeIdentity, activeProfile }),
  onProfileLocked: vi.fn(), onProfileReady: vi.fn(),
}))
vi.mock('@/composables/usePresence', () => ({ usePresence: () => ({}) }))
vi.mock('vue-router', () => ({ useRouter: () => ({}) }))
const global = { plugins: [i18n] }
const lead = { did: 'did:key:example', display_name: 'Ada' }

it('shows the current profile artwork only on its own public teaching credit', async () => {
  const card = mount(PersonByline, { props: { lead, teaching: true, self: true }, global })
  expect(card.findComponent(ProfileAvatar).exists()).toBe(false)
  activeIdentity.value = { visibility: 'public' }
  await nextTick()
  expect(card.getComponent(ProfileAvatar).props()).toMatchObject({ seed: 'local-id', color: '#123456' })
  expect(card.text()).toContain('🦉')
  activeProfile.value.avatar.value = '🌿'
  await nextTick()
  expect(card.text()).toContain('🌿')
  await card.setProps({ self: false })
  expect(card.findComponent(ProfileAvatar).exists()).toBe(false)
  activeIdentity.value.visibility = 'private'
  await card.setProps({ self: true })
  expect(card.findComponent(ProfileAvatar).exists()).toBe(false)
  card.unmount()
})

it('never substitutes DID artwork when profile visibility or artwork is missing', async () => {
  const profile = { ...lead, username: null, bio: null, avatar_cid: null }
  const header = mount(ProfileHeader, { props: { profile }, global })
  expect(header.findComponent(ProfileAvatar).exists()).toBe(false)
  await header.setProps({ avatar: activeProfile.value.avatar, visibility: 'private' })
  expect(header.findComponent(ProfileAvatar).exists()).toBe(false)
  await header.setProps({ visibility: 'public' })
  expect(header.findComponent(ProfileAvatar).exists()).toBe(true)
  header.unmount()
})
