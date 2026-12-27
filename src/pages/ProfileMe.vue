<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'

import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { AppButton, AppSpinner, EmptyState } from '@/components/ui'
import ProfileHeader from '@/components/profile/ProfileHeader.vue'
import ProfilePictureEditor from '@/components/profile/ProfilePictureEditor.vue'
import TalentIndexConsent from '@/components/profile/TalentIndexConsent.vue'
import type {
  FullReputationAssertion,
  Identity,
  PublicProfile,
  PublicSkillGraph,
  UsernameClaim,
  VerifiableCredential,
} from '@/types'
import { provenBloomBySkill } from '@/composables/useSkillGraphState'
import { useAccountStatus } from '@/composables/useAccountStatus'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import { bloomRank } from '@/utils/bloom'

const router = useRouter()
const { invoke } = useLocalApi()
const { activeProfile } = useProfiles()
const { isInstructor } = useAccountStatus()

const loading = ref(true)
const identity = ref<Identity | null>(null)
const did = ref<string | null>(null)
const graph = ref<PublicSkillGraph | null>(null)
const reputation = ref<FullReputationAssertion[]>([])
/** Proven Bloom rank per skill, from this learner's unrevoked credentials. */
const provenBloom = ref<Map<string, number>>(new Map())
const registry = ref<'anchored' | 'receipted' | null>(null)

function registryStanding(claim: UsernameClaim | null): 'anchored' | 'receipted' | null {
  if (!claim) return null
  if (claim.anchor) return 'anchored'
  if ((claim.receipts && claim.receipts.length > 0) || claim.receipt) return 'receipted'
  return null
}

const profile = computed<PublicProfile | null>(() => {
  if (!identity.value || !did.value) return null
  return {
    did: did.value,
    username: identity.value.username,
    display_name: identity.value.display_name,
    bio: identity.value.bio,
    avatar_cid: identity.value.avatar_cid,
  }
})

const teachingImpact = computed(() =>
  Math.round(
    reputation.value.filter((a) => a.role === 'instructor').reduce((s, a) => s + a.score, 0),
  ),
)
const learningImpact = computed(() =>
  Math.round(
    reputation.value.filter((a) => a.role === 'learner').reduce((s, a) => s + a.score, 0),
  ),
)

onMounted(async () => {
  try {
    const [id, d, g, rep, creds] = await Promise.all([
      invoke<Identity | null>('get_profile'),
      invoke<string | null>('get_local_did').catch(() => null),
      invoke<PublicSkillGraph>('get_my_skill_graph').catch(() => null),
      invoke<FullReputationAssertion[]>('get_reputation', { query: {} }).catch(() => []),
      invoke<VerifiableCredential[]>('list_credentials', { activeOnly: true }).catch(() => []),
    ])
    identity.value = id
    did.value = d
    graph.value = g
    reputation.value = rep
    provenBloom.value = provenBloomBySkill(creds ?? [], d)
  } finally {
    loading.value = false
  }

  // Registry standing is a secondary badge that requires a DHT/relay
  // lookup (slow on mobile links). Resolve it in the background so the
  // profile renders instantly from local data instead of blocking the
  // spinner on a network round-trip.
  const id = identity.value
  if (id?.username) {
    const claim = await invoke<UsernameClaim | null>('resolve_username', {
      username: id.username,
    }).catch(() => null)
    registry.value = claim && claim.did === did.value ? registryStanding(claim) : null
  }
})
</script>

