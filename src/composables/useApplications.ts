import { readonly, ref } from 'vue'
import { useLocalApi } from './useLocalApi'
import { useSettings } from './useSettings'
import { clearTranscriptChoicesForApplication } from '@/utils/transcriptChoice'
import type {
  Application,
  ApplicationDetail,
  ApplicationForm,
  ApplicationShare,
  ApplicationSharePreview,
  EmployerViewPreview,
  LearningPlan,
} from '@/types'

/**
 * Applications this device made to Cloud listings
 * (`src-tauri/src/commands/applications.rs`). The list is shared across the
 * app so the Opportunities page and an application page agree.
 */
const applications = ref<Application[]>([])

/** Stable error codes from the backend, each with its own wording. */
export const APPLICATION_ERRORS = [
  'recovery_phrase_not_backed_up',
  'application_unavailable',
  'application_refused',
  'application_wrong_state',
  'credential_unavailable',
  'no_guardian',
] as const
export type ApplicationError = (typeof APPLICATION_ERRORS)[number]

export function applicationError(error: unknown): ApplicationError {
  const text = error instanceof Error ? error.message : String(error)
  return APPLICATION_ERRORS.find((code) => text.includes(code)) ?? 'application_unavailable'
}

/** An application that can hold no more interviews. */
const OVER: readonly Application['state'][] = ['withdraw_pending', 'withdrawn', 'closed']

/** Drop what an application that is over kept on this device for its interviews. */
function settle(application: Application) {
  if (OVER.includes(application.state)) clearTranscriptChoicesForApplication(application.id)
}

export function useApplications() {
  const { invoke } = useLocalApi()

  function remember(application: Application) {
    settle(application)
    const rest = applications.value.filter((a) => a.id !== application.id)
    applications.value = [application, ...rest].sort((a, b) => b.created_at.localeCompare(a.created_at))
  }

  async function refresh() {
    applications.value = await invoke<Application[]>('application_list')
    applications.value.forEach(settle)
    return applications.value
  }

  /** Start (or resume) the draft for an opportunity this device opened. */
  async function start(opportunityId: string) {
    const detail = await invoke<ApplicationDetail>('application_start', { opportunityId })
    remember(detail.application)
    return detail
  }

  async function get(id: string) {
    const detail = await invoke<ApplicationDetail>('application_get', { id })
    settle(detail.application)
    return detail
  }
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

  /** Report that the employer did not join a booked interview whose start passed. */
  async function reportNoShow(id: string, roundId: string) {
    const detail = await invoke<ApplicationDetail>('application_report_no_show', { id, roundId })
    remember(detail.application)
    return detail
  }

  const learningPlan = (id: string) => invoke<LearningPlan>('application_learning_plan', { id })
  const learningPlanMade = (id: string) => invoke<void>('application_learning_plan_made', { id })
  const messagesRead = (id: string) => invoke<void>('application_messages_read', { id })

  return {
    applications: readonly(applications),
    reportNoShow,
    learningPlan,
    learningPlanMade,
    messagesRead,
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
