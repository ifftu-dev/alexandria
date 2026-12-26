<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'

import { useLocalApi } from '@/composables/useLocalApi'
import { useGoals } from '@/composables/useGoals'
import { AppButton, AppBadge, AppSpinner, AppAlert, EmptyState } from '@/components/ui'
import ProfileHeader from '@/components/profile/ProfileHeader.vue'
import SkillGraph from '@/components/skills/SkillGraph.vue'
import type { PublicProfile, PublicSkillGraph, SkillInfo, SkillGraphEdge, UsernameClaim } from '@/types'

const route = useRoute()
const router = useRouter()
const { t } = useI18n()
const { invoke } = useLocalApi()
const { goals, addGoal, removeGoal } = useGoals()

// The route accepts a DID or a username (with or without a leading @).
// Mobile keyboards capitalize typed input, and the owner-match on the
// serving node is exact — normalize the did:peer:4 scheme prefix only.
const param = computed(() => String(route.params.id ?? '').trim())
const isDid = computed(() => /^did:peer:4/i.test(param.value))
const lookupDid = computed(() =>
  isDid.value ? param.value.replace(/^did:peer:4/i, 'did:peer:4') : null,
)
const lookupUsername = computed(() =>
  isDid.value ? null : param.value.replace(/^@/, '').toLowerCase(),
)

const loading = ref(true)
const error = ref<string | null>(null)
const profile = ref<PublicProfile | null>(null)
const graph = ref<PublicSkillGraph | null>(null)
const registry = ref<'anchored' | 'receipted' | null>(null)
const adding = ref(false)

const name = computed(
  () => profile.value?.display_name || profile.value?.username || t('profile.thisUser'),
)

const existingGoal = computed(() =>
  goals.value.find((t) => t.source_did === profile.value?.did),
)

const teachingNodes = computed(() => graph.value?.nodes.filter((n) => n.teaching) ?? [])

// Adapt the public graph into the shapes SkillGraph.vue expects.
const skills = computed<SkillInfo[]>(
  () =>
    graph.value?.nodes.map((n) => ({
      id: n.id,
      name: n.name,
      description: null,
      subject_id: null,
      subject_name: n.subject_name,
      subject_field_id: null,
      subject_field_name: null,
      bloom_level: n.bloom_level,
      prerequisite_count: 0,
      dependent_count: 0,
      created_at: null,
    })) ?? [],
)

const edges = computed<SkillGraphEdge[]>(() => {
  const byId = new Map(graph.value?.nodes.map((n) => [n.id, n]) ?? [])
  return (
    graph.value?.edges.map((e) => {
      const sk = byId.get(e.skill_id)
      const pr = byId.get(e.prerequisite_id)
      return {
        skill_id: e.skill_id,
        skill_name: sk?.name ?? e.skill_id,
        skill_bloom: sk?.bloom_level ?? 'apply',
        prerequisite_id: e.prerequisite_id,
        prerequisite_name: pr?.name ?? e.prerequisite_id,
        prerequisite_bloom: pr?.bloom_level ?? 'apply',
      }
    }) ?? []
  )
})


function registryStanding(claim: UsernameClaim | null): 'anchored' | 'receipted' | null {
  if (!claim) return null
  if (claim.anchor) return 'anchored'
  if ((claim.receipts && claim.receipts.length > 0) || claim.receipt) return 'receipted'
  return null
}

async function load() {
  loading.value = true
  error.value = null
  profile.value = null
  graph.value = null
  try {
    // Resolve the profile first — by DID or username — then fetch the
    // skill graph for the resolved DID.
    profile.value = await invoke<PublicProfile>('fetch_user_profile', {
      did: lookupDid.value,
      username: lookupUsername.value,
    })
    graph.value = await invoke<PublicSkillGraph>('fetch_public_graph', {
      did: profile.value.did,
    })
    if (profile.value.username) {
      const claim = await invoke<UsernameClaim | null>('resolve_username', {
        username: profile.value.username,
      }).catch(() => null)
      registry.value =
        claim && claim.did === profile.value.did ? registryStanding(claim) : null
    }
  } catch (e) {
    error.value = String(e)
  } finally {
    loading.value = false
  }
}

