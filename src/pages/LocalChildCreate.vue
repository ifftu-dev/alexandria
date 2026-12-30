<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { useProfiles } from '@/composables/useProfiles'
import NotebookCover from '@/components/guardian/NotebookCover.vue'
import { AppButton, AppInput, BirthdateInput } from '@/components/ui'
import type { NotebookCover as Cover } from '@/types'
import { errorMessage } from '@/utils/errorMessage'

/** The cover a new notebook starts with, small beside the title. */
const COVER: Cover = { cover_preset: 'paper_fox', accent_color: 'copper', chart_pattern: 'solid', cover_image: null, cover_story: '' }
const router = useRouter()
const { createLocalChildProfile } = useProfiles()
const name = ref('')
const birthdate = ref('')
const password = ref('')
const repeat = ref('')
const busy = ref(false)
const created = ref('')
const error = ref('')
async function create() {
  if (busy.value || password.value !== repeat.value) return
  busy.value = true
  error.value = ''
  try {
    const child = await createLocalChildProfile(name.value, birthdate.value, password.value)
    created.value = child.display_name
    password.value = repeat.value = ''
  } catch (e) { error.value = errorMessage(e) }
  finally { busy.value = false }
}
</script>

<template>
  <main class="lc">
    <div v-if="created" class="lc-main">
      <NotebookCover class="lc-cover" :cover="COVER" aria-hidden="true" />
      <h1 class="lc-title" role="status">{{ $t('profile.family.created', { name: created }) }}</h1>
      <AppButton class="justify-self-start" @click="router.push('/guardian')">{{ $t('nav.primary.children') }}</AppButton>
      <RouterLink class="text-sm text-primary-text underline" to="/profiles">{{ $t('onboarding.guardianGate.backToProfiles') }}</RouterLink>
    </div>
    <form v-else class="lc-main" @submit.prevent="create">
      <header class="lc-head">
        <NotebookCover class="lc-cover" :cover="COVER" aria-hidden="true" />
        <div>
          <h1 class="lc-title">{{ $t('profile.family.create') }}</h1>
          <p class="lc-sub">{{ $t('profile.family.createHint') }}</p>
        </div>
      </header>
      <AppInput v-model="name" :label="$t('onboarding.password.displayNameLabel')" required :maxlength="64" />
      <div>
        <p class="lc-label">{{ $t('onboarding.birthdate.label') }}</p>
        <BirthdateInput v-model="birthdate" :max-age="18" />
      </div>
      <AppInput v-model="password" type="password" autocomplete="new-password" :label="$t('profile.family.assistedPassword')" :placeholder="$t('onboarding.password.passwordPlaceholder')" required />
      <AppInput v-model="repeat" type="password" autocomplete="new-password" :label="$t('profile.family.repeat')" :error="repeat && repeat.length >= password.length && repeat !== password ? $t('onboarding.password.passwordsMismatch') : ''" required />
      <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
      <AppButton type="submit" :loading="busy" :disabled="busy || !name.trim() || !birthdate || password.length < 12 || password !== repeat">{{ $t('profile.family.create') }}</AppButton>
    </form>
  </main>
</template>

<style scoped>
.lc { max-width: 28rem; margin-inline: auto; }
.lc-main { display: grid; align-content: start; gap: 1rem; min-width: 0; }
.lc-head { display: flex; align-items: center; gap: 1rem; }
.lc-cover { flex: none; width: 3.25rem !important; }
.lc-title { margin: 0; font-size: 1.375rem; font-weight: 600; letter-spacing: -0.015em; line-height: 1.25; color: var(--app-foreground); }
.lc-sub { margin: 0.25rem 0 0; font-size: 0.8125rem; line-height: 1.45; color: var(--app-muted-foreground); }
.lc-label { margin: 0 0 0.375rem; font-size: 0.875rem; font-weight: 500; }
</style>
