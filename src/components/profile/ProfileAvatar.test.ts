import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'

import type { Avatar } from '@/types'
import { characterSeed, CREATURES } from '@/utils/characterAvatar'
import CharacterArtworkSvg from './CharacterArtworkSvg.vue'
import FolioArtworkSvg from './FolioArtworkSvg.vue'
import ProfileAvatar from './ProfileAvatar.vue'

const show = (avatar: Avatar, props = {}) => mount(ProfileAvatar, { props: { avatar, fallbackName: 'Asha', color: '#4f46e5', ...props } })

it('draws a stored character, and each creature differently', () => {
  const drawings = CREATURES.map((_, creature) => {
    const avatar = show({ kind: 'folio', value: { seed: characterSeed({ creature, sky: 0, coat: 0, touch: 0 }) } })
    expect(avatar.findComponent(CharacterArtworkSvg).exists()).toBe(true)
    expect(avatar.findComponent(FolioArtworkSvg).exists()).toBe(false)
    return avatar.html()
  })
  expect(new Set(drawings).size).toBe(CREATURES.length)
})

it('draws Folio artwork for Folio seeds and for character seeds it does not know', () => {
  for (const seed of ['ax-0123456789abcdef', 'char-v2-0-0-0-0', 'char-v1-9-0-0-0']) {
    const avatar = show({ kind: 'folio', value: { seed } })
    expect(avatar.findComponent(FolioArtworkSvg).props('seed')).toBe(seed)
    expect(avatar.findComponent(CharacterArtworkSvg).exists()).toBe(false)
  }
})

it('never turns a name or an id into a character, and keeps emoji', () => {
  expect(show({ kind: 'identicon' }, { fallbackName: 'char-v1-0-0-0-0', seed: 'char-v1-0-0-0-0' }).findComponent(CharacterArtworkSvg).exists()).toBe(false)
  expect(show({ kind: 'emoji', value: '🦊' }).text()).toBe('🦊')
})
