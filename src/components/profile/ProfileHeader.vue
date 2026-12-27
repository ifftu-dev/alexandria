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
  <div class="ph-card border border-border">
    <!-- Banner -->
    <div class="ph-banner">
      <FolioArtworkSvg :seed="bannerSeed" aspect="banner" />
    </div>

    <!-- Avatar + identity -->
    <div class="px-4 pb-4 sm:px-6 sm:pb-5">
      <div class="flex"
        :class="avatar && visibility === 'public' ? '-mt-9 mb-3' : 'pt-4'">
        <div v-if="avatar && visibility === 'public'" class="ph-avatar-wrap">
          <ProfileAvatar
            :avatar="avatar"
            :fallback-name="name"
            :color="color ?? '#4f46e5'"
            :seed="bannerSeed"
            :size="72"
          />
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <h1 class="ph-name min-w-0 wrap-anywhere">{{ name }}</h1>
        <span v-if="isOwn && visibility === 'private'" class="ph-vis ph-vis--private">
          <svg class="size-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/></svg>
          {{ $t('profile.header.private') }}
        </span>
        <span v-else-if="isOwn && visibility === 'public'" class="ph-vis ph-vis--public">
          <svg class="size-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4" ry="9"/><path d="M3 12h18"/></svg>
          {{ $t('profile.header.public') }}
        </span>
      </div>
      <p v-if="profile.username" class="mt-0.5 flex flex-wrap wrap-anywhere items-center gap-1.5 text-sm font-medium text-primary">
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

      <p v-if="profile.bio" class="mt-3 max-w-prose wrap-anywhere text-sm text-foreground/85">
        {{ profile.bio }}
      </p>

      <div v-if="$slots.actions" class="mt-4 flex flex-wrap items-center gap-2">
        <slot name="actions" />
      </div>

      <details class="mt-3">
        <summary class="cursor-pointer text-xs text-muted-foreground hover:text-foreground">
          {{ $t('common.advanced.toggle') }}
        </summary>
        <div class="mt-1.5 text-xs text-muted-foreground">
          <span class="me-1">{{ $t('profile.header.publicId') }}</span>
          <button
            class="inline-flex max-w-full items-center gap-1 hover:text-foreground"
            :title="profile.did"
            @click="copyDid"
          >
            <span class="min-w-0 max-w-[16rem] truncate font-mono">{{ profile.did }}</span>
            <span>{{ copied ? $t('common.actions.copied') : '⧉' }}</span>
          </button>
        </div>
      </details>
    </div>
    <div v-if="$slots.footer" class="border-t border-border bg-muted/30 px-4 py-3 sm:px-6">
      <slot name="footer" />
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
  height: clamp(5rem, 16vw, 8rem);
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
  font-size: clamp(1.5rem, 4vw, 1.875rem);
  line-height: var(--display-leading, 1.25);
  color: var(--app-foreground);
}
.ph-vis {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  font-size: 0.75rem;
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
