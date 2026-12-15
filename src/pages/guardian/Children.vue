<script setup lang="ts">
import GuardianInvitePreview from '@/components/guardian/GuardianInvitePreview.vue'
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useGuardian, childAge } from '@/composables/useGuardian'
import { AppTabs, AppButton, AppBadge, AppInput, AppModal, EmptyState, MotionList } from '@/components/ui'
import FamilyWeekPlanner from '@/components/guardian/FamilyWeekPlanner.vue'
import NotebookCover from '@/components/guardian/NotebookCover.vue'
import NotebookTime from '@/components/guardian/NotebookTime.vue'
import { useGuardianNotebookRefresh } from '@/composables/useGuardianNotebookRefresh'
import type { GuardianNotebook, LocalNotebook } from '@/types'
import { useSetting } from '@/composables/useSettings'
import PreferenceSourceBadge from '@/components/settings/PreferenceSourceBadge.vue'

const route = useRoute()
const router = useRouter()
const { t } = useI18n()
const { children, loaded, refreshLinks, getNotebook, localNotebooks, acceptInvite } = useGuardian()

const showAdd = ref(false)
const inviteCode = ref('')
const accepting = ref(false)
const addError = ref('')
const start = useSetting<string>('guardian.start_screen')
const selected = ref<string | null>(null)
watch(
  () => route.query.tab,
  (tab) => {
    if (tab === 'planner' || tab === 'notebooks') selected.value = tab
    else if (tab === undefined) selected.value = null
  },
  { immediate: true },
)
const activeTab = computed({
  get: () => selected.value ?? (start.ref.value === 'planner' ? 'planner' : 'notebooks'),
  set: value => { selected.value = value },
})
const tabs = computed(() => [
  { key: 'notebooks', label: t('guardian.notebook.notebooks') },
  { key: 'planner', label: t('guardian.notebook.planner') },
])

const contrast = useSetting<boolean>('guardian.high_contrast')
const startIsOverride = computed(() => start.ref.value === 'planner')
const contrastIsOverride = computed(() => contrast.ref.value === true)
const hasPreferenceOverride = computed(() => startIsOverride.value || contrastIsOverride.value)

async function resetGuardianPreferences() {
  await changePreference(
    Promise.all([
      typeof start.reset === 'function' ? start.reset() : start.set('notebooks'),
      typeof contrast.reset === 'function' ? contrast.reset() : contrast.set(false),
    ]).then(() => undefined),
  )
}
const notebooks = ref<Record<string, GuardianNotebook>>({})
const local = ref<LocalNotebook[]>([])
const readError = ref(false)
const cards = computed(() => children.value.filter(child => !local.value.some(book => book.child_key === child.peer_did)).map(child => ({
  child, book: notebooks.value[child.id],
})).sort((a, b) => Number(isHelp(b.book)) - Number(isHelp(a.book))))
function isHelp(book?: GuardianNotebook) {
  return book?.highlight?.item_kind === 'help_request' && book.highlight.evidence_level === 'help_request' && !book.highlight.seen_at
}
useGuardianNotebookRefresh(async () => {
  try {
    await refreshLinks()
    local.value = await localNotebooks()
  } catch {
    readError.value = true
    return
  }
  const readings = await Promise.allSettled(children.value.map(async child =>
    [child.id, await getNotebook(child.id)] as const,
  ))
  readError.value = readings.some(result => result.status === 'rejected')
  for (const result of readings) {
    if (result.status === 'fulfilled') notebooks.value[result.value[0]] = result.value[1]
  }
})
async function changePreference(change: Promise<void>) {
  try { await change } catch { readError.value = true }
}

// Arrived from a deep link (alexandria://guardian/accept?code=…): prefill the
// add-child modal so the parent can confirm, then drop the query so a refresh
// doesn't re-trigger it. A watcher (not just onMounted) also covers the case
// where the parent is already on this page when the link fires.
watch(
  () => route.query.accept,
  (code) => {
    if (typeof code === 'string' && code.trim()) {
      inviteCode.value = code.trim()
      showAdd.value = true
      void router.replace({ path: '/guardian', query: {} })
    }
  },
  { immediate: true },
)

async function submitInvite() {
  if (!inviteCode.value.trim()) return
  accepting.value = true
  addError.value = ''
  try {
    await acceptInvite(inviteCode.value.trim())
    inviteCode.value = ''
    showAdd.value = false
  } catch (e) {
    addError.value = String(e)
  } finally {
    accepting.value = false
  }
}

function statusLabel(status: string): string {
  if (status === 'active') return t('guardian.children.statusActive')
  if (status === 'pending') return t('guardian.consent.waiting')
  if (status === 'paused') return t('guardian.notebook.paused')
  return t('guardian.children.statusInactive')
}
</script>

