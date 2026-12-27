<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Avatar, PublicProfile } from '@/types'
import { resolveAvatarSeed } from '@/utils/profileAvatar'

import FolioArtworkSvg from './FolioArtworkSvg.vue'
import ProfileAvatar from './ProfileAvatar.vue'

const { t } = useI18n()

const props = defineProps<{
  profile: PublicProfile
  /** Optional local profile avatar (e.g. own profile's shuffled Folio seed). */
  avatar?: Avatar
  avatarSeed?: string
  /** Accent fallback color for custom emoji avatars. */
  color?: string
  /** Viewing your own profile — shows visibility + edit affordances. */
  isOwn?: boolean
  /** Own profile only: "public" | "private". */
  visibility?: string | null
  /** Username registry standing: 'anchored' (Cardano-verified),
   *  'receipted' (relay countersigned), or null/undefined (bare). */
  registry?: 'anchored' | 'receipted' | null
}>()

defineEmits<{ edit: [] }>()

const name = computed(
  () => props.profile.display_name || props.profile.username || t('profile.unnamed'),
)
const bannerSeed = computed(() =>
  props.visibility === 'public' && props.avatar
    ? resolveAvatarSeed(props.avatar, props.avatarSeed || props.profile.did)
    : 'alexandria',
)

const copied = defineModel<boolean>('copied', { default: false })
async function copyDid() {
  try {
    await navigator.clipboard.writeText(props.profile.did)
    copied.value = true
    setTimeout(() => (copied.value = false), 1500)
  } catch {
    // Clipboard unavailable (e.g. webview restrictions) — ignore.
  }
}
</script>

<template>
  <div class="ph-card">
    <!-- Banner -->
    <div class="ph-banner">
      <FolioArtworkSvg :seed="bannerSeed" aspect="banner" />
    </div>

    <!-- Avatar + identity -->
    <div class="px-5 pb-5">
      <div class="mb-3 flex items-end justify-between gap-2"
        :class="[avatar && visibility === 'public' ? '-mt-9' : 'pt-4', { 'max-sm:flex-wrap': $slots.actions }]">
        <div v-if="avatar && visibility === 'public'" class="ph-avatar-wrap">
          <ProfileAvatar
            :avatar="avatar"
            :fallback-name="name"
            :color="color ?? '#4f46e5'"
            :seed="bannerSeed"
            :size="72"
          />
        </div>
        <div class="flex flex-wrap items-center justify-end gap-2" :class="{ 'max-sm:w-full max-sm:justify-start': $slots.actions }">
          <span v-if="isOwn && visibility === 'private'" class="ph-vis ph-vis--private">
            🔒 {{ $t('profile.header.private') }}
          </span>
          <span v-else-if="isOwn && visibility === 'public'" class="ph-vis ph-vis--public">
            🌐 {{ $t('profile.header.public') }}
          </span>
          <slot name="actions" />
        </div>
      </div>

      <h1 class="ph-name">{{ name }}</h1>
      <p v-if="profile.username" class="mt-0.5 flex items-center gap-1.5 text-sm font-medium text-primary">
        @{{ profile.username }}
        <span
          v-if="registry === 'anchored'"
          class="ph-reg ph-reg--anchored"
          :title="$t('profile.header.verifiedHint')"
        >⛓ {{ $t('profile.header.verified') }}</span>
        <span
          v-else-if="registry === 'receipted'"
          class="ph-reg ph-reg--receipted"
          :title="$t('profile.header.registeredHint')"
        >✓ {{ $t('profile.header.registered') }}</span>
      </p>

      <p v-if="profile.bio" class="mt-3 max-w-prose text-sm text-foreground/85">
        {{ profile.bio }}
      </p>

      <details class="mt-3">
        <summary class="cursor-pointer text-[0.65rem] text-muted-foreground hover:text-foreground">
          {{ $t('common.advanced.toggle') }}
        </summary>
        <div class="mt-1.5 text-[0.65rem] text-muted-foreground">
          <span class="me-1">{{ $t('profile.header.publicId') }}</span>
          <button
            class="inline-flex items-center gap-1 hover:text-foreground"
            :title="profile.did"
            @click="copyDid"
          >
            <span class="max-w-[16rem] truncate font-mono">{{ profile.did }}</span>
            <span>{{ copied ? $t('common.actions.copied') : '⧉' }}</span>
          </button>
        </div>
      </details>
    </div>
  </div>
</template>

<style scoped>
.ph-card {
  border-radius: 1rem;
  background: var(--app-card);
  box-shadow: 0 1px 3px rgb(0 0 0 / 8%);
  overflow: hidden;
}
.ph-banner {
  height: 6rem;
  overflow: hidden;
}
.ph-avatar-wrap {
  position: relative;
  border-radius: 9999px;
  border: 3px solid var(--app-card);
  background: var(--app-card);
  box-shadow: 0 4px 12px rgb(0 0 0 / 0.14);
}
.ph-name {
  font-family: var(--font-display);
  font-size: 1.45rem;
  line-height: var(--display-leading, 1.25);
  color: var(--app-foreground);
}
.ph-vis {
  font-size: 0.68rem;
  font-weight: 600;
  padding: 0.2rem 0.6rem;
  border-radius: 999px;
}
.ph-vis--public {
  background: color-mix(in srgb, var(--app-success) 15%, transparent);
  color: var(--app-success-text);
}
.ph-vis--private {
  background: color-mix(in srgb, var(--app-warning) 18%, transparent);
  color: var(--app-warning-text);
}
.ph-reg {
  font-size: 0.6rem;
  font-weight: 700;
  padding: 0.1rem 0.45rem;
  border-radius: 999px;
}
.ph-reg--anchored {
  background: color-mix(in srgb, var(--app-primary) 16%, transparent);
  color: var(--app-primary-ink);
}
.ph-reg--receipted {
  background: color-mix(in srgb, var(--app-success) 14%, transparent);
  color: var(--app-success-text);
}
</style>
