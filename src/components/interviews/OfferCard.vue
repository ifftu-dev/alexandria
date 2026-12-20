<script setup lang="ts">
/**
 * An offer an organisation sent, answered from the candidate's Interviews
 * page: its terms, an optional note, Accept and Decline. As with an
 * invitation, a sender whose domain does not vouch for it cannot be answered.
 */
import { computed, ref, type DeepReadonly } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppTextarea } from '@/components/ui'
import OrgBadge from '@/components/organisations/OrgBadge.vue'
import type { OrgOffer } from '@/types'

const props = defineProps<{
  offer: DeepReadonly<OrgOffer>
  busy?: boolean
  error?: string
  highlighted?: boolean
}>()

const emit = defineEmits<{ respond: [decision: 'accept' | 'decline', note: string | null] }>()

const { t, locale } = useI18n()
const note = ref('')
const locked = computed(() => !props.offer.org.verified || !!props.busy)

function when(unix: number): string {
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(unix * 1000))
}

function respond(decision: 'accept' | 'decline') {
  if (locked.value) return
  emit('respond', decision, note.value.trim() || null)
}
</script>

<template>
  <article
    class="space-y-4 rounded-xl border bg-card p-4 sm:p-5"
    :class="highlighted ? 'border-primary ring-2 ring-primary/30' : 'border-border'"
    data-testid="offer-card"
  >
    <header class="flex flex-wrap items-start justify-between gap-2">
      <OrgBadge :org="offer.org" />
      <span class="shrink-0 rounded-full bg-success/10 px-2 py-0.5 text-xs font-medium text-success-text">{{ t('interviews.candidate.kind.offer') }}</span>
    </header>
    <div class="space-y-1">
      <h3 class="text-base font-semibold text-foreground">{{ offer.offer.role_label }}</h3>
      <p class="whitespace-pre-wrap text-sm text-foreground">{{ offer.offer.terms }}</p>
      <p v-if="offer.offer.start_date" class="text-xs text-muted-foreground">
        {{ t('interviews.candidate.offer.starts', { date: offer.offer.start_date }) }}
      </p>
    </div>
    <AppTextarea v-model="note" :label="t('interviews.candidate.offer.note')" :maxlength="2000" :rows="2" :disabled="locked" />
    <div class="flex flex-wrap gap-2">
      <AppButton class="min-h-11" :disabled="locked" :loading="busy" @click="respond('accept')">
        {{ t('interviews.candidate.offer.accept') }}
      </AppButton>
      <AppButton class="min-h-11" variant="outline" :disabled="locked" @click="respond('decline')">
        {{ t('interviews.candidate.offer.decline') }}
      </AppButton>
    </div>
    <p class="text-xs text-muted-foreground">{{ t('interviews.candidate.offer.expires', { when: when(offer.offer.expires_at) }) }}</p>
    <p v-if="error" role="alert" class="text-sm text-destructive">{{ error }}</p>
  </article>
</template>
