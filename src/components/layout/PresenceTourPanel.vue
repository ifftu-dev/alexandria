<script setup lang="ts">
// The choices inside the tour's online status stop, showing the recommended
// ones until changed. The learner gets every choice Settings has. The
// guardian sets their children: one choice for all of them (default), or,
// with the switch off, one compact row per child. Every change saves at once.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import AppSwitch from '@/components/ui/AppSwitch.vue'
import PresenceDot from '@/components/ui/PresenceDot.vue'
import { useGuardian } from '@/composables/useGuardian'
import { usePresence } from '@/composables/usePresence'
import {
  PRESENCE_PLACES,
  RECOMMENDED_CHILD_RULES,
  lastSeenDot,
  type Audience,
  type ChildAudience,
  type ChildLastSeen,
  type ChildRules,
  type LastSeenFormat,
  type PresencePlace,
} from '@/utils/presence'

defineProps<{ kind: 'learner' | 'guardian' }>()

const { t, locale } = useI18n()
const presence = usePresence()
const guardian = useGuardian()

const SELF: readonly Audience[] = ['everyone', 'shared', 'nobody']
const FORMATS: readonly LastSeenFormat[] = ['roughly', 'recently', 'exact']
const CHILD_AUDIENCE: readonly ChildAudience[] = ['shared', 'guardian', 'nobody']
const CHILD_SEEN: readonly ChildLastSeen[] = ['hidden', ...FORMATS]

function sample(format: ChildLastSeen | null) {
  if (!format || format === 'hidden') return null
  const now = presence.now.value
  return lastSeenDot(now - 15 * 60, format, now, t, locale.value)
}
const childAudienceTitle = (a: ChildAudience) => a === 'shared' ? t('settings.presence.guardian.shared') : a === 'guardian' ? t('settings.presence.guardian.only') : t('settings.presence.who.nobody')

// ── Learner ───────────────────────────────────────────────────────
const supervised = computed(() => presence.mine.value?.supervised === true)
const guardianName = computed(() => presence.mine.value?.guardian_name || t('settings.presence.child.yourGuardian'))
const learnerSample = computed(() => (presence.hideLastSeen.value ? null : sample(presence.lastSeen.value)))
function togglePlace(place: PresencePlace) {
  const places = presence.places.value
  void presence.setPlaces(PRESENCE_PLACES.filter(p => (p === place ? !places.has(p) : places.has(p))))
}

// ── Guardian ──────────────────────────────────────────────────────
const kids = computed(() => guardian.children.value
  .filter(l => l.status !== 'pending')
  .map(l => ({ id: l.id, name: l.peer_display_name || t('guardian.children.unnamedChild') })))
const many = computed(() => kids.value.length > 1)
const rules = ref<Record<string, ChildRules>>({})
const shared = computed<ChildRules>(() => (kids.value[0] && rules.value[kids.value[0].id]) || RECOMMENDED_CHILD_RULES)
const guardianSample = computed(() => sample(shared.value.last_seen))
const firstName = computed(() => kids.value[0]?.name ?? '')

onMounted(async () => {
  if (!guardian.loaded.value) await guardian.refreshLinks()
  const loaded: Record<string, ChildRules> = {}
  await Promise.all(kids.value.map(async kid => {
    try { loaded[kid.id] = await presence.childRules(kid.id) } catch { loaded[kid.id] = RECOMMENDED_CHILD_RULES }
  }))
  rules.value = loaded
})

async function setFor(ids: readonly string[], next: Partial<ChildRules>) {
  if (!ids.length) return
  const previous = rules.value
  const base = rules.value[ids[0]!] ?? RECOMMENDED_CHILD_RULES
  const updated: ChildRules = { ...base, ...next }
  rules.value = { ...rules.value, ...Object.fromEntries(ids.map(id => [id, updated])) }
  try {
    await presence.setChildRules(ids, updated)
  } catch {
    rules.value = previous
  }
}
const setAll = (next: Partial<ChildRules>) => setFor(kids.value.map(k => k.id), next)
const ruleFor = (id: string) => rules.value[id] ?? RECOMMENDED_CHILD_RULES
</script>

