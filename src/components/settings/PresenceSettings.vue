<script setup lang="ts">
// Online status choices. `self` is a learner's own card in Settings →
// Security & Privacy; `child` is the same card for a supervised account,
// whose choices are the guardian's (read-only here); `guardian` is the
// guardian's card on the child page's Privacy tab, which sets the child's
// choices over the guardian link. Each choice says what people will see, in
// plain words, and the recommended one is marked.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import AppSwitch from '@/components/ui/AppSwitch.vue'
import PresenceDot from '@/components/ui/PresenceDot.vue'
import { usePresence } from '@/composables/usePresence'
import {
  DEFAULT_PLACES,
  PRESENCE_PLACES,
  RECOMMENDED_CHILD_RULES,
  lastSeenDot,
  type Audience,
  type ChildAudience,
  type ChildLastSeen,
  type ChildRules,
  type LastSeenFormat,
  type Presence,
  type PresencePlace,
} from '@/utils/presence'

const props = withDefaults(defineProps<{
  variant?: 'self' | 'child' | 'guardian'
  /** Guardian variant: the child's name and the links the choice applies to. */
  childName?: string
  linkIds?: readonly string[]
}>(), { variant: 'self', childName: '', linkIds: () => [] })
/** Guardian variant: the child's choices, once loaded and after each save. */
const emit = defineEmits<{ change: [rules: ChildRules] }>()

const { t, locale } = useI18n()
const presence = usePresence()

const FORMATS: readonly LastSeenFormat[] = ['roughly', 'recently', 'exact']
const CHILD_SEEN: readonly ChildLastSeen[] = ['hidden', ...FORMATS]
const SELF_OPTIONS: readonly Audience[] = ['everyone', 'shared', 'nobody']
const CHILD_OPTIONS: readonly ChildAudience[] = ['shared', 'guardian', 'nobody']

const MINUTE = 60
const DAY = 86_400

/** What a format looks like for someone who left `ago` seconds ago. */
function sample(format: LastSeenFormat, ago: number): Presence | null {
  const now = presence.now.value
  return lastSeenDot(now - ago, format, now, t, locale.value)
}
/** Two sample people: one 15 minutes ago, one eight days ago. */
function samples(format: LastSeenFormat) {
  return [
    { name: t('settings.presence.format.sampleA'), dot: sample(format, 15 * MINUTE) },
    { name: t('settings.presence.format.sampleB'), dot: sample(format, 8 * DAY + 5 * 3600) },
  ]
}
const formatTitle = (f: ChildLastSeen) => t(`settings.presence.format.${f}`)
const formatExample = (f: ChildLastSeen) => t(`settings.presence.format.${f}Example`)

const audience = computed(() => presence.audience.value)
const lastSeen = computed(() => presence.lastSeen.value)
const hide = computed(() => presence.hideLastSeen.value)
const legend = computed<Presence[]>(() => [
  { kind: 'open', label: t('settings.presence.openNow') },
  ...(hide.value ? [] : [sample(lastSeen.value, 15 * MINUTE), sample(lastSeen.value, 187 * MINUTE)].filter((p): p is Presence => !!p)),
])

const places = computed(() => presence.places.value)
const changedPlaces = computed(() => PRESENCE_PLACES.some(p => places.value.has(p) !== DEFAULT_PLACES.includes(p)))
function togglePlace(place: PresencePlace, on: boolean) {
  void presence.setPlaces(PRESENCE_PLACES.filter(p => (p === place ? on : places.value.has(p))))
}

// ── Child (read-only) ──────────────────────────────────────────────
const mine = computed(() => presence.mine.value)
const guardianName = computed(() => mine.value?.guardian_name || t('settings.presence.child.yourGuardian'))
const childRulesNow = computed<ChildRules>(() => mine.value?.rules ?? RECOMMENDED_CHILD_RULES)
const childWho = computed(() => {
  const a = childRulesNow.value.audience
  if (a === 'nobody') return t('settings.presence.child.nobodySees')
  const who = a === 'shared'
    ? t('settings.presence.child.whoShared', { guardian: guardianName.value })
    : t('settings.presence.child.whoOnly', { guardian: guardianName.value })
  return t('settings.presence.child.canSee', { who })
})
const childSelfSample = computed(() => {
  const seen = childRulesNow.value.last_seen
  return seen === 'hidden' ? null : sample(seen, 15 * MINUTE)
})

