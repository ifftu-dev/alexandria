<script setup lang="ts">
// Find a person by name or @username. Search returns public profiles only:
// the ones this device has met, plus an exact @username looked up on the
// network. A private profile is reached only through a pasted ID or invite
// link, and the ID itself is never printed.
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useDisplayNames } from '@/composables/useDisplayNames'
import { extractDid, usernameQuery } from '@/utils/personSearch'
import type { PublicProfile } from '@/types'
import AppButton from './AppButton.vue'
import AppSpinner from './AppSpinner.vue'
import PersonAvatar from './PersonAvatar.vue'

export interface FoundPerson {
  did: string
  /** Display name, else null. */
  name: string | null
  username: string | null
  /** Reached by a pasted ID: the profile does not show up in search. */
  private: boolean
}

const props = withDefaults(defineProps<{
  /** Accessible name of the search box. */
  label: string
  /** What the button on each person does ("Add", "Invite"). */
  action: string
  /** DIDs already added: shown as such instead of with the action. */
  added?: readonly string[]
  /** When set, the no-match state offers this link button (emits `copyLink`). */
  linkLabel?: string
  busy?: boolean
}>(), { added: () => [], linkLabel: undefined, busy: false })

const emit = defineEmits<{ pick: [person: FoundPerson], copyLink: [] }>()

const { t } = useI18n()
const { invoke } = useLocalApi()
const names = useDisplayNames()

const query = ref('')
const pastedDid = computed(() => extractDid(query.value))
const text = computed(() => query.value.trim().replace(/^@/, ''))

const suggestions = ref<FoundPerson[]>([])
const local = ref<FoundPerson[]>([])
const remote = ref<FoundPerson | null>(null)
const lookingUp = ref(false)
const localPending = ref(false)
const byId = ref<FoundPerson | null>(null)
const byIdState = ref<'idle' | 'loading' | 'public' | 'private' | 'unreached'>('idle')

const fromProfile = (p: PublicProfile, isPrivate = false): FoundPerson => ({
  did: p.did, name: p.display_name?.trim() || null, username: p.username?.trim() || null, private: isPrivate,
})
const nameFor = (p: FoundPerson) => p.name ?? (p.username ? `@${p.username}` : t('common.people.privateProfile'))
const results = computed(() => remote.value ? [remote.value, ...local.value.filter(p => p.did !== remote.value?.did)] : local.value)

onMounted(async () => {
  suggestions.value = (await invoke<PublicProfile[]>('search_people', { query: '', limit: 3 }).catch(() => [])).map(p => fromProfile(p))
})

let localTimer: ReturnType<typeof setTimeout> | undefined
let remoteTimer: ReturnType<typeof setTimeout> | undefined
let generation = 0
onBeforeUnmount(() => { clearTimeout(localTimer); clearTimeout(remoteTimer); generation++ })

watch(query, () => {
  const run = ++generation
  clearTimeout(localTimer)
  clearTimeout(remoteTimer)
  remote.value = null
  lookingUp.value = false
  localPending.value = false
  if (pastedDid.value) {
    local.value = []
    void resolveId(pastedDid.value, run)
    return
  }
  byId.value = null
  byIdState.value = 'idle'
  if (!text.value) { local.value = []; return }
  localPending.value = true
  localTimer = setTimeout(async () => {
    const found = await invoke<PublicProfile[]>('search_people', { query: text.value, limit: 8 }).catch(() => [])
    if (run !== generation) return
    local.value = found.map(p => fromProfile(p))
    localPending.value = false
  }, 120)
  const handle = usernameQuery(text.value)
  if (!handle) return
  lookingUp.value = true
  remoteTimer = setTimeout(async () => {
    try {
      const profile = await invoke<PublicProfile>('fetch_user_profile', { did: null, username: handle, force: false })
      if (run === generation && profile.username?.toLowerCase() === handle) remote.value = fromProfile(profile)
    } catch {
      // Not found, private or unreachable: search shows public profiles only.
    } finally {
      if (run === generation) lookingUp.value = false
    }
  }, 400)
})

async function resolveId(did: string, run: number) {
  byIdState.value = 'loading'
  byId.value = { did, name: null, username: null, private: true }
  try {
    const profile = await invoke<PublicProfile>('fetch_user_profile', { did, username: null, force: false })
    if (run !== generation) return
    byId.value = fromProfile(profile)
    byIdState.value = 'public'
    return
  } catch (cause) {
    if (run !== generation) return
    byIdState.value = /private/i.test(String(cause)) ? 'private' : 'unreached'
  }
  // A private profile is named from what this device already knows.
  await names.ensureNames([did])
  if (run !== generation) return
  byId.value = {
    did,
    name: names.hasName(did) ? names.displayName(did) : null,
    username: names.username(did),
    private: true,
  }
}

function pick(person: FoundPerson) {
  if (props.busy) return
  emit('pick', person)
  query.value = ''
}
</script>

