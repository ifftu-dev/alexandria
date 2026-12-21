<script setup lang="ts">
import { computed, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useBylines, type BylineRole } from '@/composables/useBylines'
import { personName, profilePath, type BylinePerson } from '@/utils/byline'
import FolioArtworkSvg from '@/components/profile/FolioArtworkSvg.vue'
import PresenceDot from './PresenceDot.vue'
import { usePresence } from '@/composables/usePresence'
import type { PresencePlace } from '@/utils/presence'

/**
 * The people a card credits, in one line: "Asha Rao", "Asha Rao and Tom
 * Lee", "Asha Rao +2". The full list is in the tooltip and the accessible
 * label. `host` mode reads "Host: Asha · with Tom +1" for calls.
 */
const props = withDefaults(defineProps<{
  lead: BylinePerson | null | undefined
  co?: readonly BylinePerson[] | null
  role?: BylineRole
  mode?: 'team' | 'host'
  /** Open the lead's profile on click (inside a card that is itself a link). */
  linkable?: boolean
  /** Hide the initial badge, for dense rows. */
  bare?: boolean
  /** Show the lead's online dot, as a dot in this place. */
  presence?: PresencePlace
  /** Use only the published snapshot and its deterministic avatar. */
  teaching?: boolean
}>(), { co: () => [], role: 'instructor', mode: 'team', linkable: false, bare: false, presence: undefined })

const router = useRouter()
const { t } = useI18n()
const { byline, ariaLabel, ensure } = useBylines()

const people = computed(() => [props.lead, ...(props.co ?? [])])
watch(people, list => { if (!props.teaching) void ensure(list) }, { immediate: true })

const team = computed(() => byline(people.value, props.role, !props.teaching))
const host = computed(() => byline([props.lead], 'host'))
const guests = computed(() => (props.co?.length ? byline(props.co, 'member') : null))

/** Host mode: "Host: Asha", or the bare "Host" label when no one named them. */
const hostLine = computed(() => {
  if (!props.lead) return null
  return host.value.named ? t('common.byline.hostPrefix', { name: host.value.text }) : host.value.text
})
const guestLine = computed(() => (guests.value ? t('common.byline.with', { names: guests.value.text }) : null))

const text = computed(() => props.mode === 'host'
  ? [hostLine.value, guestLine.value].filter(Boolean).join(' · ')
  : team.value.text)
const full = computed(() => props.mode === 'host'
  ? [
      host.value.named ? ariaLabel(host.value.full, 'host') : hostLine.value,
      guests.value ? ariaLabel(guests.value.full, 'member') : null,
    ].filter(Boolean).join('; ')
  : ariaLabel(team.value.full, props.role))

const initial = computed(() => personName(props.lead)?.replace(/^@/, '').charAt(0).toUpperCase() || null)
const path = computed(() => (props.linkable ? profilePath(props.lead) : null))
const { presenceFor } = usePresence()
const dot = computed(() => (props.presence ? presenceFor(props.lead?.did, props.presence) : null))

/** Only a linked byline takes the click; otherwise it falls through to the card. */
function open(event: MouseEvent) {
  if (!path.value) return
  event.stopPropagation()
  event.preventDefault()
  void router.push(path.value)
}
</script>

<template>
  <component
    :is="path ? 'button' : 'span'"
    :type="path ? 'button' : undefined"
    class="person-byline"
    :class="{ 'person-byline--link': path }"
    :title="full"
    :aria-label="path ? full : undefined"
    data-testid="person-byline"
    @click="open"
  >
    <span v-if="!bare" class="person-byline__avatar" aria-hidden="true">
      <FolioArtworkSvg v-if="teaching && lead?.did && initial" :seed="lead.did" aspect="square" :grain="false" class="person-byline__folio" />
      <span v-else-if="initial">{{ initial }}</span>
      <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="8" r="3.5" /><path d="M5 21v-1.5a7 7 0 0 1 14 0V21" /></svg>
      <PresenceDot v-if="dot" :state="dot" size="xs" />
    </span>
    <PresenceDot v-if="bare && dot" :state="dot" size="sm" inline />
    <span v-if="!path" class="sr-only">{{ full }}</span>
    <span class="person-byline__text descender-room" aria-hidden="true">{{ text }}</span>
  </component>
</template>

<style scoped>
.person-byline {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  min-width: 0;
  max-width: 100%;
  background: none;
  border: 0;
  padding: 0;
  margin: 0;
  font: inherit;
  font-size: 0.75rem;
  color: var(--app-muted-foreground);
  text-align: start;
}

.person-byline--link { cursor: pointer; }

.person-byline--link:hover .person-byline__text {
  color: var(--app-primary-ink);
  text-decoration: underline;
}

.person-byline__avatar {
  width: 1.375rem;
  height: 1.375rem;
  border-radius: 50%;
  background: linear-gradient(135deg, var(--app-primary), var(--app-accent));
  color: white;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  position: relative;
  font-size: 0.5rem;
  font-weight: 700;
}

.person-byline__avatar svg {
  width: 0.75rem;
  height: 0.75rem;
}

.person-byline__avatar .person-byline__folio {
  width: 100%;
  height: 100%;
  border-radius: inherit;
}

.person-byline__text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}
</style>
