<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppButton, AppTabs, EmptyState } from '@/components/ui'
import { shortAge, spanLength } from '@/utils/shortAge'
import TestCouncilNote from './TestCouncilNote.vue'
import CouncilPicker from './CouncilPicker.vue'
import FollowCard from './FollowCard.vue'
import PersonAvatar from './PersonAvatar.vue'
import VoteTally from './VoteTally.vue'
import StatusPill from './StatusPill.vue'
import KindIcon from './KindIcon.vue'
import ReportCard from './ReportCard.vue'
import ReportPill from './ReportPill.vue'
import { changeTitle, decided as isDecided, kindOf, members as membersOf, myVote, personById, personName, reportClosed, reportUpheld, tally, useCouncils } from './useCouncils'
import type { CouncilProposal } from '@/types'

type Tab = 'open' | 'passed' | 'rejected'
const route = useRoute()
const router = useRouter()
const { t, locale } = useI18n()
const { view, now, councils, council, failure, busy, follow } = useCouncils()

const tab = computed<Tab>({
  get: () => (['passed', 'rejected'].includes(String(route.query.tab)) ? route.query.tab as Tab : 'open'),
  set: value => void router.replace({ query: { ...route.query, tab: value === 'open' ? undefined : value } }),
})
const select = (id: string) => router.replace({ query: { council: id } })
const at = computed(() => ({ council: council.value?.id }))
const groups = computed(() => {
  const all = council.value?.proposals ?? []
  return {
    open: all.filter(p => !isDecided(p)),
    passed: all.filter(p => p.status === 'passed'),
    rejected: all.filter(p => p.status === 'rejected'),
  }
})
/** Copying reports sit with the proposals: open, then passed if the council upheld them. */
const reports = computed(() => {
  const all = council.value?.reports ?? []
  return {
    open: all.filter(r => !reportClosed(r)),
    passed: all.filter(r => reportClosed(r) && reportUpheld(r)),
    rejected: all.filter(r => reportClosed(r) && !reportUpheld(r)),
  }
})
const tabs = computed(() => (['open', 'passed', 'rejected'] as const).map(key => ({ key, label: t(`governance.list.tabs.${key}`), count: groups.value[key].length + reports.value[key].length })))
const list = computed(() => groups.value[tab.value])
const decided = computed(() => [...groups.value.passed, ...groups.value.rejected].sort((a, b) => (b.closed_at ?? 0) - (a.closed_at ?? 0)).slice(0, 3))
const settled = computed(() => [...reports.value.passed, ...reports.value.rejected].slice(0, 3))
const members = computed(() => (council.value ? membersOf(council.value) : []))
const empty = computed(() => !council.value?.proposals.length && !council.value?.reports.length)
const needsMe = (p: CouncilProposal) => !!council.value && p.status === 'voting' && myVote(council.value, p)?.ballot === null
const title = (p: CouncilProposal) => (council.value ? changeTitle(t, p.change, council.value) : '')
const proposer = (p: CouncilProposal) => personName(t, council.value ? personById(council.value, p.proposer_id) : undefined)
const closedOn = (p: CouncilProposal) => new Date((p.closed_at ?? p.voting_closes_at) * 1000).toLocaleDateString(locale.value, { month: 'short', day: 'numeric' })
const newProposal = () => router.push({ path: '/community/proposals/new', query: at.value })
const seeCouncil = () => router.push({ path: '/community/council', query: at.value })
const setFollowing = (following: boolean) => { if (council.value) follow(council.value.id, following).catch(() => {}) }
const steps = ['discuss', 'vote', 'result'] as const
</script>
<template>
  <div class="mx-auto max-w-6xl">
    <header class="mb-4 hidden items-start justify-between gap-3 sm:flex">
      <div class="min-w-0">
        <h1 class="text-xl font-bold sm:text-2xl">{{ $t('nav.primary.community') }}</h1>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('governance.list.intro') }}</p>
      </div>
      <AppButton v-if="council?.member && !empty" size="sm" class="shrink-0" @click="newProposal"><svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M12 5v14M5 12h14" stroke-linecap="round" /></svg>{{ $t('governance.list.newProposal') }}</AppButton>
    </header>
    <p v-if="failure" role="alert" class="mb-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>

    <EmptyState v-if="view && !view.active" class="mt-6" illustration="vote" :title="$t('governance.inactive.title')" :description="$t('governance.inactive.body')">
      <template #action><AppButton variant="outline" @click="router.push('/community/import')">{{ $t('governance.trustAnchors') }}</AppButton></template>
    </EmptyState>

    <EmptyState v-else-if="view && !council" class="mt-6" illustration="vote" :title="$t('governance.list.noCouncils')" :description="$t(view.can_set_up ? 'governance.list.noCouncilsSetUp' : 'governance.list.noCouncilsBody')">
      <template #action><AppButton v-if="view.can_set_up" @click="router.push('/community/setup')">{{ $t('governance.setup.title') }}</AppButton><AppButton variant="outline" @click="router.push('/community/import')">{{ $t('governance.trustAnchors') }}</AppButton></template>
    </EmptyState>

    <template v-else-if="view && council">
      <CouncilPicker v-if="councils.length > 1" class="mb-4" :councils="councils" :selected="council.id" @select="select" />
      <TestCouncilNote class="mb-4" />
      <div class="lg:grid lg:grid-cols-[minmax(0,1fr)_17rem] lg:gap-6">
        <div class="min-w-0">
          <FollowCard v-if="!council.following" class="mb-4 lg:hidden" :council="council" :busy="busy" @follow="setFollowing" />
          <router-link :to="{ path: '/community/council', query: at }" class="mb-4 flex items-center gap-3 rounded-xl bg-card p-3.5 shadow-sm transition-shadow hover:shadow-md lg:hidden">
            <span class="flex -space-x-2 rtl:space-x-reverse"><PersonAvatar v-for="m in members" :key="m.id" :person="m" :size="28" /></span>
            <span class="min-w-0 flex-1"><span class="block text-sm font-semibold">{{ $t('governance.council.name', { name: council.name }) }}</span><span class="block truncate text-xs text-muted-foreground">{{ $t(council.member ? 'governance.council.countMember' : 'governance.council.countLearner', { count: members.length }) }}</span></span>
            <AppButton v-if="council.member && !empty" size="sm" @click.prevent="newProposal">+ {{ $t('governance.list.new') }}</AppButton>
            <span v-else class="text-muted-foreground rtl:-scale-x-100" aria-hidden="true">›</span>
          </router-link>

          <EmptyState v-if="empty" class="mt-2" illustration="vote" :title="$t('governance.list.emptyTitle')" :description="$t(council.member ? 'governance.list.emptyMember' : 'governance.list.emptyLearner')">
            <template v-if="council.member" #action><AppButton @click="newProposal">{{ $t('governance.list.startProposal') }}</AppButton><AppButton variant="outline" @click="seeCouncil()">{{ $t('governance.list.seeCouncil') }}</AppButton></template>
          </EmptyState>

          <template v-else>
            <AppTabs v-model="tab" :tabs="tabs" class="mb-4" />
            <div class="space-y-3">
              <ReportCard v-for="r in reports[tab]" :key="r.id" :report="r" :council="council" :now="now" />
              <router-link v-for="p in list" :key="p.id" :to="`/community/proposals/${p.id}`" class="group block rounded-xl bg-card p-4 shadow-sm transition-shadow hover:shadow-md sm:p-5">
                <div class="flex items-start gap-3">
                  <KindIcon :kind="kindOf(p.change)" class="hidden sm:flex" />
                  <div class="min-w-0 flex-1">
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <p class="text-xs text-muted-foreground"><span class="font-medium text-foreground/80">{{ $t(`governance.kind.${kindOf(p.change)}`) }}</span> · {{ proposer(p) }} · {{ shortAge(t, locale, p.created_at, now) }}</p>
                      <StatusPill :proposal="p" :now="now" />
                    </div>
                    <h2 class="mt-1.5 text-[15px] font-semibold leading-snug group-hover:text-primary sm:text-base">{{ title(p) }}</h2>
                    <p class="mt-1 line-clamp-2 text-sm text-muted-foreground">{{ p.summary }}</p>
                    <VoteTally v-if="p.status !== 'discussion'" :tally="tally(p)" :needed="council.needed" class="mt-3" />
                    <p v-else class="mt-3 flex items-center gap-1.5 text-xs text-muted-foreground"><svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="M7 17 3 20V7a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3z" stroke-linejoin="round" /></svg>{{ $t('governance.list.discussionNote', { count: p.comments.length }, p.comments.length) }}</p>
                    <p v-if="needsMe(p)" class="mt-3 inline-flex items-center gap-1.5 rounded-full bg-governance-muted px-2.5 py-1 text-xs font-semibold text-governance-dark"><span class="h-1.5 w-1.5 rounded-full bg-governance" aria-hidden="true" />{{ $t('governance.list.yourVote') }}</p>
                    <p v-if="isDecided(p)" class="mt-2 text-xs text-muted-foreground">{{ $t('governance.list.closed', { date: closedOn(p) }) }}</p>
                  </div>
                </div>
              </router-link>
              <template v-if="tab === 'open' && (list.length || reports.open.length) && (decided.length || settled.length)">
                <h2 class="pt-4 text-sm font-semibold text-muted-foreground">{{ $t('governance.list.recent') }}</h2>
                <router-link v-for="r in settled" :key="r.id" :to="`/community/reports/${r.id}`" class="flex items-center gap-3 rounded-xl bg-card px-4 py-3 shadow-sm hover:shadow-md">
                  <KindIcon kind="report" size="sm" /><span class="min-w-0 flex-1"><span class="line-clamp-2 text-sm font-medium">{{ $t('governance.case.question', { course: r.course.title, source: r.source.title }) }}</span><span class="block text-xs text-muted-foreground">{{ $t('governance.kind.report') }}</span></span><ReportPill :report="r" :now="now" />
                </router-link>
                <router-link v-for="p in decided" :key="p.id" :to="`/community/proposals/${p.id}`" class="flex items-center gap-3 rounded-xl bg-card px-4 py-3 shadow-sm hover:shadow-md">
                  <KindIcon :kind="kindOf(p.change)" size="sm" /><span class="min-w-0 flex-1"><span class="block truncate text-sm font-medium">{{ title(p) }}</span><span class="block text-xs text-muted-foreground">{{ $t('governance.list.closedShort', { date: closedOn(p) }) }}</span></span><StatusPill :proposal="p" :now="now" />
                </router-link>
              </template>
              <EmptyState v-if="!list.length && !reports[tab].length" illustration="vote" compact :title="$t(`governance.list.tabEmpty.${tab}`)" :description="$t(tab === 'open' ? 'governance.list.tabEmptyOpen' : 'governance.list.tabEmptyClosed')" />
            </div>
            <p v-if="!council.member" class="mt-5 text-center text-xs text-muted-foreground">{{ $t('governance.list.learnerNote') }}</p>
          </template>
        </div>

        <aside class="hidden space-y-4 lg:block">
          <section class="rounded-xl bg-card p-4 shadow-sm">
            <div class="flex items-center justify-between"><h2 class="text-sm font-semibold">{{ $t('governance.council.name', { name: council.name }) }}</h2><router-link :to="{ path: '/community/council', query: at }" class="text-xs font-medium text-primary">{{ $t('governance.council.members') }}</router-link></div>
            <div class="mt-3 flex -space-x-2 rtl:space-x-reverse"><PersonAvatar v-for="m in members" :key="m.id" :person="m" :size="32" /></div>
            <p class="mt-3 text-xs text-muted-foreground">{{ $t('governance.council.rule', { count: members.length, needed: council.needed }) }}</p>
            <p v-if="council.member" class="mt-2 inline-flex items-center gap-1.5 rounded-full bg-primary/10 px-2.5 py-1 text-xs font-medium text-primary-text">{{ $t('governance.council.youAreMember') }}</p>
            <p v-else class="mt-2 text-xs text-muted-foreground">{{ $t('governance.council.learnerNote') }}</p>
          </section>
          <FollowCard :council="council" :busy="busy" @follow="setFollowing" />
          <section class="rounded-xl bg-card p-4 shadow-sm">
            <h2 class="text-sm font-semibold">{{ $t('governance.how.title') }}</h2>
            <ol class="mt-3 space-y-3 text-xs text-muted-foreground">
              <li v-for="(s, i) in steps" :key="s" class="flex gap-3"><span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-primary/10 text-[11px] font-bold text-primary-text">{{ i + 1 }}</span><span><b class="block text-sm font-medium text-foreground">{{ $t(`governance.how.${s}`) }}</b>{{ $t(`governance.how.${s}Body`, { discussion: spanLength(t, council.discussion_secs), voting: spanLength(t, council.voting_secs) }) }}</span></li>
            </ol>
          </section>
          <router-link to="/community/import" class="block px-1 text-xs font-medium text-muted-foreground hover:text-foreground">{{ $t('governance.trustAnchors') }} →</router-link>
        </aside>
      </div>
    </template>
  </div>
</template>
