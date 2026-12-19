<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

import type { ProfileSummary } from '@/types'
import { folioPalette, folioSerial, resolveAvatarSeed } from '@/utils/profileAvatar'

import FolioArtworkSvg from './FolioArtworkSvg.vue'

const { t } = useI18n()

interface Props {
  profile: ProfileSummary
  selected?: boolean
}

const props = withDefaults(defineProps<Props>(), {
  selected: false,
})

defineEmits<{
  select: [id: string]
}>()

const seed = computed(() => resolveAvatarSeed(props.profile.avatar, props.profile.id))
const serial = computed(() => folioSerial(seed.value))
const ringColor = computed(() => folioPalette(seed.value).accent || props.profile.color)
const customEmoji = computed(() =>
  props.profile.avatar.kind === 'emoji' && props.profile.avatar.value !== '🙂'
    ? props.profile.avatar.value
    : null,
)

const lastSeen = computed(() => {
  const stamp = props.profile.last_unlocked_at
  if (!stamp) return t('profile.tile.neverOpened')
  const then = new Date(stamp).getTime()
  if (Number.isNaN(then)) return ''
  const seconds = (Date.now() - then) / 1000
  if (seconds < 60) return t('profile.tile.justNow')
  if (seconds < 3600) {
    const m = Math.floor(seconds / 60)
    return t('profile.tile.minAgo', { count: m }, m)
  }
  if (seconds < 86400) {
    const h = Math.floor(seconds / 3600)
    return t('profile.tile.hrAgo', { count: h }, h)
  }
  if (seconds < 86400 * 7) {
    const d = Math.floor(seconds / 86400)
    return t('profile.tile.daysAgo', { count: d }, d)
  }
  return new Date(stamp).toLocaleDateString()
})

const meta = computed(() =>
  props.profile.local_child ? t('profile.tile.childMeta', { when: lastSeen.value }) : lastSeen.value,
)
</script>

<template>
  <button
    type="button"
    class="wallet-tile pressable"
    :class="{ 'wallet-tile--sel': selected }"
    :style="{ '--ring': ringColor } as Record<string, string>"
    :aria-pressed="selected"
    @click="$emit('select', profile.id)"
  >
    <span class="wallet-tile__disc" aria-hidden="true">
      <FolioArtworkSvg :seed="seed" aspect="square" />
      <span v-if="customEmoji" class="wallet-tile__emoji">{{ customEmoji }}</span>
      <span class="wallet-tile__serial">#{{ serial }}</span>
    </span>
    <span class="wallet-tile__name">{{ profile.display_name }}</span>
    <span class="wallet-tile__meta">{{ meta }}</span>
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
.wallet-tile:hover { translate: 0 -3px; }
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
.wallet-tile:hover .wallet-tile__disc,
.wallet-tile--sel .wallet-tile__disc {
  box-shadow:
    0 0 0 3px var(--app-background),
    0 0 0 6px var(--ring),
    0 14px 32px -10px rgb(0 0 0 / 0.5);
}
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
  background: rgb(0 0 0 / 0.32);
  backdrop-filter: blur(6px);
  color: #fff;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 9px;
  font-weight: 600;
}
.wallet-tile__name {
  max-width: 100%;
  margin-top: 0.875rem;
  overflow: hidden;
  color: var(--app-foreground);
  font-family: 'Libre Baskerville', 'DM Serif Display', Georgia, serif;
  font-size: 0.95rem;
  font-weight: 700;
  text-overflow: ellipsis;
  white-space: nowrap;
  pointer-events: none;
}
.wallet-tile__meta { margin-top: 0.125rem; font-size: 0.75rem; color: var(--app-muted-foreground); }
@media (max-width: 639px) {
  .wallet-tile { width: 6.25rem; }
  .wallet-tile__disc { width: 5.5rem; height: 5.5rem; }
  .wallet-tile__emoji { font-size: 2rem; }
  .wallet-tile__serial { bottom: 0.4rem; font-size: 8px; }
  .wallet-tile__name { margin-top: 0.625rem; font-size: 0.8125rem; }
  .wallet-tile__meta { font-size: 0.6875rem; }
}
</style>
