import { readonly, ref } from 'vue'
import { useLocalApi } from './useLocalApi'
import { useSettings } from './useSettings'
import type {
  Application,
  ApplicationDetail,
  ApplicationForm,
  ApplicationShare,
  ApplicationSharePreview,
  EmployerViewPreview,
  PublicListing,
} from '@/types'

/**
 * Applications this device made to Cloud listings
 * (`src-tauri/src/commands/applications.rs`). The list is shared across the
 * app so the Opportunities page and an application page agree.
 */
const applications = ref<Application[]>([])

/** Where the apply sheet starts from: the listing the opportunity page holds. */
export interface ApplyOpening {
  /** The Cloud origin the listing came from. */
  cloudOrigin: string
  listing: PublicListing
  /** A private listing's invitation token, if the link carried one. */
  inviteToken?: string | null
  /** The opportunity page's own id, kept with the application. */
  opportunityId?: string | null
}

/** Stable error codes from the backend, each with its own wording. */
export const APPLICATION_ERRORS = [
  'recovery_phrase_not_backed_up',
  'application_unavailable',
  'application_refused',
  'application_wrong_state',
  'credential_unavailable',
] as const
export type ApplicationError = (typeof APPLICATION_ERRORS)[number]

export function applicationError(error: unknown): ApplicationError {
  const text = error instanceof Error ? error.message : String(error)
  return APPLICATION_ERRORS.find((code) => text.includes(code)) ?? 'application_unavailable'
}

export function useApplications() {
  const { invoke } = useLocalApi()

  function remember(application: Application) {
    const rest = applications.value.filter((a) => a.id !== application.id)
    applications.value = [application, ...rest].sort((a, b) => b.created_at.localeCompare(a.created_at))
  }

  async function refresh() {
    applications.value = await invoke<Application[]>('application_list')
    return applications.value
  }

  async function start(opening: ApplyOpening) {
    const detail = await invoke<ApplicationDetail>('application_start', {
      opening: {
        cloud_origin: opening.cloudOrigin,
        org_id: opening.listing.orgId,
        listing_id: opening.listing.id,
        listing_revision: opening.listing.revision,
        invite_token: opening.inviteToken ?? null,
        opportunity_id: opening.opportunityId ?? null,
        organisation: opening.listing.organisation,
        title: opening.listing.title,
      },
    })
    remember(detail.application)
    return detail
  }

  const get = (id: string) => invoke<ApplicationDetail>('application_get', { id })
  const save = (id: string, form: ApplicationForm) => invoke<ApplicationDetail>('application_save', { id, form })
  const preview = (id: string, credentialId: string) =>
    invoke<ApplicationSharePreview>('application_share_preview', { id, credentialId })
  const stage = (id: string, credentialId: string, shareDays: number) =>
    invoke<ApplicationShare>('application_share_stage', { id, credentialId, shareDays })
  const unstage = (id: string, shareId: string) => invoke<void>('application_share_unstage', { id, shareId })
  const employerView = (id: string) => invoke<EmployerViewPreview>('application_employer_view', { id })

  async function submit(id: string) {
    const application = await invoke<Application>('application_submit', { id })
    remember(application)
    return application
  }

  async function withdraw(id: string) {
    const application = await invoke<Application>('application_withdraw', { id })
    remember(application)
    return application
  }

  const revokeShare = (id: string, shareId: string) =>
    invoke<ApplicationShare>('application_share_revoke', { id, shareId })

  async function sync(id: string) {
    const detail = await invoke<ApplicationDetail>('application_sync', { id })
    remember(detail.application)
    return detail
  }

  return {
    applications: readonly(applications),
    refresh,
    start,
    get,
    save,
    preview,
    stage,
    unstage,
    employerView,
    submit,
    withdraw,
    revokeShare,
    sync,
  }
}

/** Applying needs this device-scoped flag; set it once the learner has seen
 *  their recovery phrase (new profile, restore, or export in Settings). */
export const RECOVERY_PHRASE_BACKED_UP = 'security.recovery_phrase_backed_up'

export async function markRecoveryPhraseBackedUp(): Promise<void> {
  try {
    await useSettings().setSetting(RECOVERY_PHRASE_BACKED_UP, 'true')
  } catch {
    // Settings not open yet: the apply sheet offers the backup again.
  }
}
