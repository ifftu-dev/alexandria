<script setup lang="ts">
// Opportunities (spec area 1): the openings the learner opened, newest first,
// in the inbox's row style, and the organisations whose openings this device
// can read. Only the learner sees this list; Remove deletes the local copy
// and nothing else.
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppModal, EmptyState } from '@/components/ui'
import OrgMark from '@/components/interviews/OrgMark.vue'
import VerificationBadge from '@/components/opportunities/VerificationBadge.vue'
import OrganisationsOff from '@/components/opportunities/OrganisationsOff.vue'
import { useOrganisationsOn } from '@/composables/useOrganisationsOn'
import { useOpportunities } from '@/composables/useOpportunities'
import { useDeepLinks } from '@/deeplink/useDeepLinks'
import { parseDeepLink } from '@/deeplink/parse'
import { orgOpeningsPath } from '@/utils/opportunity'
import type { DeepReadonly } from 'vue'
import type { KnownOrganisation, Opportunity } from '@/types'

const router = useRouter()
const { t } = useI18n()
const opportunities = useOpportunities()
const organisationsOn = useOrganisationsOn()

const phase = ref<'loading' | 'ready' | 'failed'>('loading')
const organisations = ref<KnownOrganisation[]>([])
const removed = ref('')
const items = computed(() => opportunities.opportunities.value)

async function load() {
  phase.value = 'loading'
  try {
    await opportunities.load()
    phase.value = 'ready'
  } catch {
    phase.value = 'failed'
  }
  organisations.value = await opportunities.knownOrganisations().catch(() => [])
}

onMounted(() => { void load() })

function payLine(item: DeepReadonly<Opportunity>): string {
  const basis = item.pay_basis ? t(`opportunities.page.payBasis.${item.pay_basis}`) : ''
  const pay = basis && item.pay_range ? t('opportunities.page.payWithBasis', { basis, range: item.pay_range }) : basis || item.pay_range
  return [item.organisation, pay].filter(Boolean).join(' · ')
}

async function remove(item: DeepReadonly<Opportunity>) {
  await opportunities.remove(item.id)
  removed.value = t('opportunities.list.removed', { title: item.title })
  organisations.value = await opportunities.knownOrganisations().catch(() => organisations.value)
}

// Paste a link: the same door a link from outside the app comes through.
const pasting = ref(false)
const pasted = ref('')
const pasteError = ref('')
async function openPasted() {
  const link = pasted.value.trim()
  if (parseDeepLink(link)?.kind !== 'opportunity') {
    pasteError.value = t('opportunities.list.pasteInvalid')
    return
  }
  pasting.value = false
  pasted.value = ''
  pasteError.value = ''
  await useDeepLinks().openLink(link)
}
</script>