<template>
  <div class="mt-3 space-y-3" data-testid="presence-tour-panel">
    <!-- Learner -->
    <template v-if="kind === 'learner'">
      <p v-if="supervised" class="rounded-lg bg-muted/60 px-3 py-2 text-xs text-foreground" data-testid="tour-presence-locked">
        {{ t('settings.presence.child.setBy', { guardian: guardianName }) }} · {{ t('settings.presence.child.ask', { guardian: guardianName }) }}
      </p>
      <template v-else>
      <fieldset>
        <legend class="mb-1.5 text-xs font-medium text-foreground">{{ t('settings.presence.who.title') }}</legend>
        <div class="grid grid-cols-3 gap-1">
          <button
            v-for="o in SELF" :key="o" type="button" role="radio" :aria-checked="presence.audience.value === o"
            class="tour-choice" :class="{ 'tour-choice--on': presence.audience.value === o }" :data-testid="`tour-audience-${o}`" @click="presence.setAudience(o)"
          >{{ t(`settings.presence.who.${o}`) }}<span v-if="o === 'shared'" class="block text-[10px] font-normal opacity-80">{{ t('settings.presence.recommended') }}</span></button>
        </div>
      </fieldset>
      <fieldset :class="{ 'opacity-50': presence.hideLastSeen.value }">
        <legend class="mb-1.5 text-xs font-medium text-foreground">{{ t('settings.presence.format.title') }}</legend>
        <div class="grid grid-cols-3 gap-1">
          <button
            v-for="f in FORMATS" :key="f" type="button" role="radio" :aria-checked="presence.lastSeen.value === f" :disabled="presence.hideLastSeen.value"
            class="tour-choice" :class="{ 'tour-choice--on': presence.lastSeen.value === f }" :data-testid="`tour-format-${f}`" @click="presence.setLastSeen(f)"
          >{{ t(`settings.presence.format.${f}`) }}<span v-if="f === 'roughly'" class="block text-[10px] font-normal opacity-80">{{ t('settings.presence.recommended') }}</span></button>
        </div>
      </fieldset>
      <p class="-mt-1 flex min-w-0 items-center gap-2 text-xs text-muted-foreground" data-testid="presence-tour-sample">
        <span class="relative grid size-5 shrink-0 place-items-center rounded-full bg-primary/15 text-primary" aria-hidden="true">
          <svg class="size-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="8" r="3.5" /><path d="M5 21v-1.5a7 7 0 0 1 14 0V21" /></svg>
          <PresenceDot v-if="learnerSample" :state="learnerSample" size="xs" />
        </span>
        {{ learnerSample ? t('settings.presence.tour.sample', { label: learnerSample.label }) : t('settings.presence.tour.onlyGreen') }}
      </p>
      <div class="flex items-center justify-between gap-3 text-xs font-medium text-foreground">
        {{ t('settings.presence.hide.title') }}
        <AppSwitch :model-value="presence.hideLastSeen.value" :label="t('settings.presence.hide.title')" data-testid="tour-hide" @update:model-value="presence.setHideLastSeen($event)" />
      </div>
      </template>
      <fieldset>
        <legend class="mb-1.5 text-xs font-medium text-foreground">{{ t('settings.presence.places.title') }}</legend>
        <div class="flex flex-wrap gap-1">
          <button
            v-for="p in PRESENCE_PLACES" :key="p" type="button" :aria-pressed="presence.places.value.has(p)"
            class="tour-chip" :class="{ 'tour-chip--on': presence.places.value.has(p) }" :data-testid="`tour-place-${p}`" @click="togglePlace(p)"
          >
            <svg v-if="presence.places.value.has(p)" class="size-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m5 12 5 5L20 7" /></svg>
            {{ t(`settings.presence.places.${p}`) }}
          </button>
        </div>
      </fieldset>
    </template>

    <!-- Guardian -->
    <template v-else>
      <div v-if="many" class="flex items-center justify-between gap-3 rounded-lg bg-muted/60 px-3 py-2 text-sm font-medium text-foreground" data-testid="tour-same-for-all">
        {{ t('settings.presence.tour.same') }}
        <AppSwitch :model-value="presence.childrenSame.value" :label="t('settings.presence.tour.same')" @update:model-value="presence.setChildrenSame($event)" />
      </div>

      <template v-if="presence.childrenSame.value || !many">
        <fieldset>
          <legend class="mb-1.5 text-xs font-medium text-foreground">{{ kids.length !== 1 ? t('settings.presence.tour.whoTheirs') : t('settings.presence.guardian.who', { child: firstName }) }}</legend>
          <div class="grid gap-1">
            <button
              v-for="o in CHILD_AUDIENCE" :key="o" type="button" role="radio" :aria-checked="shared.audience === o"
              class="tour-choice tour-choice--row" :class="{ 'tour-choice--on': shared.audience === o }" :data-testid="`tour-child-audience-${o}`" @click="setAll({ audience: o })"
            >
              <span class="tour-radio" aria-hidden="true" /><span class="flex-1">{{ childAudienceTitle(o) }}</span><span v-if="o === RECOMMENDED_CHILD_RULES.audience" class="tour-rec">{{ t('settings.presence.recommended') }}</span>
            </button>
          </div>
        </fieldset>
        <fieldset>
          <legend class="mb-1.5 text-xs font-medium text-foreground">{{ kids.length !== 1 ? t('settings.presence.tour.formatTheirs') : t('settings.presence.guardian.format', { child: firstName }) }}</legend>
          <div class="grid grid-cols-2 gap-1">
            <button
              v-for="f in CHILD_SEEN" :key="f" type="button" role="radio" :aria-checked="shared.last_seen === f"
              class="tour-choice" :class="{ 'tour-choice--on': shared.last_seen === f }" :data-testid="`tour-child-seen-${f}`" @click="setAll({ last_seen: f })"
            >{{ t(`settings.presence.format.${f}`) }}<span v-if="f === RECOMMENDED_CHILD_RULES.last_seen" class="block text-[10px] font-normal opacity-80">{{ t('settings.presence.recommended') }}</span></button>
          </div>
          <p class="mt-1.5 flex items-center gap-2 text-xs text-muted-foreground" data-testid="presence-tour-sample">
            <span class="relative grid size-5 shrink-0 place-items-center rounded-full bg-primary/15 text-[9px] font-semibold text-primary-text">
              {{ firstName.charAt(0) }}<PresenceDot v-if="guardianSample" :state="guardianSample" size="xs" />
            </span>
            <template v-if="guardianSample && firstName">{{ firstName }} · {{ guardianSample.label }}</template>
            <template v-else>{{ t('settings.presence.tour.noDotChild') }}</template>
          </p>
        </fieldset>
      </template>

      <!-- One compact row per child -->
      <ul v-else class="divide-y divide-border/70 rounded-lg border border-border" data-testid="tour-per-child">
        <li v-for="kid in kids" :key="kid.id" class="space-y-1.5 px-3 py-2.5" :data-testid="`tour-child-${kid.id}`">
          <p class="flex items-center gap-2 text-sm font-medium text-foreground">
            <span class="grid size-6 shrink-0 place-items-center rounded-full bg-primary/15 text-[10px] font-semibold text-primary-text">{{ kid.name.charAt(0) }}</span>{{ kid.name }}
          </p>
          <label class="grid grid-cols-[auto_1fr] items-center gap-2 text-xs text-muted-foreground">{{ t('settings.presence.tour.whoSees') }}
            <select :value="ruleFor(kid.id).audience" class="tour-select" data-testid="tour-child-audience" @change="setFor([kid.id], { audience: ($event.target as HTMLSelectElement).value as ChildAudience })">
              <option v-for="o in CHILD_AUDIENCE" :key="o" :value="o">{{ o === 'shared' ? t('settings.presence.tour.sharedShort') : childAudienceTitle(o) }}</option>
            </select>
          </label>
          <label class="grid grid-cols-[auto_1fr] items-center gap-2 text-xs text-muted-foreground">{{ t('settings.presence.tour.lastSeen') }}
            <select :value="ruleFor(kid.id).last_seen" class="tour-select" data-testid="tour-child-seen" @change="setFor([kid.id], { last_seen: ($event.target as HTMLSelectElement).value as ChildLastSeen })">
              <option v-for="f in CHILD_SEEN" :key="f" :value="f">{{ t(`settings.presence.format.${f}`) }}</option>
            </select>
          </label>
        </li>
      </ul>
    </template>

    <p class="text-[11px] text-muted-foreground">{{ kind === 'learner' ? t('settings.presence.tour.changeLater') : t('settings.presence.tour.changeLaterGuardian') }}</p>
  </div>
