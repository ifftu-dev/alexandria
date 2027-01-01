<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppButton } from '@/components/ui'
import HubHeader from '@/components/hub/HubHeader.vue'
import HubList from '@/components/hub/HubList.vue'
import HubRow from '@/components/hub/HubRow.vue'
import { useNotifications } from '@/composables/useNotifications'
import WorkspaceIcon from '@/components/workspaces/WorkspaceIcon.vue'
import { useLivePendingCounts, useWorkspacePending } from '@/composables/useWorkspacePending'
import { ADD_WORKSPACE_ICON, WORKSPACE_IDS, WORKSPACES } from '@/workspaces/registry'
import { destinationsFor, getDestination, useNavigationLayout } from '@/composables/useNavigationLayout'

const { t } = useI18n()
const router = useRouter()
const { unread } = useNotifications()
const { moreDestinations, current, added, open, startPath } = useNavigationLayout()
const others = computed(() => added.value.filter((id) => id !== current.value))
const { counts } = useWorkspacePending()
useLivePendingCounts(() => '/more')

interface Item { id: string, path: string, label: string, detail: string, icon: string }

const FEATURED_IDS = new Set(['discussions', 'community'])
const LEARNING_IDS = new Set(['goals', 'skills', 'credentials', 'opportunities'])

const PROFILE_ICON = 'M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14c-4.418 0-8 2.239-8 5v1h16v-1c0-2.761-3.582-5-8-5z'
const HELP_ICON = 'M9 9a3 3 0 114 2.8c-.7.3-1 .9-1 1.7M12 17h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z'

const describe = (d: (typeof moreDestinations.value)[number]): Item =>
  ({ id: d.id, path: d.path, label: t(d.labelKey), detail: t(d.descKey), icon: d.icon })
const waiting = computed(() => moreDestinations.value.map(describe))
const pick = (ids: ReadonlySet<string>) => waiting.value.filter((item) => ids.has(item.id))

const notifications = computed(() => pick(new Set(['notifications'])))
const featured = computed(() => pick(FEATURED_IDS))
const learning = computed(() => pick(LEARNING_IDS))
const account = computed<Item[]>(() => [
  { id: 'profile', path: '/profile', label: t('nav.userMenu.myProfile'), detail: t('nav.more.profileDesc'), icon: PROFILE_ICON },
  ...pick(new Set(['settings'])),
  { id: 'help', path: '/safety/help', label: t('nav.userMenu.helpSafety'), detail: '', icon: HELP_ICON },
])
const rest = computed(() => {
  const placed = new Set([...notifications.value, ...featured.value, ...learning.value, ...account.value].map((item) => item.id))
  return waiting.value.filter((item) => !placed.has(item.id))
})

