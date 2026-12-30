<script setup lang="ts">
import { ref, onMounted, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useLocalApi } from "@/composables/useLocalApi"
import {
  AppButton,
  AppBadge,
  AppAlert,
  AppSpinner,
  ProvenanceBadge,
} from '@/components/ui'
import PersonByline from '@/components/ui/PersonByline.vue'
import VideoPlayer from '@/components/course/VideoPlayer.vue'
import {
  extractSkillClaim,
  issuerDid,
  type OpinionRow,
  type SubjectFieldInfo,
  type VerifiableCredential,
} from '@/types'

const { invoke } = useLocalApi()

const { t } = useI18n()
const route = useRoute()
const router = useRouter()

const opinion = ref<OpinionRow | null>(null)
const subjectField = ref<SubjectFieldInfo | null>(null)
const loading = ref(true)
const error = ref('')

// Local identity (to know if we're looking at our own post)
const selfStakeAddress = ref<string>('')

const isOwner = computed(
  () => opinion.value !== null && opinion.value.author_address === selfStakeAddress.value,
)

// Credentials the author staked on this opinion, fetched by id.
// Unknown / unsynced credentials simply render as raw id badges.
const linkedCredentials = ref<VerifiableCredential[]>([])

const bloomOrder = ['remember', 'understand', 'apply', 'analyze', 'evaluate', 'create']

function skillClaim(vc: VerifiableCredential) {
  return extractSkillClaim(vc.credentialSubject)
}

async function loadOpinion() {
  loading.value = true
  error.value = ''
  try {
    const id = route.params.id as string
    const row = await invoke<OpinionRow | null>('get_opinion', { opinionId: id })
    if (!row) {
      error.value = t('opinions.detail.notFound')
      return
    }
    opinion.value = row

    const [fields, identity] = await Promise.all([
      invoke<SubjectFieldInfo[]>('list_subject_fields', {}).catch(() => []),
      invoke<{ stake_address: string } | null>('get_profile').catch(() => null),
    ])
    subjectField.value = fields.find((f) => f.id === row.subject_field_id) ?? null
    selfStakeAddress.value = identity?.stake_address ?? ''

    // Resolve each referenced credential locally — any that haven't
    // synced to this peer just show as raw ids below.
    const fetched = await Promise.all(
      row.credential_proof_ids.map((cid) =>
        invoke<VerifiableCredential | null>('get_credential', { credentialId: cid }).catch(
          () => null,
        ),
      ),
    )
    linkedCredentials.value = fetched.filter((vc): vc is VerifiableCredential => vc != null)
  } catch (e) {
    error.value = String(e)
  } finally {
    loading.value = false
  }
}

async function withdraw() {
  if (!opinion.value) return
  if (!confirm(t('opinions.detail.withdrawConfirm'))) {
    return
  }
  try {
    await invoke('withdraw_own_opinion', { opinionId: opinion.value.id })
    router.push('/discussions')
  } catch (e) {
    error.value = t('opinions.detail.withdrawFailed', { error: String(e) })
  }
}

function formatDate(iso: string | null | undefined): string {
  if (!iso) return ''
  try {
    return new Date(iso).toLocaleDateString(undefined, {
      year: 'numeric',
      month: 'short',
      day: 'numeric',
    })
  } catch {
    return iso
  }
}

function unresolvedIds(): string[] {
  if (!opinion.value) return []
  const knownIds = new Set(linkedCredentials.value.map((vc) => vc.id))
  return opinion.value.credential_proof_ids.filter((id) => !knownIds.has(id))
}

onMounted(async () => {
  await loadOpinion()
})
</script>

