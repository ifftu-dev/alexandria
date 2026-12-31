<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { AppButton, EmptyState } from '@/components/ui'
import { useProfiles } from '@/composables/useProfiles'
import PersonAvatar from './PersonAvatar.vue'
import { useCouncils } from './useCouncils'

const router = useRouter()
const { view, failure, busy, setUp } = useCouncils()
const { lockProfile } = useProfiles()
const MIN_PASSWORD = 12
const people = ['Amara Okafor', 'Mateo Álvarez', 'Mei Lin', 'Priya Raghavan', 'Ravi Kumar', 'Leo Fischer', 'Sana Malik']
  .map((display_name, i) => ({ id: display_name, display_name, username: null, is_you: false, seat: i < 5 ? i + 1 : null }))
const password = ref('')
const short = ref(true)
const done = ref(false)
const ready = computed(() => password.value.length >= MIN_PASSWORD && !busy.value)
async function create() {
  if (!ready.value) return
  try {
    await setUp(password.value, short.value)
    password.value = ''
    done.value = true
  } catch { /* failure is shown */ }
}
async function choose() {
  await lockProfile()
  await router.push('/profiles')
}
</script>
<template>
  <div class="mx-auto max-w-2xl">
    <router-link to="/community" class="page-back mb-3 inline-flex items-center gap-2 text-xs text-muted-foreground hover:text-foreground"><span class="rtl:-scale-x-100" aria-hidden="true">←</span> {{ $t('nav.primary.community') }}</router-link>
    <EmptyState v-if="done" illustration="vote" :title="$t('governance.setup.doneTitle')" :description="$t('governance.setup.doneBody')">
      <template #action><AppButton @click="choose">{{ $t('governance.setup.choose') }}</AppButton></template>
    </EmptyState>
    <EmptyState v-else-if="view && !view.can_set_up" illustration="vote" compact :title="$t('governance.setup.unavailable')">
      <template #action><AppButton variant="outline" @click="router.push('/community')">{{ $t('nav.primary.community') }}</AppButton></template>
    </EmptyState>
    <form v-else-if="view" @submit.prevent="create">
      <h1 class="text-xl font-bold sm:text-2xl">{{ $t('governance.setup.title') }}</h1>
      <p class="mt-1 text-sm text-muted-foreground">{{ $t('governance.setup.intro') }}</p>
      <p v-if="failure" role="alert" class="mt-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>
      <section class="mt-4 overflow-hidden rounded-xl bg-card shadow-sm">
        <ul class="divide-y divide-border/50">
          <li v-for="p in people" :key="p.id" class="flex items-center gap-3 px-4 py-2.5">
            <PersonAvatar :person="p" :size="32" />
            <span class="min-w-0 flex-1"><span class="block truncate text-sm font-semibold">{{ p.display_name }}</span><span class="block text-xs text-muted-foreground">{{ p.seat ? $t('governance.setup.member', { seat: p.seat }) : $t('governance.setup.author') }}</span></span>
          </li>
        </ul>
      </section>
      <section class="mt-4 space-y-4 rounded-xl bg-card p-4 shadow-sm">
        <div>
          <label for="council-password" class="block text-sm font-medium">{{ $t('governance.setup.password') }}</label>
          <input id="council-password" v-model="password" type="password" autocomplete="new-password" aria-describedby="council-password-hint" :disabled="busy" class="input mt-1.5 w-full">
          <p id="council-password-hint" class="mt-1 text-xs text-muted-foreground">{{ $t('governance.setup.passwordHint', { count: MIN_PASSWORD }) }}</p>
        </div>
        <button type="button" role="switch" :aria-checked="short" :disabled="busy" class="flex w-full items-center gap-3 text-start" @click="short = !short">
          <span class="flex-1"><span class="block text-sm font-medium">{{ $t('governance.setup.short') }}</span><span class="block text-xs text-muted-foreground">{{ $t(short ? 'governance.setup.shortOn' : 'governance.setup.shortOff') }}</span></span>
          <span class="flex h-6 w-10 shrink-0 items-center rounded-full p-0.5" :class="short ? 'justify-end bg-primary' : 'bg-foreground/20'"><span class="h-5 w-5 rounded-full bg-white" /></span>
        </button>
      </section>
      <AppButton type="submit" class="mt-4 w-full" :disabled="!ready" :loading="busy">{{ $t('governance.setup.create') }}</AppButton>
      <p v-if="busy" role="status" class="mt-2 text-center text-xs text-muted-foreground">{{ $t('governance.setup.creating') }}</p>
    </form>
  </div>
</template>