<template>
  <div>
    <div v-if="loading" class="flex justify-center py-16">
      <AppSpinner size="lg" :label="$t('profile.loadingProfile')" />
    </div>

    <EmptyState
      v-else-if="!profile"
      icon="🔐"
      :title="$t('profile.unavailable.title')"
      :description="$t('profile.unavailable.description')"
    />

    <div v-else class="mx-auto max-w-4xl space-y-4 sm:space-y-5">
      <ProfileHeader
        :profile="profile"
        :avatar="activeProfile?.avatar"
        :avatar-seed="activeProfile?.id"
        :color="activeProfile?.color"
        :is-own="true"
        :visibility="identity?.visibility"
        :registry="registry"
      >
        <template #actions>
          <AppButton size="sm" variant="outline" @click="router.push('/settings/account')">
            <svg class="size-4 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" aria-hidden="true"><path d="m15 5 4 4M4 20l5-1L21 7a2 2 0 0 0-4-4L5 15z"/></svg>
            {{ $t('profile.actions.editProfile') }}
          </AppButton>
          <ProfilePictureEditor :shuffle-label="$t('profile.actions.shuffleAvatar')" />
        </template>
        <template #footer>
          <p class="text-sm leading-relaxed text-muted-foreground">
            <template v-if="identity?.visibility === 'private' || identity?.visibility === 'public'">
              {{ identity.visibility === 'private'
                ? $t('profile.visibility.private')
                : $t('profile.visibility.public') }}
            </template>
            {{ $t('profile.visibility.manageIn') }}
            <button class="font-medium text-primary underline underline-offset-2" @click="router.push('/settings/account')">
              {{ $t('profile.visibility.settingsAccount') }}
            </button>.
          </p>
        </template>
      </ProfileHeader>

      <!-- Impact band -->
      <div class="grid gap-px overflow-hidden rounded-2xl border border-border bg-border" :class="isInstructor ? 'grid-cols-2 sm:grid-cols-4' : 'grid-cols-3'">
        <button v-if="isInstructor" class="stat-card pressable" @click="router.push('/reputation')">
          <span class="stat-label">{{ $t('profile.stats.teachingImpact') }}</span>
          <span class="stat-value">{{ teachingImpact }}</span>
        </button>
        <button class="stat-card pressable" @click="router.push('/reputation')">
          <span class="stat-label">{{ $t('profile.stats.learningImpact') }}</span>
          <span class="stat-value">{{ learningImpact }}</span>
        </button>
        <button class="stat-card pressable" @click="router.push('/skills')">
          <span class="stat-label">{{ $t('profile.stats.skillsProven') }}</span>
          <span class="stat-value">{{ graph?.nodes.length ?? 0 }}</span>
        </button>
        <button class="stat-card pressable" @click="router.push('/skills')">
          <span class="stat-label">{{ $t('profile.stats.publicSkills') }}</span>
          <span class="stat-value">{{ graph?.nodes.filter((n) => n.public).length ?? 0 }}</span>
        </button>
      </div>

      <!-- Skill chips -->
      <div v-if="graph && graph.nodes.length > 0" class="rounded-2xl border border-border bg-card p-4 sm:p-6">
        <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
          <h2 class="text-base font-semibold text-foreground">{{ $t('profile.skillGraph.title') }}</h2>
          <AppButton variant="ghost" size="xs" @click="router.push('/skills')">
            {{ $t('profile.skillGraph.manageVisibility') }}
          </AppButton>
        </div>
        <div class="flex flex-wrap gap-2">
          <button
            v-for="n in graph.nodes"
            :key="n.id"
            class="skill-chip"
            :class="{ 'skill-chip--teaching': n.teaching, 'skill-chip--private': !n.public }"
            @click="router.push(`/skills/${n.id}`)"
          >
            <span class="skill-chip__name">{{ n.name }}</span>
            <BloomSteps v-if="provenBloom.has(n.id)" class="ms-1.5" size="sm" :earned="provenBloom.get(n.id)!" :aim="bloomRank(n.bloom_level)" />
          </button>
        </div>
      </div>

      <TalentIndexConsent />
    </div>
  </div>
</template>

<style scoped>
.stat-card {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  padding: 1rem clamp(0.5rem, 3vw, 1.5rem);
  background: var(--app-card);
  text-align: start;
  transition: background-color var(--duration-fast);
}
.stat-card:hover {
  background: color-mix(in srgb, var(--app-primary) 6%, var(--app-card));
}
.stat-label {
  font-size: 0.75rem;
  overflow-wrap: anywhere;
  color: var(--app-muted-foreground);
}
.stat-value {
  order: -1;
  font-size: 1.5rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--app-foreground);
}
.skill-chip {
  display: inline-flex;
  align-items: center;
  max-width: 100%;
  font-size: 0.75rem;
  min-height: 2.5rem;
  padding: 0.4rem 0.75rem;
  border-radius: 999px;
  border: 1px solid var(--app-border);
  background: var(--app-muted);
  color: var(--app-foreground);
}
/* A long name gives way; the level beside it is always read in full. */
.skill-chip__name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.skill-chip .bloom-steps { flex-shrink: 0; }
.skill-chip--teaching {
  background: var(--app-primary);
  color: var(--app-primary-foreground);
}
.skill-chip--teaching .bloom-steps {
  --bloom-on: currentColor;
  --bloom-hollow: color-mix(in srgb, currentColor 55%, transparent);
  --bloom-muted: color-mix(in srgb, currentColor 80%, transparent);
}
.skill-chip--private {
  background: var(--app-card);
  color: var(--app-muted-foreground);
  border: 1px dashed var(--app-border);
}
</style>