// Finding covers every destination, including those a tab already reaches.
const query = ref('')
const shortcuts = computed<Item[]>(() => {
  if (current.value !== 'learn') return []
  const learn = getDestination('learn')!
  const live = getDestination('live')!
  return [
    { id: 'tutorials', path: '/learn?tab=tutorials', label: t('courses.index.filterTutorials'), detail: t(learn.labelKey), icon: learn.icon },
    { id: 'saved', path: '/learn?tab=saved', label: t('nav.learn.saved'), detail: t(learn.labelKey), icon: learn.icon },
    { id: 'practice', path: '/learning/notebook', label: t('nav.learn.practiceTitle'), detail: t('nav.learn.practiceDesc'), icon: learn.icon },
    { id: 'upcoming', path: '/live?tab=upcoming', label: t('nav.live.upcoming'), detail: t(live.labelKey), icon: live.icon },
  ]
})
const everything = computed<Item[]>(() => [
  ...shortcuts.value,
  ...destinationsFor(current.value).filter((d) => d.id !== 'more').map(describe),
  ...account.value.filter((item) => item.id !== 'settings'),
])
const matches = computed(() => {
  const words = query.value.trim().toLocaleLowerCase()
  if (!words) return null
  const named = (item: Item) => item.label.toLocaleLowerCase().includes(words)
  return [
    ...everything.value.filter(named),
    ...everything.value.filter(item => !named(item) && item.detail.toLocaleLowerCase().includes(words)),
  ]
})
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-5 pb-8">
    <HubHeader :title="t('nav.more.title')">
      <AppButton
        variant="outline"
        size="sm"
        class="min-h-11"
        data-testid="more-customize-btn"
        @click="router.push(`/settings/workspaces/${current}`)"
      >
        {{ t('nav.more.customizeAction') }}
      </AppButton>
    </HubHeader>

    <input
      v-model="query"
      type="search"
      class="input w-full text-base"
      :placeholder="t('nav.more.find')"
      :aria-label="t('nav.more.find')"
      data-testid="more-find"
    >

    <template v-if="matches">
      <HubList v-if="matches.length" data-testid="more-matches">
        <HubRow v-for="item in matches" :key="item.id" :to="item.path" :title="item.label" :detail="item.detail" :icon="item.icon" :data-testid="`more-card-${item.id}`" />
      </HubList>
      <p v-else role="status" class="py-8 text-center text-sm text-muted-foreground">{{ t('nav.more.noMatches') }}</p>
    </template>

    <template v-else>
      <HubList v-if="notifications.length">
        <HubRow v-for="item in notifications" :key="item.id" :to="item.path" :title="unread ? t('notifications.bellUnread', { count: unread }) : item.label" :detail="item.detail" :icon="item.icon" :data-testid="`more-card-${item.id}`" />
      </HubList>

      <HubList :title="t('workspaces.title')" data-testid="more-workspaces">
        <HubRow
          v-for="ws in others"
          :key="ws"
          :to="startPath(ws)"
          :title="t(WORKSPACES[ws].nameKey)"
          :detail="counts[ws] ? t('workspaces.waiting', { count: counts[ws] }, counts[ws]) : t(WORKSPACES[ws].descKey)"
          :data-testid="`more-workspace-${ws}`"
          @click="open(ws)"
        >
          <template #lead><WorkspaceIcon :id="ws" tile /></template>
        </HubRow>
        <HubRow v-if="added.length < WORKSPACE_IDS.length" to="/settings/workspaces" :title="t('workspaces.add')" :detail="t('workspaces.addDesc')" :icon="ADD_WORKSPACE_ICON" data-testid="more-add-workspace" />
      </HubList>

      <!-- Discussions and Community, side by side -->
      <section v-if="featured.length" :aria-label="t('nav.more.featured')" class="grid auto-cols-fr grid-flow-col gap-3" data-testid="more-featured">
        <RouterLink
          v-for="item in featured"
          :key="item.id"
          :to="item.path"
          class="card pressable relative flex min-w-0 flex-col gap-3 overflow-hidden p-4 hover:border-primary/50"
          :data-testid="`more-card-${item.id}`"
        >
          <svg aria-hidden="true" class="pointer-events-none absolute -end-4 -top-6 size-24 text-primary opacity-20 rtl:-scale-x-100" viewBox="0 0 100 100" fill="none" stroke="currentColor" stroke-width="1.5">
            <rect v-for="r in [12, 22, 32, 42]" :key="r" :x="58 - r" :y="42 - r" :width="2*r" :height="2*r" :rx="item.id === 'community' ? r : 10" transform="rotate(-22 58 42)" />
          </svg>
          <span class="flex size-10 items-center justify-center rounded-lg bg-primary/10 text-primary-text" aria-hidden="true">
            <svg class="size-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75"><path stroke-linecap="round" stroke-linejoin="round" :d="item.icon" /></svg>
          </span>
          <span class="min-w-0 [overflow-wrap:anywhere]">
            <span class="block text-sm font-semibold text-foreground">{{ item.label }}</span>
            <span class="mt-0.5 block text-xs text-muted-foreground">{{ item.detail }}</span>
          </span>
        </RouterLink>
      </section>

      <HubList v-if="learning.length" :title="t('nav.userMenu.myLearning')" data-testid="more-learning">
        <HubRow v-for="item in learning" :key="item.id" :to="item.path" :title="item.label" :detail="item.detail" :icon="item.icon" :data-testid="`more-card-${item.id}`" />
      </HubList>

      <HubList v-if="rest.length" :title="t('nav.more.destinations')" data-testid="more-destinations">
        <HubRow v-for="item in rest" :key="item.id" :to="item.path" :title="item.label" :detail="item.detail" :icon="item.icon" :data-testid="`more-card-${item.id}`" />
      </HubList>

      <HubList :title="t('nav.more.accountAndTools')" data-testid="more-tools">
        <HubRow v-for="item in account" :key="item.id" :to="item.path" :title="item.label" :detail="item.detail" :icon="item.icon" :data-testid="`more-card-${item.id}`" />
      </HubList>
    </template>
  </div>
</template>