onMounted(load)
watch(param, load)

async function onAddGoal() {
  if (!profile.value || !graph.value || graph.value.nodes.length === 0) return
  adding.value = true
  try {
    await addGoal({
      label: t('profile.goal.label', { name: name.value }),
      goalSkillIds: graph.value.nodes.map((n) => n.id),
      sourceDid: profile.value.did,
    })
    router.push('/goals')
  } finally {
    adding.value = false
  }
}

async function onRemoveGoal() {
  if (existingGoal.value) await removeGoal(existingGoal.value.id)
}
</script>

<template>
  <div>
    <button class="page-back mb-4 text-xs text-muted-foreground hover:text-foreground" @click="router.back()">
      ‹ {{ $t('common.actions.back') }}
    </button>

    <div v-if="loading" class="flex justify-center py-16">
      <AppSpinner size="lg" :label="$t('profile.fetching')" />
    </div>

    <AppAlert v-else-if="error" variant="error">
      {{ $t('profile.error.couldntLoad', { error }) }}
      <div class="mt-1 text-xs opacity-80">
        {{ $t('profile.error.offlineHint') }}
      </div>
    </AppAlert>

    <div v-else-if="profile" class="space-y-6">
      <ProfileHeader :profile="profile" :registry="registry">
        <template #actions>
          <AppButton
            v-if="!existingGoal"
            size="sm"
            :loading="adding"
            :disabled="!graph || graph.nodes.length === 0"
            @click="onAddGoal"
          >
            🎯 {{ $t('profile.goal.set') }}
          </AppButton>
          <template v-else>
            <AppBadge variant="success">{{ $t('profile.goal.isSet') }}</AppBadge>
            <AppButton variant="outline" size="sm" @click="onRemoveGoal">{{ $t('common.actions.remove') }}</AppButton>
          </template>
        </template>
      </ProfileHeader>

      <!-- Teaching highlight -->
      <div v-if="teachingNodes.length > 0" class="card p-4">
        <div class="mb-2 flex items-center gap-2">
          <span class="text-sm font-semibold text-foreground">{{ $t('profile.teaches.title') }}</span>
          <span class="text-xs text-muted-foreground">{{ $t('profile.teaches.hint') }}</span>
        </div>
        <div class="flex flex-wrap gap-2">
          <button
            v-for="n in teachingNodes"
            :key="n.id"
            class="teach-pill"
            @click="router.push(`/skills/${n.id}`)"
          >
            {{ n.name }}
          </button>
        </div>
      </div>

      <!-- Full public DAG -->
      <div v-if="graph && graph.nodes.length > 0">
        <div class="mb-2 flex items-center justify-between">
          <h2 class="text-base font-semibold text-foreground">{{ $t('profile.publicSkillGraph') }}</h2>
          <span class="text-xs text-muted-foreground">
            {{ $t('profile.graphStats', { skills: graph.nodes.length, taught: teachingNodes.length }) }}
          </span>
        </div>
        <SkillGraph :skills="skills" :edges="edges" @select="(id) => router.push(`/skills/${id}`)" />
      </div>
      <EmptyState
        v-else
        illustration="network"
        :title="$t('profile.noPublicSkills.title')"
        :description="$t('profile.noPublicSkills.description', { name })"
      />
    </div>
  </div>
</template>

<style scoped>
.teach-pill {
  font-size: 0.75rem;
  font-weight: 500;
  padding: 0.2rem 0.6rem;
  border-radius: 999px;
  color: white;
  background: color-mix(in srgb, var(--app-primary) 85%, black);
  transition: opacity var(--duration-fast);
}
.teach-pill:hover {
  opacity: 0.85;
}
</style>
