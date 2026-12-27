<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import type { ProfileSummary } from '@/types'
import { folioPalette, resolveAvatarSeed } from '@/utils/profileAvatar'

import FolioArtworkSvg from './FolioArtworkSvg.vue'
import ProfileAvatar from './ProfileAvatar.vue'
import { walletNumber } from './profilePicker'

const { t } = useI18n()

const props = defineProps<{ profile: ProfileSummary }>()

defineEmits<{
  select: [id: string]
}>()

const seed = computed(() => resolveAvatarSeed(props.profile.avatar, props.profile.id))
const number = computed(() => walletNumber(props.profile))
const ringColor = computed(() => folioPalette(seed.value).accent || props.profile.color)
const customEmoji = computed(() =>
  props.profile.avatar.kind === 'emoji' && props.profile.avatar.value !== '🙂'
    ? props.profile.avatar.value
    : null,
)
const label = computed(() =>
  [
    `${props.profile.display_name} #${number.value}`,
    props.profile.local_child && t('profile.tile.child'),
    props.profile.unlock_mode === 'adult_assisted' && t('profile.tile.assisted'),
  ]
    .filter(Boolean)
    .join(', '),
)
</script>

<template>
  <button
    type="button"
    class="wallet-tile pressable"
    :data-profile-id="profile.id"
    :style="{ '--ring': ringColor } as Record<string, string>"
    :aria-label="label"
    @click="$emit('select', profile.id)"
  >
    <span class="wallet-tile__disc" aria-hidden="true">
      <template v-if="customEmoji">
        <FolioArtworkSvg :seed="seed" aspect="square" />
        <span class="wallet-tile__emoji">{{ customEmoji }}</span>
      </template>
      <ProfileAvatar
        v-else
        class="wallet-tile__avatar"
        :avatar="profile.avatar"
        :fallback-name="profile.display_name"
        :color="profile.color"
        :seed="profile.id"
        :size="120"
      />
      <span class="wallet-tile__serial" dir="ltr">#{{ number }}</span>
    </span>
    <span class="wallet-tile__name">{{ profile.display_name }}</span>
    <span v-if="profile.local_child" class="wallet-tile__meta">{{ $t('profile.tile.child') }}</span>
  </button>
</template>

<style scoped>
.wallet-tile {
  display: flex;
  flex-direction: column;
  align-items: center;
  width: 8.5rem;
  padding: 0.25rem;
  border: 0;
  border-radius: 1rem;
  background: none;
  text-align: center;
  cursor: pointer;
}
.wallet-tile:focus-visible { outline: 2px solid var(--app-primary); outline-offset: 4px; }
.wallet-tile__disc {
  position: relative;
  display: grid;
  place-items: center;
  width: 7.5rem;
  height: 7.5rem;
  border-radius: 50%;
  overflow: hidden;
  box-shadow:
    0 0 0 3px var(--app-background),
    0 0 0 4.5px color-mix(in srgb, var(--ring) 70%, transparent),
    0 12px 28px -10px rgb(0 0 0 / 0.45);
  transition: box-shadow var(--duration-fast);
}
/* Touch browsers keep :hover on the last tapped tile, which would mark it after Back. */
@media (hover: hover) {
  .wallet-tile:hover { translate: 0 -3px; }
  .wallet-tile:hover .wallet-tile__disc {
    box-shadow:
      0 0 0 3px var(--app-background),
      0 0 0 6px var(--ring),
      0 14px 32px -10px rgb(0 0 0 / 0.5);
  }
}
/* The avatar sets its size inline; here the disc decides it. */
.wallet-tile__avatar { width: 100% !important; height: 100% !important; border: 0; box-shadow: none; }
.wallet-tile__disc > :deep(svg) { position: absolute; inset: 0; width: 100%; height: 100%; }
.wallet-tile__emoji {
  position: relative;
  font-size: 2.6rem;
  line-height: 1;
  filter: drop-shadow(0 3px 6px rgb(0 0 0 / 0.25));
}
.wallet-tile__serial {
  position: absolute;
  bottom: 0.6rem;
  left: 50%;
  transform: translateX(-50%);
  padding: 2px 6px;
  border-radius: 999px;
  background: rgb(21 22 41 / 0.72);
  color: #fff;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.6875rem;
  font-weight: 600;
}
.wallet-tile__name {
  max-width: 100%;
  margin-top: 0.875rem;
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
  overflow-wrap: anywhere;
  color: var(--app-foreground);
  font-family: var(--font-display);
  font-size: 1.05rem;
  font-weight: 700;
  line-height: var(--display-leading, 1.3);
  pointer-events: none;
}
.wallet-tile__meta { margin-top: 0.125rem; font-size: 0.8rem; color: var(--app-muted-foreground); }
@media (max-width: 899px) {
  .wallet-tile { width: 100%; }
  .wallet-tile__disc { width: clamp(86px, 27vw, 110px); height: clamp(86px, 27vw, 110px); }
  .wallet-tile__name { font-size: 1rem; }
}
</style>
