<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppButton, ConfirmDialog, EmptyState } from '@/components/ui'
import { spanLength } from '@/utils/shortAge'
import TestCouncilNote from './TestCouncilNote.vue'
import CouncilPicker from './CouncilPicker.vue'
import FollowCard from './FollowCard.vue'
import PersonAvatar from './PersonAvatar.vue'
import { decided as isDecided, members as membersOf, personName, useCouncils } from './useCouncils'

const { t } = useI18n()
const router = useRouter()
const { view, councils, council, failure, busy, follow, forget } = useCouncils()
const members = computed(() => (council.value ? membersOf(council.value) : []))
const decided = computed(() => (council.value?.proposals ?? []).filter(isDecided))
const castBy = (id: string) => decided.value.filter(p => p.votes.some(v => v.person_id === id && v.counted)).length
const confirming = ref(false)
const setFollowing = (following: boolean) => { if (council.value) follow(council.value.id, following).catch(() => {}) }
async function remove() {
  if (council.value) await forget(council.value.id).then(() => router.push('/community'), () => {})
  confirming.value = false
}
</script>
<template>
  <div class="mx-auto max-w-6xl">
    <router-link :to="{ path: '/community', query: { council: council?.id } }" class="page-back mb-3 inline-flex items-center gap-2 text-xs text-muted-foreground hover:text-foreground"><span class="rtl:-scale-x-100" aria-hidden="true">←</span> {{ $t('nav.primary.community') }}</router-link>
    <p v-if="failure" role="alert" class="mb-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>
    <template v-if="council">
      <h1 class="text-xl font-bold sm:text-2xl">{{ $t('governance.council.name', { name: council.name }) }}</h1>
      <p class="mt-1 text-sm text-muted-foreground">{{ $t('governance.council.intro', { count: members.length, needed: council.needed }) }}</p>
      <CouncilPicker v-if="councils.length > 1" class="mt-4" :councils="councils" :selected="council.id" @select="id => router.replace({ query: { council: id } })" />
      <TestCouncilNote class="my-4" />
      <div class="lg:grid lg:grid-cols-[minmax(0,1fr)_17rem] lg:gap-6">
        <section class="self-start overflow-hidden rounded-xl bg-card shadow-sm">
          <div v-if="council.member" class="border-b border-border/60 bg-primary/5 px-4 py-2.5 text-xs font-medium text-primary-text">{{ $t('governance.council.memberBanner') }}</div>
          <div v-else class="border-b border-border/60 bg-muted/40 px-4 py-2.5 text-xs text-muted-foreground">{{ $t('governance.council.learnerBanner') }}</div>
          <ul class="divide-y divide-border/50">
            <li v-for="m in members" :key="m.id" class="flex items-center gap-3 px-4 py-3.5">
              <PersonAvatar :person="m" :size="40" />
              <div class="min-w-0 flex-1">
                <p class="truncate text-sm font-semibold">{{ personName(t, m) }} <span v-if="m.is_you" class="ms-1 rounded bg-primary/10 px-1.5 py-px text-[10px] font-semibold uppercase text-primary-text">{{ $t('governance.you') }}</span></p>
                <p class="text-xs text-muted-foreground">{{ $t(m.seat === 1 ? 'governance.council.signer' : 'governance.council.member', { seat: m.seat ?? 0 }) }}</p>
              </div>
              <div class="text-end"><p class="text-sm font-semibold tabular-nums">{{ castBy(m.id) }}/{{ decided.length }}</p><p class="text-[11px] text-muted-foreground">{{ $t('governance.council.votesCast') }}</p></div>
            </li>
          </ul>
        </section>
        <aside class="mt-4 space-y-4 lg:mt-0">
          <FollowCard :council="council" :busy="busy" @follow="setFollowing" />
          <section class="rounded-xl bg-card p-4 shadow-sm">
            <h2 class="text-sm font-semibold">{{ $t('governance.council.rules') }}</h2>
            <ul class="mt-2 list-disc space-y-2 ps-4 text-xs text-muted-foreground">
              <li>{{ $t('governance.council.ruleVotes', { needed: council.needed, seats: members.length }) }}</li>
              <li>{{ $t('governance.council.ruleTime', { discussion: spanLength(t, council.discussion_secs), voting: spanLength(t, council.voting_secs) }) }}</li>
              <li>{{ $t('governance.council.ruleEarly') }}</li>
              <li>{{ $t('governance.council.ruleSigner', { name: personName(t, members[0]) }) }}</li>
              <li>{{ $t('governance.council.rulePublic') }}</li>
              <li>{{ $t('governance.council.ruleWho') }}</li>
            </ul>
          </section>
          <AppButton size="sm" variant="ghost" class="w-full" :disabled="busy" @click="confirming = true">{{ $t('governance.council.forget') }}</AppButton>
        </aside>
      </div>
      <ConfirmDialog :open="confirming" :title="$t('governance.council.forgetTitle', { name: council.name })" :message="$t('governance.council.forgetBody')" :confirm-label="$t('governance.council.forget')" confirm-variant="danger" :loading="busy" @confirm="remove" @cancel="confirming = false" />
    </template>
    <EmptyState v-else-if="view" illustration="vote" compact :title="$t('governance.list.noCouncils')" />
  </div>
</template>
