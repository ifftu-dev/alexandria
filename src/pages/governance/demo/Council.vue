<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, ConfirmDialog } from '@/components/ui'
import DemoBanner from './DemoBanner.vue'
import DemoChip from './DemoChip.vue'
import PersonAvatar from './PersonAvatar.vue'
import { council, personName, useDemoGovernance } from './useDemoGovernance'

const { t, locale } = useI18n()
const { view, failure, busy, load, setMember, clear, reset } = useDemoGovernance()
onMounted(load)
const members = computed(() => (view.value ? council(view.value) : []))
const decided = computed(() => (view.value?.proposals ?? []).filter(p => p.status !== 'discussion'))
const castBy = (id: string) => decided.value.filter(p => p.votes.some(v => v.person_id === id && v.ballot)).length
const joined = (at: number) => new Date(at * 1000).toLocaleDateString(locale.value, { month: 'short', day: 'numeric' })
const confirming = ref<'clear' | 'reset' | null>(null)
async function confirm() {
  try { await (confirming.value === 'clear' ? clear() : reset()) } catch { /* failure is shown */ }
  confirming.value = null
}
</script>
<template>
  <div class="mx-auto max-w-6xl">
    <router-link to="/community" class="page-back mb-3 inline-flex items-center gap-2 text-xs text-muted-foreground hover:text-foreground"><span class="rtl:-scale-x-100" aria-hidden="true">←</span> {{ $t('nav.primary.community') }}</router-link>
    <template v-if="view?.active">
      <h1 class="flex items-center gap-2 text-xl font-bold sm:text-2xl">{{ $t('governance.council.title') }} <DemoChip /></h1>
      <p class="mt-1 text-sm text-muted-foreground">{{ $t('governance.council.intro', { count: members.length, needed: view.needed }) }}</p>
      <DemoBanner class="my-4" :network="view.network_id" />
      <p v-if="failure" role="alert" class="mb-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>
      <div class="lg:grid lg:grid-cols-[minmax(0,1fr)_17rem] lg:gap-6">
        <section class="overflow-hidden rounded-xl bg-card shadow-sm">
          <div v-if="view.member" class="border-b border-border/60 bg-primary/5 px-4 py-2.5 text-xs font-medium text-primary-text">{{ $t('governance.council.memberBanner') }}</div>
          <div v-else class="border-b border-border/60 bg-muted/40 px-4 py-2.5 text-xs text-muted-foreground">{{ $t('governance.council.learnerBanner') }}</div>
          <ul class="divide-y divide-border/50">
            <li v-for="m in members" :key="m.id" class="flex items-center gap-3 px-4 py-3.5">
              <PersonAvatar :person="m" :size="40" />
              <div class="min-w-0 flex-1">
                <p class="truncate text-sm font-semibold">{{ personName(t, m) }} <span v-if="m.is_you" class="ms-1 rounded bg-primary/10 px-1.5 py-px text-[10px] font-semibold uppercase text-primary-text">{{ $t('governance.you') }}</span></p>
                <p class="text-xs text-muted-foreground">{{ $t(m.seat === 1 ? 'governance.council.chair' : 'governance.council.member') }} · {{ $t('governance.council.joined', { date: joined(m.joined_at) }) }}</p>
              </div>
              <div class="text-end"><p class="text-sm font-semibold tabular-nums">{{ castBy(m.id) }}/{{ decided.length }}</p><p class="text-[11px] text-muted-foreground">{{ $t('governance.council.votesCast') }}</p></div>
            </li>
          </ul>
        </section>
        <aside class="mt-4 space-y-4 lg:mt-0">
          <section class="rounded-xl bg-card p-4 shadow-sm">
            <h2 class="text-sm font-semibold">{{ $t('governance.council.rules') }}</h2>
            <ul class="mt-2 list-disc space-y-2 ps-4 text-xs text-muted-foreground">
              <li>{{ $t('governance.council.ruleVotes', { needed: view.needed, seats: view.seats }) }}</li>
              <li>{{ $t('governance.council.ruleTime', { discussion: view.discussion_hours / 24, voting: view.voting_hours / 24 }) }}</li>
              <li>{{ $t('governance.council.rulePublic') }}</li>
              <li>{{ $t('governance.council.ruleWho') }}</li>
            </ul>
          </section>
          <section class="rounded-xl bg-card p-4 shadow-sm">
            <h2 class="text-sm font-semibold">{{ $t('governance.council.tryTitle') }}</h2>
            <p class="mt-1 text-xs text-muted-foreground">{{ $t(view.member ? 'governance.council.tryLearner' : 'governance.council.tryMember') }}</p>
            <AppButton class="mt-3 w-full" size="sm" variant="outline" :disabled="busy" @click="setMember(!view.member).catch(() => {})">{{ $t(view.member ? 'governance.council.stepOff' : 'governance.council.rejoin') }}</AppButton>
          </section>
          <section class="rounded-xl bg-governance-muted/60 p-4 text-xs leading-relaxed text-governance-dark">
            <h2 class="mb-1 text-sm font-semibold">{{ $t('governance.council.aboutTitle') }}</h2>
            <p>{{ $t('governance.council.aboutBody', { network: view.network_id }) }}</p>
            <div class="mt-3 flex flex-wrap gap-2">
              <AppButton size="sm" variant="outline" :disabled="busy || !view.proposals.length" @click="confirming = 'clear'">{{ $t('governance.council.clear') }}</AppButton>
              <AppButton size="sm" variant="ghost" :disabled="busy" @click="confirming = 'reset'">{{ $t('governance.council.reset') }}</AppButton>
            </div>
          </section>
        </aside>
      </div>
      <ConfirmDialog :open="confirming !== null" :title="$t(confirming === 'reset' ? 'governance.council.resetTitle' : 'governance.council.clearTitle')" :message="$t(confirming === 'reset' ? 'governance.council.resetBody' : 'governance.council.clearBody')" :confirm-label="$t(confirming === 'reset' ? 'governance.council.reset' : 'governance.council.clear')" confirm-variant="danger" :loading="busy" @confirm="confirm" @cancel="confirming = null" />
    </template>
    <p v-else-if="view" class="text-sm text-muted-foreground">{{ $t('governance.inactive.body') }}</p>
  </div>
</template>