// ── Guardian ───────────────────────────────────────────────────────
const rules = ref<ChildRules>({ ...RECOMMENDED_CHILD_RULES })
const saveError = ref(false)
watch(() => [props.variant, props.linkIds[0]] as const, async ([variant, first]) => {
  if (variant !== 'guardian' || !first) return
  try { rules.value = await presence.childRules(first) } catch { /* Keep the recommended choices on screen. */ }
  emit('change', rules.value)
}, { immediate: true })
async function setRules(next: Partial<ChildRules>) {
  const previous = rules.value
  rules.value = { ...rules.value, ...next }
  saveError.value = false
  try {
    await presence.setChildRules(props.linkIds, rules.value)
    emit('change', rules.value)
  } catch {
    rules.value = previous
    saveError.value = true
  }
}
const guardianSample = computed(() => rules.value.last_seen === 'hidden' ? null : sample(rules.value.last_seen, 15 * MINUTE))
const childInitial = computed(() => props.childName.charAt(0).toUpperCase())
</script>

<template>
  <div class="rounded-xl border border-border bg-card p-4 sm:p-5 space-y-5" data-testid="presence-settings" :data-variant="variant" :data-tour="variant === 'guardian' ? 'child-presence' : 'presence-settings'">
    <div class="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
      <div class="min-w-0 flex-1 basis-64">
        <h3 class="text-base font-semibold text-foreground">{{ variant === 'guardian' ? t('settings.presence.guardian.title', { child: childName }) : t('settings.presence.title') }}</h3>
        <p class="mt-1 text-sm text-muted-foreground">
          {{ variant === 'guardian' ? t('settings.presence.guardian.intro', { child: childName }) : t('settings.presence.intro') }}
        </p>
      </div>
      <ul v-if="variant === 'self'" class="flex flex-wrap gap-1.5" :aria-label="t('settings.presence.legendLabel')" data-testid="presence-legend">
        <li v-for="l in legend" :key="l.label" class="inline-flex items-center gap-1.5 rounded-full bg-muted/70 px-2.5 py-1 text-xs text-foreground">
          <PresenceDot :state="l" size="sm" inline />{{ l.label }}
        </li>
      </ul>
    </div>

    <!-- Who can see -->
    <fieldset v-if="variant === 'self'" class="space-y-2" data-tour="presence-audience">
      <legend class="mb-2 text-sm font-medium text-foreground">{{ t('settings.presence.who.title') }}</legend>
      <div class="grid gap-2 lg:grid-cols-3">
        <label v-for="o in SELF_OPTIONS" :key="o" class="presence-option [&>span]:flex-1" :class="{ 'presence-option--on': audience === o }" :data-testid="`presence-audience-${o}`">
          <input :checked="audience === o" type="radio" name="presence-audience" :value="o" class="presence-radio" @change="presence.setAudience(o)">
          <span class="min-w-0">
            <span class="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium text-foreground">{{ t(`settings.presence.who.${o}`) }}<span v-if="o === 'shared'" class="presence-rec">{{ t('settings.presence.recommended') }}</span></span>
            <span class="block text-xs text-muted-foreground">{{ t(`settings.presence.who.${o}Hint`) }}</span>
          </span>
        </label>
      </div>
    </fieldset>

    <fieldset v-else-if="variant === 'guardian'" class="space-y-2" data-tour="child-presence-audience">
      <legend class="mb-2 text-sm font-medium text-foreground">{{ t('settings.presence.guardian.who', { child: childName }) }}</legend>
      <div class="grid gap-2 lg:grid-cols-3">
        <label v-for="o in CHILD_OPTIONS" :key="o" class="presence-option [&>span]:flex-1" :class="{ 'presence-option--on': rules.audience === o }" :data-testid="`child-audience-${o}`">
          <input :checked="rules.audience === o" type="radio" name="presence-child-audience" :value="o" class="presence-radio" @change="setRules({ audience: o })">
          <span class="min-w-0">
            <span class="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium text-foreground">
              {{ o === 'shared' ? t('settings.presence.guardian.shared') : o === 'guardian' ? t('settings.presence.guardian.only') : t('settings.presence.who.nobody') }}
              <span v-if="o === RECOMMENDED_CHILD_RULES.audience" class="presence-rec">{{ t('settings.presence.recommended') }}</span>
            </span>
            <span class="block text-xs text-muted-foreground">{{ o === 'shared' ? t('settings.presence.guardian.sharedHint', { child: childName }) : o === 'guardian' ? t('settings.presence.guardian.onlyHint', { child: childName }) : t('settings.presence.who.nobodyHint') }}</span>
          </span>
        </label>
      </div>
    </fieldset>

    <!-- Supervised: read-only, set by the guardian -->
    <div v-else class="flex gap-3 rounded-lg border border-border bg-muted/40 p-4" data-testid="presence-child-locked">
      <span class="grid size-9 shrink-0 place-items-center rounded-full bg-primary/10 text-primary" aria-hidden="true">
        <svg class="size-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><rect x="5" y="11" width="14" height="10" rx="2" /><path d="M8 11V7a4 4 0 0 1 8 0v4" /></svg>
      </span>
      <div class="min-w-0 space-y-1 text-sm">
        <p class="font-medium text-foreground">{{ t('settings.presence.child.setBy', { guardian: guardianName }) }}</p>
        <p class="text-muted-foreground">{{ childWho }}</p>
        <p class="text-muted-foreground">
          <template v-if="childSelfSample">{{ t('settings.presence.child.seenLike') }} <span class="inline-flex items-center gap-1 text-foreground"><PresenceDot :state="childSelfSample" size="xs" inline />{{ childSelfSample.label }}</span></template>
          <template v-else>{{ t('settings.presence.child.hidden') }}</template>
        </p>
        <p class="text-xs text-muted-foreground">{{ t('settings.presence.child.ask', { guardian: guardianName }) }}</p>
      </div>
    </div>

    <!-- Last seen: self -->
    <div v-if="variant === 'self'" class="space-y-3 border-t border-border/60 pt-4" data-tour="presence-format">
      <div class="min-w-0">
        <p class="text-sm font-medium text-foreground">{{ t('settings.presence.format.title') }}</p>
        <p class="mt-0.5 text-xs text-muted-foreground">{{ t('settings.presence.format.hint') }}</p>
      </div>
      <div class="grid gap-2 lg:grid-cols-3" role="radiogroup" :aria-label="t('settings.presence.format.title')" :class="{ 'opacity-50 pointer-events-none': hide || audience === 'nobody' }">
        <label v-for="f in FORMATS" :key="f" class="presence-option flex-col !gap-2" :class="{ 'presence-option--on': lastSeen === f }" :data-testid="`presence-format-${f}`">
          <span class="flex items-start gap-3 [&>span]:flex-1">
            <input :checked="lastSeen === f" type="radio" name="presence-format" :value="f" class="presence-radio" :disabled="hide || audience === 'nobody'" @change="presence.setLastSeen(f)">
            <span class="min-w-0">
              <span class="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium text-foreground">{{ formatTitle(f) }}<span v-if="f === 'roughly'" class="presence-rec">{{ t('settings.presence.recommended') }}</span></span>
              <span class="block text-xs text-muted-foreground">{{ formatExample(f) }}</span>
            </span>
          </span>
          <!-- How it looks next to a name -->
          <span class="min-w-0 space-y-1.5 self-stretch rounded-lg bg-muted/50 px-2.5 py-2" aria-hidden="true">
            <span v-for="(s, i) in samples(f)" :key="i" class="flex items-center gap-2 text-xs">
              <span class="relative grid size-6 shrink-0 place-items-center rounded-full bg-primary/15 text-[10px] font-semibold text-primary-text">
                {{ s.name.charAt(0) }}
                <PresenceDot v-if="s.dot" :state="s.dot" size="xs" />
              </span>
              <span class="min-w-0 truncate"><span class="text-foreground">{{ s.name }}</span> <span class="text-muted-foreground">· {{ s.dot?.label ?? t('settings.presence.format.noDot') }}</span></span>
            </span>
          </span>
        </label>
      </div>
      <div class="flex items-start justify-between gap-4 pt-1">
        <div class="min-w-0">
          <p class="text-sm font-medium text-foreground">{{ t('settings.presence.hide.title') }}</p>
          <p class="mt-0.5 text-xs text-muted-foreground">{{ t('settings.presence.hide.hint') }}</p>
        </div>
        <AppSwitch :model-value="hide" :disabled="audience === 'nobody'" :label="t('settings.presence.hide.title')" data-testid="presence-hide" @update:model-value="presence.setHideLastSeen($event)" />
      </div>
      <p v-if="hide" class="flex items-start gap-2 rounded-lg bg-primary/10 px-3 py-2 text-sm text-foreground" data-testid="presence-reciprocal">
        <svg class="mt-0.5 size-4 shrink-0 text-primary" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="9" /><path d="M12 11v5m0-8h.01" /></svg>
        <span>{{ t('settings.presence.hide.reciprocal') }}</span>
      </p>
    </div>

    <!-- Last seen: the guardian picks for the child -->
    <div v-else-if="variant === 'guardian'" class="space-y-3 border-t border-border/60 pt-4" data-tour="child-presence-format">
      <div>
        <p class="text-sm font-medium text-foreground">{{ t('settings.presence.guardian.format', { child: childName }) }}</p>
        <p class="mt-0.5 text-xs text-muted-foreground">{{ t('settings.presence.guardian.formatHint', { child: childName }) }}</p>
      </div>
      <div class="grid gap-2 sm:grid-cols-2 xl:grid-cols-4" role="radiogroup" :aria-label="t('settings.presence.guardian.format', { child: childName })">
        <label v-for="o in CHILD_SEEN" :key="o" class="presence-option [&>span]:flex-1" :class="{ 'presence-option--on': rules.last_seen === o }" :data-testid="`child-seen-${o}`">
          <input :checked="rules.last_seen === o" type="radio" name="presence-child-seen" :value="o" class="presence-radio" @change="setRules({ last_seen: o })">
          <span class="min-w-0">
            <span class="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium text-foreground">{{ formatTitle(o) }}<span v-if="o === RECOMMENDED_CHILD_RULES.last_seen" class="presence-rec">{{ t('settings.presence.recommended') }}</span></span>
            <span class="block text-xs text-muted-foreground">{{ formatExample(o) }}</span>
          </span>
        </label>
      </div>
      <p class="flex items-center gap-2 text-xs text-muted-foreground" data-testid="child-seen-sample">
        <span class="relative grid size-6 shrink-0 place-items-center rounded-full bg-primary/15 text-[10px] font-semibold text-primary-text">
          {{ childInitial }}<PresenceDot v-if="guardianSample" :state="guardianSample" size="xs" />
        </span>
        <template v-if="guardianSample">{{ t('settings.presence.guardian.sample', { child: childName, label: guardianSample.label }) }}</template>
        <template v-else>{{ t('settings.presence.guardian.sampleNone', { child: childName }) }}</template>
      </p>
      <p class="text-xs text-muted-foreground">{{ t('settings.presence.guardian.locked', { child: childName }) }}</p>
      <p v-if="saveError" class="text-xs text-destructive" role="alert">{{ t('settings.presence.guardian.saveError') }}</p>
    </div>

    <!-- Where I see others' dots -->
    <fieldset v-if="variant !== 'guardian'" class="space-y-2 border-t border-border/60 pt-4" data-tour="presence-surfaces">
      <div class="flex items-center justify-between gap-3">
        <legend class="text-sm font-medium text-foreground">{{ t('settings.presence.places.title') }}</legend>
        <button v-if="changedPlaces" type="button" class="text-xs font-medium text-primary hover:underline" @click="presence.resetPlaces()">{{ t('settings.presence.places.reset') }}</button>
      </div>
      <div class="grid gap-x-4 sm:grid-cols-2 lg:grid-cols-3">
        <label v-for="p in PRESENCE_PLACES" :key="p" class="flex min-h-10 cursor-pointer items-center gap-3 rounded-lg px-1 text-sm text-foreground hover:bg-muted/50" :data-testid="`presence-place-${p}`">
          <input :checked="places.has(p)" type="checkbox" class="presence-check" @change="togglePlace(p, ($event.target as HTMLInputElement).checked)">
          <span class="truncate">{{ t(`settings.presence.places.${p}`) }}</span>
        </label>
      </div>
    </fieldset>
  </div>
</template>

<style scoped>
.presence-option {
  display: flex; align-items: flex-start; gap: 0.75rem; cursor: pointer;
  padding: 0.75rem 0.875rem; border-radius: 0.75rem; border: 1px solid var(--app-border);
  transition: border-color var(--transition-base), background-color var(--transition-base);
}
.presence-option:hover { border-color: color-mix(in srgb, var(--app-primary) 40%, var(--app-border)); }
.presence-option--on { border-color: var(--app-primary); background: color-mix(in srgb, var(--app-primary) 6%, transparent); }
.presence-radio, .presence-check { margin-top: 0.15rem; width: 1rem; height: 1rem; flex-shrink: 0; accent-color: var(--app-primary); }
.presence-check { margin-top: 0; border-radius: 0.25rem; }
.presence-rec {
  display: inline-flex; align-items: center; border-radius: 9999px; padding: 0.0625rem 0.5rem;
  font-size: 0.6875rem; font-weight: 500; line-height: 1.25rem;
  background: color-mix(in srgb, var(--app-primary) 12%, transparent); color: var(--app-primary-ink);
}
</style>