</template>

<style scoped>
.tour-choice {
  min-height: 2.25rem; padding: 0.25rem 0.5rem; border-radius: 0.6rem; border: 1px solid var(--app-border);
  font-size: 0.75rem; font-weight: 500; line-height: 1.15; color: var(--app-foreground); text-align: center;
}
.tour-choice:disabled { cursor: default; }
.tour-choice--row { min-height: 2rem; display: flex; align-items: center; gap: 0.5rem; text-align: start; padding-inline: 0.625rem; }
.tour-choice--on { border-color: var(--app-primary); background: color-mix(in srgb, var(--app-primary) 10%, transparent); color: var(--app-primary-ink); }
.tour-radio { width: 0.875rem; height: 0.875rem; border-radius: 9999px; border: 1.5px solid var(--app-border); flex-shrink: 0; }
.tour-choice--on .tour-radio { border: 4px solid var(--app-primary); }
.tour-rec { flex-shrink: 0; font-size: 0.625rem; font-weight: 500; opacity: 0.8; }
.tour-chip {
  display: inline-flex; align-items: center; gap: 0.25rem; min-height: 1.875rem; padding: 0 0.625rem; border-radius: 9999px;
  border: 1px solid var(--app-border); font-size: 0.75rem; color: var(--app-muted-foreground);
}
.tour-chip--on { border-color: color-mix(in srgb, var(--app-primary) 50%, var(--app-border)); background: color-mix(in srgb, var(--app-primary) 10%, transparent); color: var(--app-foreground); }
.tour-select {
  display: block; width: 100%; min-width: 0; min-height: 2rem; padding: 0 0.375rem; border-radius: 0.5rem;
  border: 1px solid var(--app-border); background: var(--app-muted); font-size: 0.75rem; color: var(--app-foreground);
}
</style>
