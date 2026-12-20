<script setup lang="ts">
interface Props {
  name: string
  initials: string
  videoSrc?: string | null
  connected?: boolean
  speaking?: boolean
  muted?: boolean
  self?: boolean
  label?: string
  compact?: boolean
}

withDefaults(defineProps<Props>(), {
  videoSrc: null,
  connected: true,
  muted: false,
  self: false,
  label: '',
  compact: false,
})
</script>

<template>
  <article
    class="@container group relative isolate aspect-video overflow-hidden border border-border bg-black shadow-sm"
    :class="[compact ? 'rounded-(--radius)' : 'rounded-(--radius-lg)', { speaking }]"
  >
    <slot name="video">
      <img
        v-if="videoSrc"
        :src="videoSrc"
        :alt="name"
        class="absolute inset-0 h-full w-full object-contain"
      />
      <div v-else class="absolute inset-0 grid place-items-center bg-gradient-to-br from-muted/90 to-background">
        <div class="flex h-16 w-16 items-center justify-center rounded-full border border-border bg-card text-xl font-semibold text-foreground shadow-sm @max-3xs:h-9 @max-3xs:w-9 @max-3xs:text-sm @max-[7.5rem]:h-7 @max-[7.5rem]:w-7 @max-[7.5rem]:text-xs">
          {{ initials }}
        </div>
      </div>
    </slot>

    <!-- A small tile (a phone's strip or inset) keeps one short line, so the name never climbs over the face. -->
    <div class="absolute inset-x-0 bottom-0 flex items-end justify-between gap-2 bg-gradient-to-t from-black/75 via-black/20 to-transparent px-3 pb-3 pt-10 @max-3xs:gap-1 @max-3xs:px-1.5 @max-3xs:pb-1 @max-3xs:pt-4">
      <div class="min-w-0">
        <div class="flex items-center gap-1.5">
          <span class="h-1.5 w-1.5 shrink-0 rounded-full" :class="connected ? 'bg-success' : 'bg-warning'" />
          <p class="truncate text-xs font-semibold text-white @max-[7.5rem]:sr-only">{{ name }}</p>
          <span v-if="self" class="text-xs text-white/75 @max-3xs:hidden">{{ $t('interviews.live.you') }}</span>
        </div>
        <p v-if="label" class="mt-0.5 truncate text-xs text-white/75 @max-3xs:hidden">{{ label }}</p>
      </div>
      <div
        class="grid h-7 w-7 shrink-0 place-items-center rounded-full bg-destructive text-error-foreground backdrop-blur-sm @max-3xs:h-5 @max-3xs:w-5"
        v-if="muted"
        role="img"
        :aria-label="$t('tutoring.pip.micOff')"
        :title="$t('tutoring.pip.micOff')"
      >
        <svg aria-hidden="true" class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
          <path stroke-linecap="round" d="M4 4l16 16M9 9v3.75a3 3 0 004.4 2.65M15 10.5v-6a3 3 0 00-5.6-1.5M6 11.25v1.5a6 6 0 009.5 4.87M18 11.25v1.5a6 6 0 01-.6 2.62M12 18.75v3.75m-3.75 0h7.5" />
        </svg>
      </div>
    </div>
  </article>
</template>

<style scoped>
.speaking {
  outline: 2px solid var(--app-success);
  outline-offset: -2px;
}
</style>