<template>
  <div class="person-search space-y-3">
    <label class="relative block">
      <svg class="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="11" cy="11" r="7" /><path stroke-linecap="round" d="m20 20-3.5-3.5" /></svg>
      <input
        v-model="query"
        type="search"
        :aria-label="label"
        :placeholder="t('common.people.placeholder')"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        class="min-h-11 w-full rounded-lg border border-border bg-background pe-3 ps-9 text-sm text-foreground placeholder:text-muted-foreground focus:border-primary focus:outline-none"
      >
    </label>

    <!-- Pasted ID or invite link -->
    <div v-if="pastedDid && byId" class="space-y-2" data-testid="person-by-id">
      <p class="text-xs font-medium text-muted-foreground">{{ t('common.people.foundById') }}</p>
      <div class="ps-row ps-row--hi">
        <PersonAvatar :name="nameFor(byId)" :seed="byId.did" />
        <span class="min-w-0 flex-1">
          <strong class="block truncate text-sm leading-5">{{ byIdState === 'loading' ? t('common.people.lookingUp') : nameFor(byId) }}</strong>
          <span v-if="byIdState !== 'loading'" class="flex items-center gap-1 text-xs leading-5 text-muted-foreground">
            <svg v-if="byId.private" class="h-3 w-3 flex-none" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></svg>
            <span class="truncate">{{ byId.private ? t('common.people.privateProfile') : byId.username ? `@${byId.username}` : t('common.people.publicProfile') }}</span>
          </span>
        </span>
        <span v-if="added.includes(byId.did)" class="text-xs text-muted-foreground">{{ t('common.people.added') }}</span>
        <AppButton v-else size="xs" :disabled="busy || byIdState === 'loading'" @click="pick(byId)">{{ action }}</AppButton>
      </div>
      <p v-if="byIdState === 'unreached'" class="text-xs text-muted-foreground">{{ t('common.people.unreached') }}</p>
    </div>

    <!-- Empty: people this device has met -->
    <template v-else-if="!text">
      <template v-if="suggestions.length">
        <p class="text-xs font-medium text-muted-foreground">{{ t('common.people.known') }}</p>
        <ul class="space-y-1">
          <li v-for="p in suggestions" :key="p.did" class="ps-row">
            <PersonAvatar :name="nameFor(p)" :seed="p.did" />
            <span class="min-w-0 flex-1"><strong class="block truncate text-sm leading-5">{{ nameFor(p) }}</strong><span v-if="p.name && p.username" class="block truncate text-xs leading-5 text-muted-foreground">@{{ p.username }}</span></span>
            <span v-if="added.includes(p.did)" class="text-xs text-muted-foreground">{{ t('common.people.added') }}</span>
            <AppButton v-else size="xs" variant="outline" :disabled="busy" @click="pick(p)">{{ action }}</AppButton>
          </li>
        </ul>
      </template>
      <p class="ps-hint">
        <svg class="h-4 w-4 flex-none" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></svg>
        <span>{{ t('common.people.privateHint') }}</span>
      </p>
    </template>

    <!-- Matches -->
    <template v-else-if="results.length || lookingUp || localPending">
      <p v-if="results.length" class="text-xs font-medium text-muted-foreground">{{ t('common.people.publicCount', { count: results.length }, results.length) }}</p>
      <ul class="space-y-1">
        <li v-for="(p, i) in results" :key="p.did" class="ps-row" :class="{ 'ps-row--hi': i === 0 }">
          <PersonAvatar :name="nameFor(p)" :seed="p.did" />
          <span class="min-w-0 flex-1"><strong class="block truncate text-sm leading-5">{{ nameFor(p) }}</strong><span v-if="p.name && p.username" class="block truncate text-xs leading-5 text-muted-foreground">@{{ p.username }}</span></span>
          <span v-if="added.includes(p.did)" class="text-xs text-muted-foreground">{{ t('common.people.added') }}</span>
          <AppButton v-else size="xs" :variant="i === 0 ? 'primary' : 'outline'" :disabled="busy" @click="pick(p)">{{ action }}</AppButton>
        </li>
      </ul>
      <div v-if="lookingUp" class="flex items-center gap-2 px-2 text-xs text-muted-foreground" role="status">
        <AppSpinner size="sm" />{{ t('common.people.searching') }}
      </div>
      <p v-else-if="results.length" class="text-xs text-muted-foreground">{{ t('common.people.notListed') }}</p>
    </template>

    <!-- No public match -->
    <div v-else class="ps-none" role="status">
      <svg class="mx-auto h-10 w-10 text-primary/70" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><circle cx="10" cy="8" r="4" /><path d="M3 20a7 7 0 0 1 11-5.7" /><rect x="15" y="15" width="7" height="6" rx="1.5" /><path d="M16.5 15v-1.5a2 2 0 0 1 4 0V15" /></svg>
      <p class="mt-2 break-words text-sm font-semibold">{{ t('common.people.noMatch', { query: query.trim() }) }}</p>
      <p class="mt-1 text-xs text-muted-foreground">{{ linkLabel ? t('common.people.noMatchHintLink') : t('common.people.noMatchHint') }}</p>
      <AppButton v-if="linkLabel" size="sm" variant="outline" class="mt-3" @click="emit('copyLink')">{{ linkLabel }}</AppButton>
    </div>
  </div>
</template>

<style scoped>
.ps-row { display: flex; align-items: center; gap: .75rem; min-width: 0; padding: .5rem; border-radius: var(--radius); }
.ps-row--hi { background: color-mix(in srgb, var(--app-primary) 9%, transparent); }
.ps-hint {
  display: flex; gap: .5rem; align-items: flex-start; padding: .625rem .75rem; border-radius: var(--radius);
  background: var(--app-muted); color: var(--app-muted-foreground); font-size: .75rem; line-height: 1.4;
}
.ps-none { padding: 1.25rem 1rem; text-align: center; border: 1px dashed var(--app-border); border-radius: var(--radius-lg); }
</style>
