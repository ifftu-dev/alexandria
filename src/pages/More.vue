<script setup lang="ts">
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import ModeSwitcher from '@/components/layout/ModeSwitcher.vue'
import { useNavigationLayout, type NavDestination } from '@/composables/useNavigationLayout'

const { t } = useI18n()
const router = useRouter()
const { moreDestinations, activeRole } = useNavigationLayout()

const FEATURED_IDS = new Set(['discussions', 'community'])
const TOOL_IDS = new Set(['credentials', 'notifications', 'settings'])

const featuredCards = computed<NavDestination[]>(() =>
  moreDestinations.value.filter((d) => FEATURED_IDS.has(d.id)),
)

const otherDestinations = computed<NavDestination[]>(() =>
  moreDestinations.value.filter((d) => !FEATURED_IDS.has(d.id) && !TOOL_IDS.has(d.id)),
)

const toolDestinations = computed<NavDestination[]>(() =>
  moreDestinations.value.filter((d) => TOOL_IDS.has(d.id)),
)

function go(path: string) {
  void router.push(path)
}
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-6 pb-8">
    <header class="flex flex-wrap items-start justify-between gap-3">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-foreground">{{ t('nav.more.title') }}</h1>
        <p class="mt-1 text-sm text-muted-foreground">{{ t('nav.more.subtitle') }}</p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <ModeSwitcher />
        <AppButton
          variant="outline"
          size="sm"
          data-testid="more-customize-btn"
          @click="go('/settings/personalization?group=navigation')"
        >
          {{ t('nav.more.customizeAction') }}
        </AppButton>
      </div>
    </header>

    <!-- Featured cards: Discussions & Community -->
    <section v-if="featuredCards.length > 0" class="space-y-3" data-testid="more-featured">
      <h2 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
        {{ t('nav.more.featured') }}
      </h2>
      <div class="grid gap-3 sm:grid-cols-2">
        <button
          v-for="item in featuredCards"
          :key="item.id"
          type="button"
          class="card pressable flex items-start gap-3.5 p-4 text-left transition-colors hover:border-primary/50"
          :data-testid="`more-card-${item.id}`"
          @click="go(item.path)"
        >
          <span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
            <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
              <path stroke-linecap="round" stroke-linejoin="round" :d="item.icon" />
            </svg>
          </span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-semibold text-foreground">{{ t(item.labelKey) }}</span>
            <span class="mt-0.5 block text-xs text-muted-foreground">{{ t(item.descKey) }}</span>
          </span>
        </button>
      </div>
    </section>

    <!-- Other destinations not pinned to the bottom bar -->
    <section v-if="otherDestinations.length > 0" class="space-y-3" data-testid="more-destinations">
      <h2 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
        {{ t('nav.more.destinations') }}
      </h2>
      <div class="grid gap-3 sm:grid-cols-2">
        <button
          v-for="item in otherDestinations"
          :key="item.id"
          type="button"
          class="card pressable flex items-start gap-3 p-3.5 text-left transition-colors hover:border-primary/50"
          :data-testid="`more-card-${item.id}`"
          @click="go(item.path)"
        >
          <span class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-muted text-foreground">
            <svg v-if="item.icon" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
              <path stroke-linecap="round" stroke-linejoin="round" :d="item.icon" />
            </svg>
            <svg v-else class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
              <circle cx="12" cy="12" r="8.25" />
              <circle cx="12" cy="12" r="4.5" />
              <circle cx="12" cy="12" r="0.75" fill="currentColor" />
            </svg>
          </span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-medium text-foreground">{{ t(item.labelKey) }}</span>
            <span class="mt-0.5 block text-xs text-muted-foreground">{{ t(item.descKey) }}</span>
          </span>
        </button>
      </div>
    </section>

    <!-- Account & Tools -->
    <section class="space-y-3" data-testid="more-tools">
      <h2 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
        {{ t('nav.more.accountAndTools') }}
      </h2>
      <div class="grid gap-3 sm:grid-cols-2">
        <button
          v-for="item in toolDestinations"
          :key="item.id"
          type="button"
          class="card pressable flex items-start gap-3 p-3.5 text-left transition-colors hover:border-primary/50"
          :data-testid="`more-card-${item.id}`"
          @click="go(item.path)"
        >
          <span class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-muted text-foreground">
            <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
              <path stroke-linecap="round" stroke-linejoin="round" :d="item.icon" />
            </svg>
          </span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-medium text-foreground">{{ t(item.labelKey) }}</span>
            <span class="mt-0.5 block text-xs text-muted-foreground">{{ t(item.descKey) }}</span>
          </span>
        </button>

        <button
          type="button"
          class="card pressable flex items-start gap-3 p-3.5 text-left transition-colors hover:border-primary/50"
          data-testid="more-card-profile"
          @click="go('/profile')"
        >
          <span class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-muted text-foreground">
            <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
              <path stroke-linecap="round" stroke-linejoin="round" d="M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14c-4.418 0-8 2.239-8 5v1h16v-1c0-2.761-3.582-5-8-5z" />
            </svg>
          </span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-medium text-foreground">{{ t('nav.userMenu.myProfile') }}</span>
            <span class="mt-0.5 block text-xs text-muted-foreground">{{ t('nav.more.profileDesc') }}</span>
          </span>
        </button>
      </div>
    </section>

    <div class="rounded-lg border border-border/70 bg-muted/30 p-3 text-xs text-muted-foreground flex items-center justify-between gap-3">
      <span>{{ t('nav.more.customizeHint') }}</span>
      <span class="font-medium capitalize text-foreground">{{ activeRole }}</span>
    </div>
  </div>
</template>