<template>
  <div class="mx-auto max-w-4xl">
    <button
      type="button"
      class="page-back mb-4 flex items-center gap-1 text-sm text-muted-foreground hover:text-foreground"
      @click="$router.back()"
    >
      <svg class="w-4 h-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
        <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
      </svg>
      {{ $t('common.actions.back') }}
    </button>

    <AppSpinner v-if="loading" />
    <AppAlert v-else-if="error" type="error">{{ error }}</AppAlert>

    <div v-else-if="opinion" class="overflow-hidden rounded-xl bg-card shadow-sm">
      <header class="flex flex-wrap items-start justify-between gap-3 p-5 sm:p-7">
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2 mb-2 flex-wrap">
            <AppBadge v-if="subjectField" variant="secondary">
              {{ subjectField.icon_emoji ? subjectField.icon_emoji + ' ' : '' }}{{ subjectField.name }}
            </AppBadge>
            <ProvenanceBadge :provenance="opinion.provenance" />
          </div>
          <h1 class="text-xl font-bold leading-snug text-foreground sm:text-2xl">{{ opinion.title }}</h1>
          <p v-if="opinion.summary" class="mt-2 text-sm text-muted-foreground">
            {{ opinion.summary }}
          </p>
          <p class="mt-3 flex min-w-0 flex-wrap items-center gap-x-1.5 text-xs text-muted-foreground">
            <span>{{ $t('opinions.detail.byLabel') }}</span>
            <PersonByline :lead="opinion.author" role="author" linkable bare presence="discussions" />
            <span aria-hidden="true">·</span>
            <span>{{ formatDate(opinion.published_at) }}</span>
          </p>
        </div>
        <AppButton v-if="isOwner" variant="ghost" @click="withdraw">{{ $t('opinions.detail.withdraw') }}</AppButton>
      </header>

      <div v-if="opinion.video_cid" class="overflow-hidden bg-black">
        <VideoPlayer :content-cid="opinion.video_cid" :title="opinion.title" />
      </div>

      <div class="border-t border-border/60 p-5 space-y-3 sm:p-7">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
          {{ $t('opinions.detail.credentialsHeading') }}
        </h3>

        <div v-if="opinion.credential_proof_ids.length === 0" class="text-xs text-muted-foreground">
          {{ $t('opinions.detail.noCredentials') }}
        </div>

        <div v-else class="space-y-3">
          <div
            v-for="vc in linkedCredentials"
            :key="vc.id ?? issuerDid(vc.issuer) + vc.validFrom"
            class="rounded-lg bg-muted/30 p-3"
          >
            <div class="flex items-center justify-between gap-3">
              <div class="min-w-0">
                <div class="text-sm font-medium text-foreground">
                  <template v-if="skillClaim(vc)">
                    {{ skillClaim(vc)!.skillId }}
                    <AppBadge variant="secondary" class="ms-2 text-[0.6rem]">
                      {{ bloomOrder[skillClaim(vc)!.level] ?? 'apply' }}
                    </AppBadge>
                  </template>
                  <template v-else>
                    {{ vc.type[vc.type.length - 1] }}
                  </template>
                </div>
                <details class="mt-1">
                  <summary class="cursor-pointer text-[11px] text-muted-foreground">
                    {{ $t('common.advanced.toggle') }}
                  </summary>
                  <div class="text-[11px] text-muted-foreground font-mono mt-1">
                    {{ vc.id }}
                  </div>
                </details>
              </div>
              <div class="text-end flex-shrink-0 space-y-1">
                <AppBadge v-if="vc.witness" variant="success" class="text-[0.6rem]">
                  {{ $t('opinions.detail.verifiedProof') }}
                </AppBadge>
                <div class="text-[10px] text-muted-foreground">
                  {{ vc.validFrom.slice(0, 10) }}
                </div>
              </div>
            </div>
          </div>

          <div
            v-if="unresolvedIds().length > 0"
            class="text-xs text-muted-foreground"
          >
            {{ $t('opinions.detail.unsyncedLabel') }}
            <span
              v-for="pid in unresolvedIds()"
              :key="pid"
              class="inline-block ms-1 font-mono"
            >
              {{ pid.slice(0, 16) }}…
            </span>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