<template>
  <div class="mx-auto max-w-6xl space-y-4" data-testid="opportunities-page">
    <header class="flex flex-wrap items-end justify-between gap-3">
      <div class="min-w-0">
        <h1 class="text-xl font-bold text-foreground">{{ t('opportunities.list.title') }}</h1>
        <p class="mt-1 text-sm text-muted-foreground">{{ t('opportunities.list.subtitle') }}</p>
      </div>
      <div v-if="phase === 'ready' && items.length" class="flex flex-wrap gap-2">
        <AppButton class="touch-hit" variant="outline" size="sm" @click="pasting = true">{{ t('opportunities.list.paste') }}</AppButton>
        <AppButton class="touch-hit" variant="outline" size="sm" @click="router.push('/settings/organisations')">{{ t('opportunities.list.browse') }}</AppButton>
      </div>
    </header>

    <OrganisationsOff v-if="!organisationsOn" />
    <p role="status" class="text-sm text-muted-foreground" :class="removed ? '' : 'sr-only'">{{ removed }}</p>

    <ul v-if="phase === 'loading'" class="divide-y divide-border rounded-lg border border-border bg-card" role="status" :aria-label="t('opportunities.list.loading')">
      <li v-for="i in 3" :key="i" class="flex animate-pulse items-center gap-3 px-3 py-3 md:px-4" data-progress>
        <div class="h-9 w-9 rounded-lg bg-muted" />
        <div class="flex-1 space-y-2"><div class="h-4 w-2/3 rounded bg-muted" /><div class="h-3 w-1/3 rounded bg-muted/70" /></div>
      </li>
    </ul>

    <EmptyState v-else-if="phase === 'failed'" illustration="network" :title="t('opportunities.list.failed')">
      <template #action><AppButton class="max-md:min-h-11" @click="load">{{ t('opportunities.page.retry') }}</AppButton></template>
    </EmptyState>

    <EmptyState v-else-if="!items.length" illustration="inbox" :title="t('opportunities.list.emptyTitle')" :description="t('opportunities.list.emptyBody')" data-testid="opportunities-empty">
      <template #action>
        <div class="flex flex-wrap justify-center gap-2">
          <AppButton class="max-md:min-h-11" @click="router.push('/settings/organisations')">{{ t('opportunities.list.browse') }}</AppButton>
          <AppButton class="max-md:min-h-11" variant="outline" @click="pasting = true">{{ t('opportunities.list.paste') }}</AppButton>
        </div>
      </template>
    </EmptyState>

    <div v-else class="grid items-start gap-5 lg:grid-cols-[minmax(0,1fr)_20rem]">
      <section class="min-w-0 space-y-2">
        <!-- Applications (spec area 3) join this page as their own section above. -->
        <h2 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('opportunities.list.opened', { count: items.length }) }}</h2>
        <ul class="divide-y divide-border rounded-lg border border-border bg-card">
          <li v-for="item in items" :key="item.id" class="flex items-center" data-opportunity-row>
            <RouterLink :to="`/opportunities/${encodeURIComponent(item.id)}`" class="flex min-w-0 flex-1 items-center gap-3 px-3 py-3 text-start transition-colors hover:bg-muted/40 md:px-4" :class="{ 'opacity-80': item.closed_at }">
              <OrgMark :name="item.organisation" size="sm" />
              <span class="min-w-0 flex-1">
                <span class="flex flex-wrap items-center gap-x-2 gap-y-0.5">
                  <span class="truncate text-sm font-medium text-foreground">{{ item.title }}</span>
                  <span v-if="item.closed_at" class="badge badge-secondary">{{ t('opportunities.page.closedBadge') }}</span>
                </span>
                <span class="mt-0.5 block truncate text-xs text-muted-foreground" dir="auto">{{ payLine(item) }}</span>
              </span>
              <span class="hidden shrink-0 sm:inline-flex"><VerificationBadge :level="item.verification_level" /></span>
            </RouterLink>
            <button type="button" class="me-2 grid h-11 w-11 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-muted/50 hover:text-foreground"
              :aria-label="t('opportunities.list.remove', { title: item.title })" @click="remove(item)">
              <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" /></svg>
            </button>
          </li>
        </ul>
      </section>
      <aside v-if="organisations.length" class="space-y-2">
        <h2 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('opportunities.list.fromOrgs') }}</h2>
        <ul class="divide-y divide-border rounded-lg border border-border bg-card">
          <li v-for="org in organisations" :key="`${org.cloud_origin}/${org.org_id}`">
            <RouterLink :to="orgOpeningsPath(org)" class="flex w-full items-center gap-3 px-3 py-3 text-start hover:bg-muted/40 md:px-4">
              <OrgMark :name="org.name" size="sm" />
              <span class="min-w-0 flex-1 truncate text-sm font-medium text-foreground">{{ org.name }}</span>
              <span class="text-xs text-muted-foreground">{{ t('opportunities.orgs.openings') }}</span>
              <svg class="h-4 w-4 shrink-0 text-muted-foreground rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" /></svg>
            </RouterLink>
          </li>
        </ul>
        <p class="px-1 text-xs text-muted-foreground">{{ t('opportunities.list.fromOrgsNote') }}</p>
      </aside>
    </div>

    <AppModal :open="pasting" :title="t('opportunities.list.paste')" phone-sheet max-width="30rem" @close="pasting = false">
      <form class="space-y-3" @submit.prevent="openPasted">
        <p class="text-sm text-muted-foreground">{{ t('opportunities.list.pasteHint') }}</p>
        <AppInput v-model="pasted" :aria-label="t('opportunities.list.paste')" placeholder="alexandria://opportunity?…" />
        <p v-if="pasteError" role="alert" class="text-xs text-destructive">{{ pasteError }}</p>
        <div class="flex justify-end gap-2">
          <AppButton class="max-md:min-h-11" type="button" variant="ghost" @click="pasting = false">{{ t('opportunities.apply.close') }}</AppButton>
          <AppButton class="max-md:min-h-11" type="submit" :disabled="!pasted.trim()">{{ t('opportunities.link.open') }}</AppButton>
        </div>
      </form>
    </AppModal>
  </div>
</template>

<style scoped>
/* Small buttons keep their look; on touch screens the hit area reaches 44 px. */
.touch-hit { position: relative; }
.touch-hit::after { content: ''; position: absolute; inset-inline: 0; top: 50%; height: 2.75rem; transform: translateY(-50%); }
</style>
