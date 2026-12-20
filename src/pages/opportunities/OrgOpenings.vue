<script setup lang="ts">
// Settings → Organisations → an organisation's Openings (spec area 1): its
// public directory, read anonymously with the organisation id and a page
// window. Opening an entry reads that listing the same way a link does.
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppButton, EmptyState } from '@/components/ui'
import OrgMark from '@/components/interviews/OrgMark.vue'
import VerificationBadge from '@/components/opportunities/VerificationBadge.vue'
import OrganisationsOff from '@/components/opportunities/OrganisationsOff.vue'
import { organisationsOff } from '@/composables/useOrganisationsOn'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { OPENING_PATH, useOpportunities } from '@/composables/useOpportunities'
import { shortDate } from '@/utils/opportunity'
import type { DirectoryOpening, KnownOrganisation } from '@/types'

const route = useRoute()
const router = useRouter()
const { t, locale } = useI18n()
const opportunities = useOpportunities()

const org = computed(() => String(route.params.org))
const cloud = computed(() => (typeof route.query.cloud === 'string' ? route.query.cloud : null))
const phase = ref<'loading' | 'ready' | 'failed' | 'off'>('loading')
const items = ref<DirectoryOpening[]>([])
const origin = ref<string | null>(null)
const nextOffset = ref<number | null>(null)
const more = ref(false)
const known = ref<KnownOrganisation | null>(null)
const name = computed(() => known.value?.name || (typeof route.query.name === 'string' ? route.query.name : '') || items.value[0]?.organisation || t('opportunities.orgs.unnamed'))

usePhoneTopBar(() => ({ title: t('opportunities.orgs.openings'), backTo: '/settings/organisations' }))

async function load() {
  phase.value = 'loading'
  const all = await opportunities.knownOrganisations().catch(() => [])
  known.value = all.find((o) => o.org_id === org.value && (!cloud.value || o.cloud_origin === cloud.value)) ?? null
  try {
    const page = await opportunities.directory(org.value, cloud.value)
    items.value = page.items
    origin.value = page.cloud_origin
    nextOffset.value = page.next_offset
    phase.value = 'ready'
  } catch (cause) {
    phase.value = organisationsOff(cause) ? 'off' : 'failed'
  }
}

async function loadMore() {
  if (nextOffset.value === null) return
  more.value = true
  try {
    const page = await opportunities.directory(org.value, cloud.value, nextOffset.value)
    items.value = [...items.value, ...page.items]
    nextOffset.value = page.next_offset
  } catch {
    nextOffset.value = null
  } finally {
    more.value = false
  }
}

onMounted(() => { void load() })

async function open(item: DirectoryOpening) {
  if (item.opportunity_id) {
    await router.push(`/opportunities/${encodeURIComponent(item.opportunity_id)}`)
    return
  }
  if (!origin.value) return
  opportunities.stage({ cloud: origin.value, org: org.value, listing: item.listing_id, source: 'directory' })
  await router.push(OPENING_PATH)
}
</script>

<template>
  <div class="mx-auto max-w-6xl space-y-4" data-testid="org-openings">
    <RouterLink to="/settings/organisations" class="hidden items-center gap-1.5 text-xs font-medium text-muted-foreground hover:text-foreground md:inline-flex">
      <svg class="h-3.5 w-3.5 rtl:-scale-x-100" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" /></svg>
      {{ t('opportunities.orgs.back') }}
    </RouterLink>
    <header class="flex items-center gap-3">
      <OrgMark :name="name" />
      <div class="min-w-0 flex-1">
        <h1 class="text-xl font-bold text-foreground">{{ name }}</h1>
        <div v-if="known" class="mt-1 flex flex-wrap items-center gap-2">
          <VerificationBadge :level="known.verification_level" />
          <span v-if="known.domain" class="text-xs text-muted-foreground">{{ known.domain }}</span>
        </div>
      </div>
    </header>

    <section class="max-w-3xl space-y-2">
      <h2 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
        {{ phase === 'ready' && items.length ? t('opportunities.orgs.openingsCount', { count: items.length }) : t('opportunities.orgs.openings') }}
      </h2>
      <ul v-if="phase === 'loading'" class="divide-y divide-border rounded-lg border border-border bg-card" role="status" :aria-label="t('opportunities.list.loading')">
        <li v-for="i in 3" :key="i" class="animate-pulse space-y-2 px-3 py-3 md:px-4" data-progress>
          <div class="h-4 w-2/3 rounded bg-muted" /><div class="h-3 w-1/3 rounded bg-muted/70" />
        </li>
      </ul>
      <OrganisationsOff v-else-if="phase === 'off'" />
      <EmptyState v-else-if="phase === 'failed'" illustration="network" :title="t('opportunities.orgs.failedTitle', { org: name })" :description="t('opportunities.orgs.failedBody')" data-testid="org-openings-failed">
        <template #action><AppButton class="max-md:min-h-11" @click="load">{{ t('opportunities.page.retry') }}</AppButton></template>
      </EmptyState>
      <EmptyState v-else-if="!items.length" illustration="inbox" :title="t('opportunities.orgs.noneTitle')" :description="t('opportunities.orgs.noneBody', { org: name })">
        <template #action><AppButton class="max-md:min-h-11" variant="outline" @click="router.push('/opportunities')">{{ t('opportunities.list.title') }}</AppButton></template>
      </EmptyState>
      <template v-else>
        <ul class="divide-y divide-border rounded-lg border border-border bg-card">
          <li v-for="item in items" :key="item.listing_id">
            <button type="button" class="flex min-h-11 w-full items-center gap-3 px-3 py-3 text-start transition-colors hover:bg-muted/40 md:px-4" data-directory-row @click="open(item)">
              <span class="min-w-0 flex-1">
                <span class="flex flex-wrap items-center gap-x-2 gap-y-0.5">
                  <span class="text-sm font-medium text-foreground">{{ item.title }}</span>
                  <span v-if="item.opportunity_id" class="badge badge-secondary">{{ t('opportunities.orgs.opened') }}</span>
                </span>
                <span class="mt-0.5 block text-xs text-muted-foreground">
                  {{ [item.location, item.closes_at ? t('opportunities.page.closes', { date: shortDate(item.closes_at, locale) }) : ''].filter(Boolean).join(' · ') }}
                </span>
              </span>
              <svg class="h-4 w-4 shrink-0 text-muted-foreground rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" /></svg>
            </button>
          </li>
        </ul>
        <AppButton v-if="nextOffset !== null" class="max-md:min-h-11" variant="outline" size="sm" :loading="more" @click="loadMore">{{ t('opportunities.orgs.more') }}</AppButton>
        <p class="px-1 text-xs text-muted-foreground">{{ t('opportunities.orgs.browsingNote', { org: name }) }}</p>
      </template>
    </section>
  </div>
</template>
