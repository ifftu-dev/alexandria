<script setup lang="ts">
import { computed } from 'vue'

import type { Avatar } from '@/types'
import { avatarCharacter } from '@/utils/characterAvatar'
import { resolveAvatarSeed } from '@/utils/profileAvatar'

import CharacterArtworkSvg from './CharacterArtworkSvg.vue'
import FolioArtworkSvg from './FolioArtworkSvg.vue'

interface Props {
  avatar: Avatar
  /** Display name fallback for seeds & accessible labeling. */
  fallbackName: string
  /** Background color (CSS hex) for emoji avatars. */
  color: string
  /** Stable identifier (profile id or DID) used when avatar has no explicit seed. */
  seed?: string
  /** Avatar diameter in pixels. */
  size?: number
}

const props = withDefaults(defineProps<Props>(), {
  seed: '',
  size: 96,
})

const showEmoji = computed(() => props.avatar.kind === 'emoji' && props.avatar.value !== '🙂')
const character = computed(() => avatarCharacter(props.avatar))
const effectiveSeed = computed(() =>
  resolveAvatarSeed(props.avatar, props.seed || props.fallbackName || 'alexandria'),
)
const fontSize = computed(() => `${Math.round(props.size * 0.44)}px`)
const showGrain = computed(() => props.size >= 40)
</script>

<template>
  <div
    class="profile-avatar rounded-full flex items-center justify-center select-none overflow-hidden border border-border/40 shadow-sm shrink-0"
    :style="{
      width: `${size}px`,
      height: `${size}px`,
      backgroundColor: showEmoji ? color : undefined,
      fontSize,
    }"
  >
    <span v-if="showEmoji && avatar.kind === 'emoji'" class="leading-none">{{ avatar.value }}</span>
    <CharacterArtworkSvg v-else-if="character" :character="character" />
    <FolioArtworkSvg v-else :seed="effectiveSeed" aspect="square" :grain="showGrain" />
  </div>
</template>

<style scoped>
.profile-avatar {
  box-shadow: 0 2px 8px rgb(0 0 0 / 0.14), inset 0 1px 0 rgb(255 255 255 / 0.3);
}
</style>
