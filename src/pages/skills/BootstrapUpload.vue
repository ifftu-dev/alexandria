<script setup lang="ts">
// "Add your skills": the onboarding "What you already know" section on its
// own page, for anyone updating their starting skills after onboarding.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import KnownSkillsSection from '@/components/goals/KnownSkillsSection.vue'
import { AppButton, EmptyState } from '@/components/ui'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useLearnerAge } from '@/composables/useLearnerAge'

const { t } = useI18n()
const router = useRouter()
const { young, ready } = useLearnerAge()
const { refreshAccountStatus } = useAccountStatus()
const claimed = ref<number | null>(null)
const known = ref<InstanceType<typeof KnownSkillsSection> | null>(null)
const count = computed(() => known.value?.skillCount ?? 0)
const claiming = computed(() => known.value?.claiming ?? false)

async function save() {
  const result = await known.value?.claim()
  if (typeof result === 'number') claimed.value = result
}

onMounted(() => { if (!ready.value) void refreshAccountStatus() })
</script>

<template>
  <div class="mx-auto max-w-2xl space-y-6 py-6">
    <div>
      <h1 class="text-2xl font-bold text-foreground">{{ $t('skills.bootstrap.title') }}</h1>
      <p class="mt-1 text-sm text-muted-foreground">
        {{ $t('skills.bootstrap.intro') }}
      </p>
    </div>

    <div v-if="claimed !== null">
      <EmptyState
        :title="$t('skills.bootstrap.addedTitle')"
        :description="t('skills.bootstrap.addedBody', { count: claimed }, claimed)"
      />
      <div class="mt-4 flex flex-wrap gap-2">
        <AppButton @click="router.push('/skills')">{{ $t('skills.bootstrap.viewMySkills') }}</AppButton>
        <AppButton variant="outline" @click="claimed = null">{{ $t('skills.bootstrap.addMore') }}</AppButton>
      </div>
    </div>

    <template v-else-if="ready">
      <KnownSkillsSection ref="known" :young="young" plain />
      <div class="flex justify-end">
        <AppButton
          class="min-h-11"
          data-testid="known-skills-save"
          :loading="claiming"
          :disabled="!count || (known?.reading ?? false)"
          @click="save"
        >
          {{ $t('skills.bootstrap.claim', { count }, count) }}
        </AppButton>
      </div>
    </template>
    <p v-else role="status" class="text-sm text-muted-foreground">{{ $t('common.actions.loading') }}</p>
  </div>
</template>
