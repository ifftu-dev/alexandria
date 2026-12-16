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
</script>

<template>
  <button
    type="button"
    class="folio-tile group cursor-pointer relative flex flex-col justify-between overflow-hidden rounded-2xl text-start text-white transition-all duration-fast focus:outline-none focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:ring-offset-background"
    :class="
      selected
        ? 'ring-2 ring-offset-2 ring-offset-background scale-[1.03]'
        : 'hover:-translate-y-1 hover:scale-[1.02] active:scale-100'
    "
    :style="{ '--tw-ring-color': ringColor } as Record<string, string>"
    :aria-pressed="selected"
    @click="$emit('select', profile.id)"
  >
    <div class="folio-tile__bg" aria-hidden="true">
      <FolioArtworkSvg :seed="seed" aspect="card" />
    </div>

    <div class="folio-tile__top">
      <span class="folio-tile__brand">Alexandria</span>
      <span class="folio-tile__serial">#{{ serial }}</span>
    </div>

    <div v-if="customEmoji" class="folio-tile__emoji" aria-hidden="true">
      {{ customEmoji }}
    </div>

    <div class="folio-tile__bottom">
      <div class="folio-tile__name">{{ profile.display_name }}</div>
      <div class="folio-tile__meta">{{ lastSeen }}</div>
    </div>
  </button>
</template>

<style scoped>
.folio-tile {
  width: 156px;
  height: 184px;
  padding: 12px;
  border: 1px solid rgb(255 255 255 / 0.2);
  box-shadow:
    0 10px 24px rgb(0 0 0 / 0.18),
    inset 0 1px 0 rgb(255 255 255 / 0.38),
    inset 0 -1px 0 rgb(0 0 0 / 0.22);
}

.folio-tile__bg {
  position: absolute;
  inset: 0;
  z-index: 0;
}

.folio-tile__top,
.folio-tile__emoji,
.folio-tile__bottom {
  position: relative;
  z-index: 1;
}

.folio-tile__top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.folio-tile__brand {
  font-size: 9px;
  font-weight: 700;
  letter-spacing: 0.1em;
  text-transform: uppercase;
  opacity: 0.9;
  text-shadow: 0 1px 3px rgb(0 0 0 / 0.3);
}

.folio-tile__serial {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 9px;
  font-weight: 600;
  padding: 2px 6px;
  border-radius: 999px;
  background: rgb(0 0 0 / 0.26);
  backdrop-filter: blur(6px);
}

.folio-tile__emoji {
  align-self: center;
  font-size: 2.25rem;
  line-height: 1;
  filter: drop-shadow(0 3px 6px rgb(0 0 0 / 0.25));
}

.folio-tile__bottom {
  margin: -12px;
  padding: 26px 12px 11px;
  background: linear-gradient(to top, rgb(0 0 0 / 0.56), rgb(0 0 0 / 0.14) 72%, transparent);
}

.folio-tile__name {
  font-family: 'Libre Baskerville', 'DM Serif Display', Georgia, serif;
  font-size: 0.95rem;
  font-weight: 700;
  line-height: 1.2;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  text-shadow: 0 1px 4px rgb(0 0 0 / 0.4);
}

.folio-tile__meta {
  margin-top: 2px;
  font-size: 0.7rem;
  opacity: 0.88;
}
</style>
