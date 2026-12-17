<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppModal } from '@/components/ui'
import { useSetting } from '@/composables/useSettings'
import { getProfileSessionToken } from '@/composables/profileSession'

interface Plan { id: string; title: string; when: string }

const props = defineProps<{ initiallyOpen: boolean }>()
defineEmits<{ start: [title: string] }>()
const { locale } = useI18n()
const session = getProfileSessionToken()
const stored = useSetting<unknown>('tutoring.planned_sessions')
const plans = computed(() => {
  const value = stored.value
  if (!Array.isArray(value) || !value.every((row): row is Plan =>
    row && typeof row.id === 'string' && typeof row.title === 'string' &&
    typeof row.when === 'string' && Number.isFinite(Date.parse(row.when))
  )) return null
  return [...value].sort((a, b) => Date.parse(a.when) - Date.parse(b.when))
})
const open = ref(props.initiallyOpen)
const title = ref('')
const when = ref('')
const saving = ref(false)
const failed = ref(false)
const invalidTime = ref(false)
const dateFormat = computed(() => new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }))

async function write(rows: Plan[]) {
  if (saving.value || !session || session !== getProfileSessionToken() || !plans.value) return
  saving.value = true
  failed.value = false
  try {
    await stored.set(rows)
    if (session !== getProfileSessionToken()) return
    open.value = false
    title.value = ''
    when.value = ''
  } catch {
    failed.value = true
  } finally {
    saving.value = false
  }
}

function add() {
  const start = new Date(when.value)
  invalidTime.value = !(start.getTime() > Date.now())
  if (!plans.value || !title.value.trim() || invalidTime.value) return
  void write([...plans.value, { id: crypto.randomUUID(), title: title.value.trim(), when: start.toISOString() }])
}
</script>

<template>
  <section class="space-y-3">
    <AppButton variant="outline" @click="open = true; failed = false">{{ $t('dashboard.quick.plan') }}</AppButton>
    <p v-if="!open && (failed || !plans)" role="alert" class="text-sm text-destructive">{{ $t('dashboard.quick.unavailable') }}</p>
    <ul v-if="plans?.length" class="divide-y divide-border rounded-2xl border border-border bg-card px-4">
      <li v-for="plan in plans" :key="plan.id" class="flex flex-wrap items-center gap-2 py-4">
        <div class="min-w-0 flex-auto">
          <h3 class="font-medium [overflow-wrap:anywhere]">{{ plan.title }}</h3>
          <time :datetime="plan.when" class="text-sm text-muted-foreground">{{ dateFormat.format(new Date(plan.when)) }}</time>
        </div>
        <AppButton size="sm" class="min-h-11" @click="$emit('start', plan.title)">{{ $t('tutoring.create.start') }}</AppButton>
        <AppButton size="sm" class="min-h-11" variant="ghost" :disabled="saving" :aria-label="$t('common.actions.remove') + ' ' + plan.title" @click="write(plans.filter(p => p.id !== plan.id))">
          {{ $t('common.actions.remove') }}
        </AppButton>
      </li>
    </ul>
    <AppModal :open="open" :title="$t('dashboard.quick.plan')" phone-sheet @close="!saving && (open = false)">
      <form class="space-y-4" @submit.prevent="add">
        <p class="text-sm text-muted-foreground">{{ $t('dashboard.quick.privatePlan') }}</p>
        <label class="block text-sm">{{ $t('tutoring.create.titleLabel') }}
          <input v-model="title" class="input mt-1 w-full" required maxlength="100" :placeholder="$t('tutoring.create.titlePlaceholder')" />
        </label>
        <label class="block text-sm">{{ $t('dashboard.quick.when') }}
          <input v-model="when" type="datetime-local" required class="input mt-1 w-full min-w-0" @input="invalidTime = false" />
        </label>
        <p v-if="invalidTime" role="alert" class="text-sm text-destructive">{{ $t('dashboard.quick.future') }}</p>
        <p v-if="failed || !plans" role="alert" class="text-sm text-destructive">{{ $t('dashboard.quick.unavailable') }}</p>
        <AppButton type="submit" class="w-full" :disabled="!plans || !title.trim() || !when" :loading="saving">{{ $t('common.actions.save') }}</AppButton>
      </form>
    </AppModal>
  </section>
</template>
