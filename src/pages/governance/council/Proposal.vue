<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppButton, ConfirmDialog, EmptyState } from '@/components/ui'
import { shortAge, spanLength } from '@/utils/shortAge'
import TestCouncilNote from './TestCouncilNote.vue'
import PersonAvatar from './PersonAvatar.vue'
import VoteTally from './VoteTally.vue'
import StatusPill from './StatusPill.vue'
import KindIcon from './KindIcon.vue'
import ChangePreview from './ChangePreview.vue'
import CouncilCommentItem from './CouncilCommentItem.vue'
import { changeTitle, decided, kindOf, members, myVote, personById, personName, tally, useCouncils } from './useCouncils'
import type { CouncilBallot } from '@/types'
import { vFormulaText } from '@/utils/formulas'

const route = useRoute()
const { t, locale } = useI18n()
const { view, now, councils, failure, busy, vote, comment, openVoting } = useCouncils()

const council = computed(() => councils.value.find(c => c.proposals.some(x => x.id === route.params.id)))
const p = computed(() => council.value?.proposals.find(x => x.id === route.params.id))
const title = computed(() => (council.value && p.value ? changeTitle(t, p.value.change, council.value) : ''))
const counts = computed(() => (p.value ? tally(p.value) : { yes: 0, no: 0, abstain: 0, pending: 0 }))
const mine = computed(() => (council.value && p.value ? myVote(council.value, p.value) : undefined))
const you = computed(() => council.value?.people.find(x => x.is_you))
const proposer = computed(() => (council.value && p.value ? personById(council.value, p.value.proposer_id) : undefined))
const signer = computed(() => personName(t, council.value ? members(council.value)[0] : undefined))
const open = computed(() => !!p.value && !decided(p.value))
const left = computed(() => (p.value ? spanLength(t, (p.value.status === 'discussion' ? p.value.voting_opens_at : p.value.voting_closes_at) - now.value) : ''))
const closedOn = computed(() => (p.value ? new Date((p.value.closed_at ?? p.value.voting_closes_at) * 1000).toLocaleDateString(locale.value, { month: 'short', day: 'numeric' }) : ''))
const ballots: CouncilBallot[] = ['for', 'against', 'abstain']
const choice = ref<CouncilBallot | null>(null)
const confirming = ref(false)
async function cast() {
  if (!council.value || !p.value || !choice.value) return
  try { await vote(council.value.id, p.value.id, choice.value) } catch { /* failure is shown */ }
  confirming.value = false
}
const steps = computed(() => {
  const s = p.value?.status
  const closed = s === 'passed' || s === 'rejected'
  return [
    { key: 'discussion', label: t('governance.stage.discussion'), state: s === 'discussion' ? 'now' : 'done' },
    { key: 'voting', label: t('governance.stage.voting'), state: s === 'voting' ? 'now' : s === 'discussion' ? 'next' : 'done' },
    { key: 'result', label: t(closed ? `governance.status.${s}` : 'governance.stage.result'), state: closed ? 'done' : s === 'counting' ? 'now' : 'next' },
  ]
})
const roots = computed(() => p.value?.comments.filter(c => !c.parent_id) ?? [])
const draft = ref('')
async function post(parentId: string | undefined, body: string, done?: () => void) {
  if (!council.value || !p.value) return
  try { await comment(council.value.id, p.value.id, body, parentId); done?.() } catch { /* failure is shown */ }
}
async function addComment() {
  const body = draft.value.trim()
  if (body) await post(undefined, body, () => { draft.value = '' })
}
const outcomeNote = computed(() => {
  if (p.value?.status !== 'passed') return t('governance.result.nothingChanged')
  const effect = t(kindOf(p.value.change) === 'taxonomy' ? 'governance.result.added' : 'governance.result.markChanged')
  return council.value?.following ? effect : `${effect} ${t('governance.result.notFollowing')}`
})
</script>
<template>
  <div class="mx-auto max-w-6xl">
    <router-link :to="{ path: '/community', query: { council: council?.id } }" class="page-back mb-3 inline-flex items-center gap-2 text-xs text-muted-foreground hover:text-foreground"><span class="rtl:-scale-x-100" aria-hidden="true">←</span> {{ $t('nav.primary.community') }}</router-link>
    <p v-if="failure" role="alert" class="mb-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>
    <EmptyState v-if="view && !(council && p)" illustration="vote" compact :title="$t('governance.proposal.notFound')" />
    <template v-else-if="council && p">
      <TestCouncilNote class="mb-4" />
      <div class="flex flex-col gap-4 lg:grid lg:grid-cols-[minmax(0,1fr)_19rem] lg:items-start lg:gap-6">
        <div class="contents min-w-0 lg:block lg:space-y-4">
          <article class="order-1 rounded-xl bg-card p-4 shadow-sm sm:p-6">
            <div class="flex flex-wrap items-center gap-2"><KindIcon :kind="kindOf(p.change)" size="sm" /><span class="text-xs font-medium text-muted-foreground">{{ $t(`governance.kind.${kindOf(p.change)}Proposal`) }}</span><StatusPill :proposal="p" :now="now" class="ms-auto" /></div>
            <h1 class="mt-3 text-xl font-bold leading-snug sm:text-2xl">{{ title }}</h1>
            <p class="mt-2 flex items-center gap-2 text-xs text-muted-foreground"><PersonAvatar :person="proposer" :size="22" /><span class="font-medium text-foreground">{{ personName(t, proposer) }}</span> · {{ shortAge(t, locale, p.created_at, now) }}</p>
            <p class="mt-3 whitespace-pre-wrap break-words text-[15px] leading-7 text-foreground/90" v-formula-text="p.summary" />
            <ol class="mt-5 flex items-center gap-2 text-xs" :aria-label="$t('governance.stage.label')">
              <template v-for="(s, i) in steps" :key="s.key">
                <li class="flex items-center gap-1.5 font-medium" :aria-current="s.state === 'now' ? 'step' : undefined" :class="s.state === 'now' ? 'text-primary' : s.state === 'done' ? 'text-foreground' : 'text-muted-foreground'">
                  <span class="flex h-5 w-5 items-center justify-center rounded-full text-[10px] font-bold" :class="s.state === 'now' ? 'bg-primary text-primary-foreground' : s.state === 'done' ? 'bg-success/15 text-green-700 dark:text-green-400' : 'bg-foreground/10 text-muted-foreground'">{{ s.state === 'done' ? '✓' : i + 1 }}</span>{{ s.label }}
                </li>
                <li v-if="i < 2" class="h-px min-w-3 flex-1 bg-border" aria-hidden="true" />
              </template>
            </ol>
          </article>

          <section class="order-2 rounded-xl bg-card p-4 shadow-sm sm:p-6">
            <h2 class="mb-3 text-sm font-semibold">{{ $t('governance.proposal.whatChanges') }}</h2>
            <ChangePreview :change="p.change" :field="council.name" :field-icon="council.field_icon" />
          </section>

          <section class="order-5 rounded-xl bg-card p-4 shadow-sm sm:p-6">
            <h2 class="mb-1 text-sm font-semibold">{{ $t('governance.discussion.heading', { count: p.comments.length }, p.comments.length) }}</h2>
            <form v-if="open" class="mt-3 flex gap-3" @submit.prevent="addComment">
              <PersonAvatar :person="you" :size="28" class="mt-1" />
              <div class="min-w-0 flex-1 space-y-2">
                <textarea v-model="draft" :rows="draft ? 3 : 1" maxlength="4000" :placeholder="$t('governance.discussion.placeholder')" :aria-label="$t('governance.discussion.label')" class="input w-full resize-y" style="font-size:.875rem;padding:.5rem .75rem" />
                <div v-if="draft" class="flex flex-wrap items-center justify-between gap-3"><p class="text-xs text-muted-foreground">{{ $t('governance.discussion.local') }}</p><AppButton type="submit" size="sm" :disabled="busy || !draft.trim()">{{ $t('opinions.threads.comment') }}</AppButton></div>
              </div>
            </form>
            <CouncilCommentItem v-for="c in roots" :key="c.id" :comment="c" :all="p.comments" :council="council" :now="now" :proposer-id="p.proposer_id" :open="open" :busy="busy" :depth="1" @reply="(id, body, done) => post(id, body, done)" />
            <p v-if="!p.comments.length" class="py-4 text-center text-xs text-muted-foreground">{{ $t(open ? 'governance.discussion.emptyOpen' : 'governance.discussion.emptyClosed') }}</p>
          </section>
        </div>

        <aside class="contents lg:block lg:space-y-4">
          <section class="order-3 rounded-xl bg-card p-4 shadow-sm sm:p-5">
            <template v-if="decided(p)">
              <div class="flex items-center gap-3">
                <span class="flex h-11 w-11 items-center justify-center rounded-full" :class="p.status === 'passed' ? 'bg-success/15 text-green-700 dark:text-green-400' : 'bg-error/10 text-error'"><svg class="h-6 w-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><path v-if="p.status === 'passed'" d="m5 12 5 5L20 7" /><path v-else d="M6 6l12 12M18 6 6 18" /></svg></span>
                <div><p class="text-base font-bold">{{ $t(`governance.result.${p.status}`, { yes: counts.yes, no: counts.no }) }}</p><p class="text-xs text-muted-foreground">{{ $t('governance.list.closed', { date: closedOn }) }}</p></div>
              </div>
              <VoteTally :tally="counts" :needed="council.needed" class="mt-4" />
              <p class="mt-4 rounded-lg bg-muted/50 p-3 text-xs leading-relaxed text-muted-foreground">{{ outcomeNote }}</p>
            </template>

            <template v-else-if="p.status === 'discussion'">
              <h2 class="text-sm font-semibold">{{ $t('governance.vote.heading') }}</h2>
              <p class="mt-1 text-xs text-muted-foreground">{{ $t('governance.vote.opensIn', { left }) }}</p>
              <div class="mt-3 grid grid-cols-3 gap-2 opacity-50" aria-hidden="true"><span v-for="b in ballots" :key="b" class="rounded-lg border border-border py-2 text-center text-xs font-medium">{{ $t(`governance.ballot.${b}`) }}</span></div>
              <button v-if="council.member && council.short" type="button" :disabled="busy" class="mt-3 text-xs font-medium text-governance-dark underline-offset-2 hover:underline disabled:opacity-50" @click="openVoting(council.id, p.id).catch(() => {})">{{ $t('governance.vote.openNow') }}</button>
            </template>

            <template v-else-if="p.status === 'counting'">
              <h2 class="text-sm font-semibold">{{ $t('governance.status.counting') }}</h2>
              <VoteTally :tally="counts" :needed="council.needed" class="mt-3" />
              <p class="mt-3 rounded-lg bg-muted/50 p-3 text-xs leading-relaxed text-muted-foreground">{{ $t('governance.vote.counting', { name: signer }) }}</p>
            </template>

            <template v-else-if="council.member && mine?.ballot">
              <div class="flex items-center gap-3 rounded-lg bg-success/10 p-3">
                <span class="flex h-9 w-9 items-center justify-center rounded-full bg-success text-white"><svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><path d="m5 12 5 5L20 7" /></svg></span>
                <div><p class="text-sm font-semibold">{{ $t('governance.vote.youVoted', { ballot: $t(`governance.ballot.${mine.ballot}`) }) }}</p><p class="text-xs text-muted-foreground">{{ $t('governance.vote.final') }}</p></div>
              </div>
              <VoteTally :tally="counts" :needed="council.needed" class="mt-4" />
              <p class="mt-3 text-xs font-medium text-muted-foreground">{{ $t('governance.vote.moreNeeded', { count: council.needed - counts.yes }, council.needed - counts.yes) }}</p>
            </template>

            <template v-else-if="council.member">
              <h2 class="text-sm font-semibold">{{ $t('governance.vote.yours') }}</h2>
              <p class="mt-1 text-xs text-muted-foreground">{{ $t('governance.vote.signedAs', { name: personName(t, you) }) }} {{ $t('governance.vote.closesIn', { left }) }}</p>
              <div class="mt-3 grid grid-cols-3 gap-2" role="radiogroup" :aria-label="$t('governance.vote.yours')">
                <button v-for="b in ballots" :key="b" type="button" role="radio" :aria-checked="choice === b" class="rounded-xl border-2 px-2 py-2.5 text-center transition-colors" :class="choice === b ? (b === 'for' ? 'border-success bg-success/10 text-green-700 dark:text-green-400' : b === 'against' ? 'border-error bg-error/10 text-error' : 'border-foreground/40 bg-muted') : 'border-border hover:border-foreground/30'" @click="choice = b">
                  <span class="block text-sm font-semibold">{{ $t(`governance.ballot.${b}`) }}</span>
                </button>
              </div>
              <p class="mt-2 min-h-4 text-xs text-muted-foreground">{{ choice ? $t(`governance.ballot.${choice}Hint`) : '' }}</p>
              <AppButton class="mt-2 w-full" :disabled="!choice || busy" @click="confirming = true">{{ $t('governance.vote.cast') }}</AppButton>
              <VoteTally :tally="counts" :needed="council.needed" class="mt-4" />
            </template>

            <template v-else>
              <h2 class="text-sm font-semibold">{{ $t('governance.vote.councilVote') }}</h2>
              <VoteTally :tally="counts" :needed="council.needed" class="mt-3" />
              <p class="mt-3 rounded-lg bg-muted/50 p-3 text-xs leading-relaxed text-muted-foreground">{{ $t('governance.vote.learnerNote', { left }) }}</p>
            </template>
          </section>

          <section class="order-4 rounded-xl bg-card p-4 shadow-sm sm:p-5">
            <h2 class="text-sm font-semibold">{{ $t('governance.vote.councilVotes') }}</h2>
            <ul class="mt-2 divide-y divide-border/50">
              <li v-for="v in p.votes" :key="v.person_id" class="flex items-center gap-2.5 py-2">
                <PersonAvatar :person="personById(council, v.person_id)" :size="26" /><span class="min-w-0 flex-1 truncate text-sm">{{ personName(t, personById(council, v.person_id)) }}</span>
                <span class="rounded-full px-2 py-0.5 text-[11px] font-semibold" :class="v.ballot === 'for' ? 'bg-success/15 text-green-700 dark:text-green-400' : v.ballot === 'against' ? 'bg-error/10 text-error' : v.ballot === 'abstain' ? 'bg-muted text-foreground/70' : 'text-muted-foreground'">{{ $t(v.ballot ? `governance.ballot.${v.ballot}` : decided(p) ? 'governance.ballot.none' : 'governance.ballot.notYet') }}</span>
                <span v-if="v.ballot && !v.counted" class="text-[11px] text-muted-foreground">{{ $t('governance.vote.notCounted') }}</span>
              </li>
            </ul>
          </section>
        </aside>
      </div>
      <ConfirmDialog :open="confirming" :title="$t('governance.vote.confirmTitle', { ballot: choice ? $t(`governance.ballot.${choice}`) : '' })" :message="$t('governance.vote.confirmBody')" :confirm-label="$t('governance.vote.confirm')" :loading="busy" @confirm="cast" @cancel="confirming = false">
        <div class="mb-4 rounded-lg bg-muted/50 p-3 text-sm"><p class="text-xs text-muted-foreground">{{ $t('governance.vote.proposal') }}</p><p class="font-medium">{{ title }}</p></div>
      </ConfirmDialog>
    </template>
  </div>
</template>