<template>
  <div class="space-y-6">
    <header class="flex flex-wrap items-start justify-between gap-4">
      <h1 class="text-2xl font-bold text-foreground">{{ $t('guardian.notebook.notebooks') }}</h1>
      <div class="flex flex-wrap gap-2">
        <RouterLink to="/guardian/local-child" class="rounded-lg border border-border px-3 py-2 text-sm">{{ $t('guardian.notebook.createLocal') }}</RouterLink>
        <AppButton size="sm" @click="showAdd = true">{{ $t('guardian.children.linkChild') }}</AppButton>
      </div>
    </header>
    <div class="space-y-2 rounded-xl border border-border bg-card p-3 sm:p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <PreferenceSourceBadge
            provenance="personal_preference"
            :label="$t('guardian.preferences.scopeBadge')"
          />
          <PreferenceSourceBadge
            :provenance="hasPreferenceOverride ? 'custom_override' : 'inherited_default'"
            :label="$t(`guardian.preferences.provenance.${hasPreferenceOverride ? 'custom_override' : 'inherited_default'}`)"
            :show-reset="hasPreferenceOverride"
            :reset-label="$t('guardian.preferences.resetAll')"
            @reset="resetGuardianPreferences"
          />
        </div>
      </div>
      <div class="flex flex-wrap gap-x-6 gap-y-2 text-sm">
        <label class="flex items-center gap-2">
          <input type="checkbox" :checked="start.ref.value === 'planner'" @change="changePreference(start.set(($event.target as HTMLInputElement).checked ? 'planner' : 'notebooks'))">
          {{ $t('guardian.notebook.startPlanner') }}
        </label>
        <label class="flex items-center gap-2">
          <input type="checkbox" :checked="contrast.ref.value === true" @change="changePreference(contrast.set(($event.target as HTMLInputElement).checked))">
          {{ $t('guardian.notebook.contrast') }}
        </label>
      </div>
    </div>
    <p v-if="readError" role="status">{{ $t('guardian.notebook.unavailable') }}</p>
    <AppTabs v-model="activeTab" :tabs="tabs" />
    <section v-if="activeTab === 'planner'" role="tabpanel">
      <RouterLink v-for="{ child, book } in cards.filter(card => isHelp(card.book))" :key="child.id"
        :to="{ path: '/guardian/child/' + child.id, query: { evidence: book?.highlight?.id } }" class="mb-3 block rounded-lg border border-border p-3">
        {{ $t('guardian.notebook.help') }} · {{ book?.display_name || child.peer_display_name }} · {{ book?.highlight?.title || book?.highlight?.summary }}
      </RouterLink>
      <FamilyWeekPlanner />
    </section>
    <p v-else-if="!loaded" role="status">{{ $t('common.actions.loading') }}</p>
    <EmptyState v-else-if="!children.length && !local.length" :title="$t('guardian.children.emptyTitle')" :description="$t('guardian.children.emptyDescription')" />
    <MotionList v-else appear class="grid gap-4 sm:grid-cols-2">
      <button
        v-for="{ child, book } in cards" :key="child.id"
        class="notebook-card pressable flex items-start gap-4 rounded-xl border border-border bg-card p-4 text-start hover:border-primary/50"
        @click="router.push({ path: '/guardian/child/' + child.id, query: isHelp(book) ? { evidence: book?.highlight?.id } : {} })"
      >
        <NotebookCover :cover="book?.cover" />
        <span class="min-w-0 flex-1 space-y-1">
          <strong class="block break-words">{{ book?.display_name || child.peer_display_name || $t('guardian.children.unnamedChild') }}</strong>
          <span v-if="childAge(child) !== null" class="text-xs text-muted-foreground">{{ $t('guardian.children.ageShort', { age: childAge(child) }) }}</span>
          <AppBadge v-if="child.status !== 'active'" variant="secondary">{{ statusLabel(child.status) }}</AppBadge>
          <strong v-if="isHelp(book)" class="block text-sm">{{ $t('guardian.notebook.help') }}</strong>
          <span v-if="book?.highlight" class="block break-words text-sm">{{ book.highlight.title || book.highlight.summary }}</span>
          <NotebookTime :date="book?.last_received_at" />
        </span>
      </button>
      <button v-for="book in local" :key="book.child_key" class="notebook-card pressable flex items-center gap-4 rounded-xl border border-border bg-card p-4 text-start" @click="activeTab = 'planner'">
        <NotebookCover :cover="book.cover" />
        <span><strong class="block">{{ book.display_name }}</strong><span class="text-sm">{{ $t('guardian.notebook.planner') }}</span></span>
      </button>
    </MotionList>
    <!-- Add child modal -->
    <AppModal :open="showAdd" :title="$t('guardian.children.addModalTitle')" @close="showAdd = false">
      <div class="space-y-4">
        <p class="text-sm text-muted-foreground">
          {{ $t('guardian.consent.terms') }}
        </p>
        <AppInput
          v-model="inviteCode"
          :label="$t('guardian.children.inviteCodeLabel')"
          :placeholder="$t('guardian.children.inviteCodePlaceholder')"
        />
        <GuardianInvitePreview :code="inviteCode" />
        <p v-if="addError" class="text-sm text-error">{{ addError }}</p>
        <div class="flex justify-end gap-2">
          <AppButton variant="ghost" @click="showAdd = false">{{ $t('common.actions.cancel') }}</AppButton>
          <AppButton :loading="accepting" @click="submitInvite">{{ $t('guardian.children.linkChild') }}</AppButton>
        </div>
      </div>
    </AppModal>
  </div>
</template>
