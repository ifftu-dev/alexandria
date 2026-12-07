<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { useProfiles } from '@/composables/useProfiles'
import { AppButton, AppInput } from '@/components/ui'
import { errorMessage } from '@/utils/errorMessage'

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
  <main class="mx-auto max-w-lg space-y-4 p-5">
    <h1 class="text-2xl font-semibold">{{ $t('profile.family.create') }}</h1>
    <template v-if="created">
      <p role="status">{{ $t('profile.family.created', { name: created }) }}</p>
      <AppButton @click="router.push('/guardian')">{{ $t('guardian.children.title') }}</AppButton>
      <RouterLink class="block text-primary underline" to="/profiles">{{ $t('onboarding.guardianGate.backToProfiles') }}</RouterLink>
    </template>
    <form v-else class="space-y-4" @submit.prevent="create">
      <p>{{ $t('profile.family.createHint') }}</p>
      <AppInput v-model="name" :label="$t('onboarding.password.displayNameLabel')" required :maxlength="64" />
      <AppInput v-model="birthdate" type="date" :label="$t('onboarding.birthdate.label')" required />
      <AppInput v-model="password" type="password" autocomplete="new-password" :label="$t('profile.family.assistedPassword')" :placeholder="$t('onboarding.password.passwordPlaceholder')" required />
      <AppInput v-model="repeat" type="password" autocomplete="new-password" :label="$t('profile.family.repeat')" required />
      <p v-if="error" role="alert">{{ error }}</p>
      <AppButton type="submit" :disabled="busy || !name.trim() || !birthdate || password.length < 12 || password !== repeat">{{ $t('profile.family.create') }}</AppButton>
    </form>
  </main>
</template>
