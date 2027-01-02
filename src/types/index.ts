// =====================================
// Alexandria v2 — Shared TypeScript Types
// Generated from Rust domain structs (src-tauri/src/domain/)
// =====================================

import type { ChatLocation, ConnectionLocation, ProposalKind, Protocol } from '@/generated/chat-vocab'
import type { NotificationKind, NotificationSource, PushErrorCode } from '@/generated/notification-vocab'

export type { ChatLocation }

// ---- Search history ----

export interface OpenedItem {
  id: string
  kind: 'skill' | 'course' | 'catalog' | 'classroom'
  title: string
  subtitle: string | null
  icon: string | null
  route: string
}

export interface RecentItem extends OpenedItem {
  used_at: number
}

export interface RecentSearch {
  id: string
  surface: string
  query: string
  used_at: number
}

export interface SearchHistory {
  searches: RecentSearch[]
  items: RecentItem[]
}

// ---- Identity & Profile ----

export interface Identity {
  stake_address: string
  payment_address: string
  /** Stable @handle, set at signup. Lowercase [a-z0-9_]{3,32}. */
  username: string | null
  display_name: string | null
  bio: string | null
  avatar_cid: string | null
  /** "public" (default) or "private". */
  visibility: string | null
  profile_hash: string | null
  created_at: string
  updated_at: string
}

/** Account roles. Everybody is a learner; instructor and parent are added on top. */
export type AccountRole = 'learner' | 'instructor' | 'parent'

/** Role + gating status for the active profile. `is_minor` is computed
 *  from the stored birthdate at call time — age is never stored. */
export interface AccountStatus {
  /** Canonical role set; always contains 'learner'. */
  roles: AccountRole[]
  /** ISO date (YYYY-MM-DD). Local-only: never published. */
  birthdate: string | null
  is_minor: boolean
  /** 'active' | 'pending_guardian' (minor awaiting guardian link). */
  reopen_after_activation?: boolean
  activation_state: string
  /** Whether this profile has Opportunities, by its holder's age today. */
  openings_available: boolean
}

/** Public view of a user profile, served over /alexandria/profile-fetch/1.0. */
export interface PublicProfile {
  did: string
  username: string | null
  display_name: string | null
  bio: string | null
  avatar_cid: string | null
}

/** Username + display name for one DID (resolve_profiles). */
export interface ResolvedName {
  username: string | null
  display_name: string | null
}

export interface WalletInfo {
  stake_address: string
  payment_address: string
  has_mnemonic_backup: boolean
}

export interface ProfileUpdate {
  visibility?: string | null
  display_name?: string | null
  bio?: string | null
  avatar_cid?: string | null
}

// ---- Multi-user profile picker ----

export type Avatar =
  | { kind: 'folio'; value: { seed: string } }
  | { kind: 'emoji'; value: string }
  | { kind: 'image'; value: { hash: string } }
  | { kind: 'identicon' }

export type ProfileUnlockMode = 'password' | 'age_appropriate_pin' | 'adult_assisted'

export interface ProfileSummary {
  management_mode?: 'self_managed' | 'adult_managed'
  unlock_mode?: ProfileUnlockMode
  local_child?: boolean
  id: string
  network_id: string
  display_name: string
  avatar: Avatar
  color: string
  created_at: string
  last_unlocked_at: string | null
}

export interface CreateProfileResponse {
  summary: ProfileSummary
  mnemonic: string
  wallet: WalletInfo
  profile: Identity | null
}

export interface UnlockProfileResponse {
  wallet: WalletInfo
  profile: Identity | null
}

export interface PublishProfileResult {
  profile_hash: string
  profile: SignedProfile
}

export interface SignedProfile {
  version: number
  stake_address: string
  name?: string | null
  bio?: string | null
  avatar_hash?: string | null
  created_at: number
  updated_at: number
  signature: string
  public_key: string
}

// ---- Course ----

export interface Course {
  id: string
  title: string
  description: string | null
  author_address: string
  author_name: string | null
  content_cid: string | null
  thumbnail_cid: string | null
  thumbnail_svg: string | null
  tags: string[] | null
  skill_ids: string[] | null
  version: number
  status: string
  published_at: string | null
  on_chain_tx: string | null
  created_at: string
  updated_at: string
  /** `"course"` or `"tutorial"`. Older peers may omit this — defaults to `"course"` on the backend side. */
  kind: string
  /** Where this content came from. `"ai_generated"` marks seeded example
   *  content; `null`/missing means user-created. Added in migration 031. */
  provenance?: string | null
  /** Short-form DID of the owner; this profile's own DID for its unpublished drafts. */
  creator_did?: string | null
  /** The owner's `@username` as published with the course (never set for a private profile). */
  author_username?: string | null
  /** Co-instructors from the course's public teaching roster (no teaching assistants). */
  co_instructors?: PersonRef[]
  /** What others may do with the course; `null` when it arrived without saying. */
  licence?: Licence | null
}

// ---- Licence and credits (src-tauri/src/domain/course_credit.rs) ----

export type Licence = 'cc-by' | 'cc0' | 'cc-by-sa' | 'cc-by-nc' | 'all-rights-reserved'
export type SourceKind = 'course' | 'paper' | 'book' | 'web' | 'other'
export type SourceUse = 'quoted' | 'adapted' | 'permission'

/** One work a lesson builds on, as its author credits it. */
export interface LessonSource {
  kind: SourceKind
  /** For a course, the title of the lesson used. */
  title: string
  authors?: string
  year?: number
  url?: string
  licence?: Licence
  use: SourceUse
  /** The exact lesson of the exact course version, when it was reused here. */
  ref?: { course_id: string, course_title: string, document: string, lesson_id: string }
}

export type MadeWithPart = 'lesson' | 'summary' | 'quiz' | 'hints' | 'flashcards' | 'image_description'
  | 'activity' | 'words' | 'pictures' | 'voice' | 'captions'

/** One line of a lesson's AI credit. Mirrors `alexandria_studio::credit::MadeWith`. */
export interface MadeWith {
  part: MadeWithPart
  by: 'ai' | 'ai_edited'
  model: string
}

/** A shared passage as written, with a little of the text around it. */
export interface MatchExcerpt { before: string, passage: string, after: string }

/** Two lessons that share passages. Mirrors `overlap::compare::LessonMatch`. */
export interface LessonMatch {
  lesson_id: string
  lesson_title: string
  course_id: string
  course_title: string
  /** The credit that would cover it. */
  credit: LessonSource
  credited: boolean
  passages: { ours: MatchExcerpt, theirs: MatchExcerpt }[]
  /** All of them, with those not shown. */
  total: number
  letters: number
}

/** What a course shares with others. Mirrors `overlap::compare::CourseMatches`. */
export interface CourseMatches {
  compared: number
  /** Unix seconds. */
  updated_at: number | null
  /** Courses known here that could not be compared yet. */
  waiting: number
  /** Uncredited first, then the longest. */
  matches: LessonMatch[]
}

/** One lesson as the reuse dialog lists it. Mirrors `commands::reuse::ReusableLesson`. */
export interface ReusableLesson {
  id: string
  title: string
  refusal: 'permission' | 'kind' | null
  credit: LessonSource
}

/**
 * A person a card credits: a name snapshot that travelled with the content,
 * keyed by DID when one is known. Mirrors `domain::people::PersonRef`.
 */
export interface PersonRef {
  did: string | null
  display_name: string | null
  username: string | null
}

// ---- Tutorials (standalone video) ----

export interface VideoChapterInput {
  title: string
  start_seconds: number
}

export interface VideoChapterRecord {
  id: string
  element_id: string
  title: string
  start_seconds: number
  position: number
}

export interface PopularNoteSpot {
  bucket: number
  count: number
  community: boolean
}

export interface VideoSignalsSummary {
  buckets: number
  watch_counts: number[]
  note_counts: number[]
  popular_note_spots: PopularNoteSpot[]
  total_watch_signals: number
  total_note_signals: number
}

export interface TutorialQuizInput {
  /** JSON body matching the existing quiz element format. */
  content_json: string
}

export interface SkillTagInput {
  skill_id: string
  /** Weight in [0.0, 1.0]. Defaults to 1.0 at the DB layer. */
  weight?: number | null
}

export interface PublishTutorialRequest {
  title: string
  description?: string | null
  /** BLAKE3 content hash of the uploaded video blob (via `content_add`). */
  video_content_hash: string
  thumbnail_hash?: string | null
  duration_seconds?: number | null
  skill_tags: SkillTagInput[]
  video_chapters?: VideoChapterInput[]
  quiz?: TutorialQuizInput | null
  tags?: string[]
}

export interface CreateCourseRequest {
  title: string
  description?: string | null
  tags?: string[] | null
  skill_ids?: string[] | null
  /** 'course' (default) or 'tutorial'. */
  kind?: string | null
  /** A cover drawn by `utils/courseCover.ts`. */
  thumbnail_svg?: string | null
}

export interface UpdateCourseRequest {
  title?: string | null
  description?: string | null
  tags?: string[] | null
  skill_ids?: string[] | null
  status?: string | null
  /** Replaces the drawn cover; '' removes it. Refused while `thumbnail_cid` is set. */
  thumbnail_svg?: string | null
  licence?: Licence | null
}

export interface Chapter {
  id: string
  course_id: string
  title: string
  description: string | null
  position: number
}

export interface CreateChapterRequest {
  title: string
  description?: string | null
}

export interface UpdateChapterRequest {
  title?: string | null
  description?: string | null
  position?: number | null
}

export interface Element {
  id: string
  chapter_id: string
  title: string
  element_type: string
  content_cid: string | null
  content_inline: string | null
  position: number
  duration_seconds: number | null
  /** Manifest id (`did:peer:4<hash>#<slug>`) of the plugin the lesson plays
   *  in. Non-null when `element_type === 'plugin'`. */
  plugin_id?: string | null
  /** Oldest plugin version the lesson accepts: any compatible installed version
   *  (semver caret) at least this one plays it (`plugin_resolve`). */
  plugin_min_version?: string | null
  /** CID of per-element plugin configuration passed at `init`. */
  plugin_config_cid?: string | null
  /** The work this lesson builds on. */
  sources?: LessonSource[]
  /** What AI did in this lesson, worked out by the app. */
  made_with?: MadeWith[]
  /** A plugin lesson published with its answers: feedback only, no credential. */
  practice?: boolean
  /** A video's captions, one file for each language. */
  captions?: CaptionTrack[]
}

/** The captions of a video in one language (`hi`, `pt-BR`). */
export interface CaptionTrack {
  lang: string
  cid: string
}

/** One caption: plain text and when it shows. */
export interface CaptionCue {
  start_ms: number
  end_ms: number
  text: string
}

export interface CreateElementRequest {
  title: string
  element_type: string
  content_hash?: string | null
  duration_seconds?: number | null
  content_inline?: string | null
  plugin_id?: string | null
  plugin_min_version?: string | null
  plugin_config_cid?: string | null
}

export interface UpdateElementRequest {
  title?: string | null
  element_type?: string | null
  content_hash?: string | null
  position?: number | null
  duration_seconds?: number | null
  content_inline?: string | null
  plugin_id?: string | null
  plugin_min_version?: string | null
  plugin_config_cid?: string | null
  /** Replaces the lesson's credits; an empty list removes them. */
  sources?: LessonSource[] | null
}

export interface PublishCourseResult {
  content_hash: string
  size: number
}

// ---- Standards packages (src-tauri/src/domain/package.rs) ----
// A package element has `element_type === 'package'` and its `content_cid`
// is the archive hash.

export type PackageStandard = 'scorm12' | 'scorm2004' | 'cmi5'
export type PackageEdition = '2nd' | '3rd' | '4th'

export interface PackageLaunch {
  /** Archive path, '/'-separated, percent-decoded. */
  path: string
  /** Starts with '?' or '#'; appended verbatim after the path. */
  parameters?: string
  kind: 'sco' | 'asset' | 'assignable_unit'
  launch_data?: string
  /** On the scale of the package's own standard. */
  mastery_score?: number
  max_time_allowed?: string
  time_limit_action?: string
}

export interface PackageActivity {
  id: string
  title: string
  visible: boolean
  /** Absent for a heading. */
  launch?: PackageLaunch
  prerequisites?: string
  /** SCORM 2004 `imsss:sequencing`, any sequencing collection already applied. */
  sequencing?: PackageSequencing
  /** SCORM 2004 `adlcp:completionThreshold`. */
  completion_threshold?: PackageCompletionThreshold
  /** SCORM 2004 `adlnav:hideLMSUI`: player controls hidden while this activity is delivered. */
  hide_lms_ui?: PackageNavigationControl[]
  /** SCORM 2004 `adlcp:data`. */
  shared_data?: PackageSharedDataMap[]
  children?: PackageActivity[]
  /** cmi5 blocks and assignable units only (`Cmi5Activity` in the studio crate). */
  cmi5?: PackageCmi5Activity
}

/** What a cmi5 course structure says about a block or unit beyond the tree. */
export interface PackageCmi5Activity {
  /** Units only: when the unit counts as satisfied. */
  move_on?: 'passed' | 'completed' | 'completed_and_passed' | 'completed_or_passed' | 'not_applicable'
  /** Units only: whether the unit asks for a window of its own. */
  launch_method?: 'any_window' | 'own_window'
  entitlement_key?: string
  activity_type?: string
  objectives?: string[]
}

// SCORM 2004 sequencing, as `alexandria_studio::package::sequencing` describes
// it: snake_case keys, enumerated values spelled as the manifest spells them.
// An element present in the manifest has every attribute filled in.

export type PackageNavigationControl = 'previous' | 'continue' | 'exit' | 'exitAll' | 'abandon' | 'abandonAll' | 'suspendAll'
export type PackageConditionCombination = 'all' | 'any'
export type PackageConditionOperator = 'noOp' | 'not'
export type PackageRequiredFor = 'always' | 'ifAttempted' | 'ifNotSkipped' | 'ifNotSuspended'
export type PackageTiming = 'never' | 'once' | 'onEachNewAttempt'

export interface PackageSequencing {
  /** Provenance only: the collection is already merged in. */
  collection?: string
  control_mode?: {
    choice: boolean
    choice_exit: boolean
    flow: boolean
    forward_only: boolean
    use_current_attempt_objective_info: boolean
    use_current_attempt_progress_info: boolean
  }
  sequencing_rules?: {
    pre_condition_rules?: PackageSequencingRule[]
    exit_condition_rules?: PackageSequencingRule[]
    post_condition_rules?: PackageSequencingRule[]
  }
  limit_conditions?: { attempt_limit?: number, attempt_absolute_duration_limit?: string }
  rollup_rules?: {
    rollup_objective_satisfied: boolean
    rollup_progress_completion: boolean
    objective_measure_weight: number
    rules?: PackageRollupRule[]
  }
  objectives?: { primary: PackageObjective, others?: PackageObjective[] }
  adl_objectives?: { id: string, map_info: PackageAdlMapInfo[] }[]
  randomization_controls?: {
    randomization_timing: PackageTiming
    select_count?: number
    reorder_children: boolean
    selection_timing: PackageTiming
  }
  delivery_controls?: { tracked: boolean, completion_set_by_content: boolean, objective_set_by_content: boolean }
  constrained_choice_considerations?: { prevent_activation: boolean, constrain_choice: boolean }
  rollup_considerations?: {
    required_for_satisfied: PackageRequiredFor
    required_for_not_satisfied: PackageRequiredFor
    required_for_completed: PackageRequiredFor
    required_for_incomplete: PackageRequiredFor
    measure_satisfaction_if_active: boolean
  }
}

export interface PackageSequencingRule {
  condition_combination: PackageConditionCombination
  conditions: {
    condition: string
    operator: PackageConditionOperator
    referenced_objective?: string
    measure_threshold?: number
  }[]
  action: string
}

export interface PackageRollupRule {
  child_activity_set: 'all' | 'any' | 'none' | 'atLeastCount' | 'atLeastPercent'
  minimum_count: number
  minimum_percent: number
  condition_combination: PackageConditionCombination
  conditions: { condition: string, operator: PackageConditionOperator }[]
  action: 'satisfied' | 'notSatisfied' | 'completed' | 'incomplete'
}

export interface PackageObjective {
  id?: string
  satisfied_by_measure: boolean
  min_normalized_measure: number
  map_info?: PackageMapInfo[]
}

export interface PackageMapInfo {
  target_objective_id: string
  read_satisfied_status: boolean
  read_normalized_measure: boolean
  write_satisfied_status: boolean
  write_normalized_measure: boolean
}

export interface PackageAdlMapInfo {
  target_objective_id: string
  read_raw_score: boolean
  read_min_score: boolean
  read_max_score: boolean
  read_completion_status: boolean
  read_progress_measure: boolean
  write_raw_score: boolean
  write_min_score: boolean
  write_max_score: boolean
  write_completion_status: boolean
  write_progress_measure: boolean
}

export interface PackageCompletionThreshold {
  completed_by_measure: boolean
  min_progress_measure: number
  progress_weight: number
}

export interface PackageSharedDataMap {
  target_id: string
  read_shared_data: boolean
  write_shared_data: boolean
}

export interface PackageDescription {
  standard: PackageStandard
  edition?: PackageEdition
  identifier: string
  title: string
  /** Root is the default organization and is never launchable. */
  tree: PackageActivity
  files: number
  uncompressed_bytes: number
}

/** `draft`: kept on this device only, never served. `store`: in the served content store. */
export type PackageArchiveLocation = 'draft' | 'store'

export interface Package {
  hash: string
  standard: PackageStandard
  edition?: PackageEdition
  title: string
  description: PackageDescription
  archive_bytes: number
  location: PackageArchiveLocation
  imported_at: string
  last_opened_at: string | null
}

export interface OpenedPackageFile {
  package: Package
  course_id: string
  chapter_id: string
  element_id: string
}

/** A package file opened to learn from, with the learner's local enrolment in its draft course. */
export interface OpenedPackageCourse extends OpenedPackageFile {
  enrollment_id: string
}

export interface PackageExtractProgress {
  hash: string
  files_done: number
  files_total: number
  bytes_done: number
  bytes_total: number
  /** Why the extraction stopped, on its last report when it failed. */
  failed: string | null
}

/**
 * An open launch (src-tauri/src/domain/package_launch.rs): the package's
 * files are served under `base_url` until `package_launch_close(prefix)`.
 * `base_url` is `package://localhost/<prefix>/` on macOS, iOS and Linux and
 * `http://package.localhost/<prefix>/` on Windows and Android.
 */
export interface OpenedPackageLaunch {
  prefix: string
  package_hash: string
  base_url: string
}

export type PackageAttemptStatus = 'in_progress' | 'completed' | 'closed'

export interface PackageAttempt {
  id: string
  enrollment_id: string
  element_id: string
  package_hash: string
  attempt_number: number
  status: PackageAttemptStatus
  started_at: string
  ended_at: string | null
  updated_at: string
}

/** What the player's wrapper loads before one lesson of a package starts. */
export interface PackageLaunchInit {
  attempt_id: string
  activity_id: string
  standard: PackageStandard
  /** Pseudonymous: per learner and package, never the learner's DID. */
  learner_id: string
  learner_name: string
  /** `ab-initio`, `resume` or empty. */
  entry: string
  launch_data: string | null
  mastery_score: number | null
  max_time_allowed: string | null
  time_limit_action: string | null
  /** Hand to the run-time library's `loadFromJSON` before the lesson loads. */
  runtime: { cmi: Record<string, unknown> }
  /** Set when the launch itself completed the activity (shown-only content). */
  progress: PackageAttemptProgress | null
}

/** One coalesced commit: the whole run-time state of one activity. */
export interface PackageCommit {
  attempt_id: string
  activity_id: string
  /** True for the commit the content's own finish call produced. */
  session_ended: boolean
  runtime: { cmi: Record<string, unknown> }
}

/**
 * What the wrapper hands the host after the SCORM 2004 sequencing engine
 * navigates: its opaque snapshot, kept per attempt, and its rollup of the
 * root activity (the package is complete when that is `completed`).
 */
export interface PackageSequencingState {
  attempt_id: string
  snapshot: string
  root: { completion_status: string }
}

/** What one lesson of an attempt has reported: a table-of-contents row. */
export interface PackageActivityResult {
  activity_id: string
  /** Launched in this attempt. */
  started: boolean
  complete: boolean
  /** 0..1, self-reported by the content. */
  score: number | null
}

export interface PackageAttemptProgress {
  attempt: PackageAttempt
  element_progress: ElementProgress
  package_completed: boolean
  cache_dropped: boolean
}

/**
 * One launch of a cmi5 assignable unit (src-tauri/src/domain/package_attempt.rs),
 * from `package_cmi5_launch`. `url` already carries the cmi5 launch parameters.
 */
export interface Cmi5Launch {
  session_id: string
  attempt_id: string
  activity_id: string
  url: string
  /** Desktop: the unit opened in a window of its own. */
  own_window: boolean
  /** Mobile: the unit asked for its own window; it plays framed in forced focus mode. */
  focus_forced: boolean
}

/**
 * The activity log's size against its visible limit
 * (src-tauri/src/domain/learning_record.rs), from `learning_records_usage`.
 */
export interface LearningRecordUsage {
  bytes: number
  limit_bytes: number
  records: number
  interaction_records: number
}

// Sending learning records (mirrors src-tauri/src/domain/record_sending.rs).

/** What a recipient receives: these courses' records, completion-level always, interaction-level only when chosen. */
export interface RecordScope {
  course_ids: string[]
  include_interactions: boolean
}

export type RecipientKind = 'destination' | 'share'

/**
 * The identifier a recipient sees: one made only for it, the learner's own
 * DID, or (record shares only) the account the organisation proposed.
 */
export type IdentifierChoice = 'pairwise' | 'real_did' | 'proposed'

export interface CourseChoice {
  id: string
  title: string
}

/** What the consent screen shows for a store before approval. Producing it sends nothing. */
export interface DestinationPreview {
  endpoint: string
  location: 'device' | 'private_network' | 'remote'
  needs_confirmation: boolean
  pairwise_actor: string
  real_did_actor: string
  courses: CourseChoice[]
}

/** What the learner approved on the record consent screen. */
export interface RecordConsentDecision {
  course_ids: string[]
  include_interactions: boolean
  identifier: IdentifierChoice
  confirm_private: boolean
}

export interface NewDestinationRequest {
  address: string
  username: string
  secret: string
  course_ids: string[]
  include_interactions: boolean
  identifier: IdentifierChoice
  confirm_private: boolean
}

export interface OutboxStatus {
  queued: number
  failed: number
  sent: number
  last_error: string | null
  next_attempt_at: string | null
  last_sent_at: string | null
}

/** A record destination; never carries the store's secret. */
export interface RecordDestination {
  id: string
  endpoint: string
  location: 'device' | 'private_network' | 'remote'
  username: string
  identifier: 'pairwise' | 'real_did' | 'proposed'
  actor_name: string
  scope: RecordScope
  xapi_version: string
  created_at: string
  status: OutboxStatus
  /** The guardian who allowed it, on a supervised profile. */
  allowed_by: string | null
}

/** A store a supervised learner asked a guardian to allow; never carries its key or secret. */
export interface DestinationRequest {
  id: string
  endpoint: string
  location: 'device' | 'private_network' | 'remote'
  course_titles: string[]
  include_interactions: boolean
  actor_name: string
  status: GuardianRequestStatus
  decided_by_name: string | null
  requested_at: string
  decided_at: string | null
  last_error: string | null
  voided: number | null
  void_error: string | null
  /** Withdrawn before the store was added: nothing reached it. */
  never_added: boolean
}

/** What adding a store did: added it, or asked a guardian to allow it. */
export type DestinationAdded =
  | { outcome: 'added'; destination: RecordDestination }
  | { outcome: 'asked'; request: DestinationRequest }

export interface RemovalReport {
  voided: number
  void_error: string | null
}

/** An xAPI account (`homePage`, `name`) records name the learner by. */
export interface RecordAccount {
  home_page: string
  name: string
}

/** What a record share request offers the learner to decide on. */
export interface RecordShareOffer {
  courses: CourseChoice[]
  interactions_requested: boolean
  pairwise_actor: string
  real_did_actor: string
  proposed_account: RecordAccount | null
}

/** The learner's answer to the records part of an access request. */
export interface RecordShareDecision {
  course_ids: string[]
  include_interactions: boolean
  identifier: IdentifierChoice
}

/** A grant's record share as the learner sees it. */
export interface GrantRecords {
  courses: CourseChoice[]
  include_interactions: boolean
  identifier: '' | 'pairwise' | 'real_did' | 'proposed'
  actor_name: string
  /** Absent once the share has stopped sending. */
  status: OutboxStatus | null
}

/** What an access log row records (`AccessAction` in src-tauri/src/domain/record_sending.rs). */
export type AccessAction = 'send' | 'void'

/** One send in the learner-readable access log. */
export interface RecordAccessEntry {
  seq: number
  at: string
  recipient_id: string
  recipient_kind: RecipientKind
  recipient_name: string
  action: AccessAction
  scope: RecordScope
  record_count: number
  identifier: string
  accepted: boolean
  detail: string | null
}

/**
 * A record a recipient refused at its last try
 * (src-tauri/src/record_sending/outbox.rs), from `record_send_failures`,
 * shown in the activity log beside the record.
 */
export interface SendFailure {
  recipient_id: string
  record_id: string
  attempts: number
  last_error: string
  next_attempt_at: string | null
  /** Not refused but not sent to that record share: a statement a unit wrote about an activity under no course. Not tried again. */
  skipped: boolean
}

/**
 * One row of the activity log view (src-tauri/src/domain/learning_record.rs),
 * from `learning_records_list`, newest first.
 */
export interface LearningRecordEntry {
  id: string
  kind: 'completion' | 'interaction'
  /** xAPI verb short name: registered, launched, progressed, completed, passed, failed, scored, responded, voided, satisfied, abandoned (cmi5). */
  verb: string
  course_id: string
  course_title: string | null
  element_id: string | null
  element_title: string | null
  /** The activity's identifier, a DID URL. */
  activity_id: string
  summary: boolean
  bytes: number
  recorded_at: string
  percent: number | null
  /** Scaled score, -1 to 1. */
  score: number | null
}

/**
 * A signed activity log export, from `learning_records_export`: write both
 * strings to disk unchanged; the signature covers the statement file's exact bytes.
 */
export interface LearningRecordExport {
  statements: string
  signature: string
}

export interface AuthorizedCourseAttestor {
  did: string
  public_key_hex: string
}

export interface CourseEvidenceRequirement {
  kind: string
  format_version: number
}

export interface CourseCompletionPolicy {
  format_version: number
  required_attestors: number
  authorized_attestors: AuthorizedCourseAttestor[]
  evidence_requirements: CourseEvidenceRequirement[]
}

// ---- Enrollment ----

export interface Enrollment {
  id: string
  course_id: string
  course_document_cid: string | null
  course_document_version: number | null
  completion_policy_json: string | null
  enrolled_at: string
  completed_at: string | null
  status: string
  updated_at: string
  /** The lesson last opened in this enrolment, on any of the learner's devices. */
  last_element_id: string | null
  last_activity_at?: string | null
}

/** Length of a course or tutorial and the learner's progress through it by
 *  time (`list_course_timings`). Lengths are recorded where the data has
 *  them and estimated otherwise; see `domain/course_timing.rs`. */
export interface CourseTiming {
  course_id: string
  /** Recorded plus estimated length of every element. 0 for no elements. */
  total_seconds: number
  element_count: number
  /** At least one element's length is an estimate. */
  estimated: boolean
  /** The most recently active enrolment in this course, if any. */
  progress: CourseTimingProgress | null
}

export interface CourseTimingProgress {
  enrollment_id: string
  /** Any lesson opened, element progress recorded, or the course finished. */
  started: boolean
  completed: boolean
  completed_seconds: number
  remaining_seconds: number
  /** Whole percent of the total time done; null when it cannot be computed. */
  percent: number | null
  /** The lesson Resume opens. */
  next_element_id: string | null
  next_element_title: string | null
  next_element_seconds: number | null
}

/** Where the player opens a course (`resume_lesson`). */
export interface ResumeLesson {
  chapter_id: string
  element_id: string
}

export interface ElementProgress {
  id: string
  enrollment_id: string
  element_id: string
  status: string
  score: number | null
  time_spent: number
  completed_at: string | null
  updated_at: string
}

export interface UpdateProgressRequest {
  element_id: string
  status: string
  score?: number | null
  time_spent?: number | null
}

/// A learner's persisted response to a built-in assessment element. Used by
/// the player to restore and display a prior response on revisit.
export interface ElementSubmissionRecord {
  element_id: string
  /** Raw, component-defined answer payload (JSON string). */
  answers_json: string | null
  score: number
  created_at: string
}

// ---- Proficiency + Reputation ----
//
// Post-migration 040: SkillProof / EvidenceRecord / SkillAssessment
// types are retired along with the SkillProof pipeline. Callers should
// model skill claims as `Credential` rows (see the VC types further
// down). The ProficiencyLevel union and ReputationAssertion stay —
// both are reused by the VC-first world.

export type ProficiencyLevel = 'remember' | 'understand' | 'apply' | 'analyze' | 'evaluate' | 'create'

export interface ReputationAssertion {
  id: string
  actor_address: string
  role: string
  skill_id: string | null
  proficiency_level: string | null
  score: number
  evidence_count: number
  computation_spec: string
  updated_at: string
}

// ---- Reputation ----

export type ReputationRole = 'instructor' | 'learner' | 'assessor' | 'author' | 'mentor'

export interface FullReputationAssertion {
  id: string
  actor_address: string
  role: string
  skill_id: string | null
  proficiency_level: string | null
  score: number
  confidence: number
  evidence_count: number
  distribution: DistributionMetrics | null
  computation_spec: string
  window_start: string | null
  window_end: string | null
  updated_at: string
}

export interface DistributionMetrics {
  median_impact: number
  impact_p25: number
  impact_p75: number
  learner_count: number
  impact_variance: number
}

export interface InstructorRanking {
  actor_address: string
  skill_id: string
  proficiency_level: string
  impact_score: number
  confidence: number
  learner_count: number
  median_impact: number
  rank: number
}

export interface ReputationQuery {
  actor_address?: string | null
  role?: string | null
  skill_id?: string | null
  proficiency_level?: string | null
  limit?: number | null
}

export interface RecomputeResult {
  assertions_updated: number
  deltas_recomputed: number
  duration_ms: number
}

export interface ReputationVerificationResult {
  score_matches: boolean
  confidence_matches: boolean
  recomputed_score: number
  recomputed_confidence: number
  claimed_score: number
  claimed_confidence: number
  max_diff: number
}

// ---- Snapshots ----

export type SnapshotStatus = 'pending' | 'building' | 'outcome_unknown' | 'submitted' | 'confirmed' | 'failed' | 'failed_on_chain'

export interface SnapshotRecord {
  id: string
  actor_address: string
  subject_id: string
  role: string
  skill_count: number
  tx_status: string
  tx_hash: string | null
  error_message: string | null
  snapshot_at: string
  confirmed_at: string | null
  computation_spec: string | null
  credential_id: string | null
}

export interface CreateSnapshotParams {
  subject_id: string
  role: string
}

// ---- Governance ----

export interface GovernanceGenesisLocator {
  version: number
  dao_id: string
  content_hash: string
  locations: string[]
}

/** Returned by `governance_preview_genesis_locator`. Retrieval and sharing
 *  must use `canonical_uri`, never the text that was typed. */
export interface ReviewedGenesisLocator extends GovernanceGenesisLocator {
  canonical_uri: string
}

export interface GenesisMemberPreview {
  member_id: string
  identity_public_key_hex: string
  consensus_public_key_hex: string
  governance_public_key_hex: string
}

export interface GenesisPreview {
  dao_id: string
  /** Hash of the genesis core; equals `dao_id` for every valid envelope. */
  core_hash: string
  /** BLAKE3 of the exact signed envelope bytes. */
  envelope_hash: string
  name: string
  scope_type: string
  scope_id: string
  protocol_version: number
  rules_version: string
  rules_hash: string
  proposal_approval_numerator: number
  proposal_approval_denominator: number
  minimum_turnout_count: number
  committee_size: number
  receipt_threshold: number
  outcome_threshold: number
  qualification_policy_version: string
  accepted_issuers: string[]
  accepted_assessment_evidence: string[]
  cometbft_chain_id: string
  initial_epoch: number
  initial_height: number
  activation_time_unix: number
  members: GenesisMemberPreview[]
}

export interface RetrievedGenesisPreview {
  locator: GovernanceGenesisLocator
  resolved_from: string
  genesis_json: string
  preview: GenesisPreview
}

export interface DefaultGenesisStatus {
  preview: GenesisPreview
  genesis_json: string
  pinned: boolean
}

export interface PinGenesisResponse {
  preview: GenesisPreview
  newly_pinned: boolean
  /** A differently signed envelope over the same core was already pinned and kept. */
  stored_envelope_differs: boolean
}

/** Returned by `sentinel_holdout_list`. */
export interface SentinelHoldoutRef {
  id: string
  encrypted_cid: string
  model_kind: string
  threshold: number
  created_at: string
}

export interface SentinelHoldoutSealedShare {
  share_index: number
  stake_address: string
  member_did: string
  sealed_share_hex: string
}

export interface SentinelHoldoutKeyPolicy {
  version: number
  model_kind: string
  threshold: number
  shares: SentinelHoldoutSealedShare[]
}

export interface SentinelHoldoutPlaintextShare {
  share_index: number
  y_hex: string
}

// ---- Opinions (Field Commentary) ----

export interface OpinionRow {
  id: string
  author_address: string
  subject_field_id: string
  title: string
  summary: string | null
  video_cid: string
  thumbnail_cid: string | null
  duration_seconds: number | null
  credential_proof_ids: string[]
  signature: string
  public_key: string | null
  published_at: string
  received_at: string
  withdrawn: boolean
  withdrawn_reason: string | null
  on_chain_tx: string | null
  /** Where this opinion came from. `"ai_generated"` marks seeded example
   *  content; `null`/missing means user-created. Added in migration 031. */
  provenance?: string | null
  /** The author when this device can name them; never the stake address. */
  author?: PersonRef
}

export interface PublishOpinionRequest {
  subject_field_id: string
  title: string
  summary?: string | null
  video_cid: string
  thumbnail_cid?: string | null
  duration_seconds?: number | null
  /** Skill proof IDs the author stakes. ≥ 1 required; at least one must be under `subject_field_id`. */
  credential_proof_ids: string[]
}

// ---- Catalog ----

export interface CatalogEntry {
  course_id: string
  title: string
  description: string | null
  author_address: string
  content_cid: string
  thumbnail_cid: string | null
  tags: string[] | null
  skill_ids: string[] | null
  version: number
  published_at: string
  received_at: string
  pinned: boolean
  on_chain_tx: string | null
  /** `"course"` or `"tutorial"`. Older announcements default to `"course"`. */
  kind: string
  /** The owner and team, once this device has fetched and verified the course document. */
  author_did?: string | null
  author_name?: string | null
  author_username?: string | null
  co_instructors?: PersonRef[]
}

// ---- Sync ----

export interface DeviceInfo {
  id: string
  device_name: string | null
  platform: string | null
  first_seen: string
  last_synced: string | null
  is_local: boolean
  peer_id: string | null
}

export interface SyncStatus {
  device_count: number
  queue_length: number
  auto_sync: boolean
  last_sync: string | null
  devices: DeviceSyncSummary[]
}

export interface DeviceSyncSummary {
  device_id: string
  device_name: string | null
  last_synced: string | null
  tables_synced: number
  is_online: boolean
}

export interface SyncResult {
  rows_sent: number
  rows_received: number
  rows_merged: number
  table_stats: [string, number, number][]
  duration_ms: number
}

export interface SyncHistoryEntry {
  device_id: string
  device_name: string | null
  synced_at: string
  rows_sent: number
  rows_received: number
  direction: string
}

// ---- Exact course-completion endorsements ----

export interface CourseCompletionEndorsement {
  binding: CourseCompletionBinding
  attestor_did: string
  attestor_public_key_hex: string
  signature_hex: string
}

export interface CourseCompletionEndorsementStatus {
  claim_id: string
  required_attestors: number
  valid_attestors: string[]
  rejected_endorsements: number
  satisfied: boolean
  endorsements: CourseCompletionEndorsement[]
}

// ---- Taxonomy (skill graph) ----

export interface SubjectFieldInfo {
  id: string
  name: string
  description: string | null
  icon_emoji: string | null
  /** Stable atlas colour and region; null for a field the bundled taxonomy does not place. */
  atlas_slot: number | null
  subject_count: number
  skill_count: number
  created_at: string | null
}

export interface SubjectInfo {
  id: string
  name: string
  description: string | null
  subject_field_id: string | null
  subject_field_name: string | null
  skill_count: number
  created_at: string | null
}

export interface SkillInfo {
  id: string
  name: string
  description: string | null
  subject_id: string | null
  subject_name: string | null
  subject_field_id: string | null
  subject_field_name: string | null
  bloom_level: string
  prerequisite_count: number
  dependent_count: number
  created_at: string | null
}

export interface SkillSummary {
  id: string
  name: string
  bloom_level: string
  subject_name: string | null
}

export interface SkillRelation {
  skill_id: string
  skill_name: string
  bloom_level: string
  relation_type: string
}

export interface SkillDetail {
  skill: SkillInfo
  prerequisites: SkillSummary[]
  dependents: SkillSummary[]
  related: SkillRelation[]
}

export interface SkillGraphEdge {
  skill_id: string
  skill_name: string
  skill_bloom: string
  prerequisite_id: string
  prerequisite_name: string
  prerequisite_bloom: string
}

/** A non-prerequisite relation; undirected, so the stored order carries no meaning. */
export interface SkillGraphRelation {
  skill_id: string
  related_skill_id: string
  /** `related`, `complementary` or `alternative`; the backend reads any other stored value as `related`. */
  relation_type: string
}

export interface ElementSkillTag {
  skill_id: string
  skill_name: string
  bloom_level: string
  weight: number
}

// ---- Integrity / Sentinel ----

export type SessionOutcome = 'clean' | 'flagged' | 'suspended'
export type FlagSeverity = 'info' | 'warning' | 'critical'
/** Anomaly flags the backend recognises (`flag_severity`); unknown flags are info. */
export type FlagType =
  | 'tab_switching'
  | 'app_switch'
  | 'paste_detected'
  | 'paste_classifier_anomaly'
  | 'paste_classifier_critical'
  | 'bot_suspected'
  | 'low_integrity'
  | 'behavior_shift'
  | 'no_face'
  | 'multiple_faces'
  | 'face_mismatch'
  | 'prolonged_absence'
  | 'frequent_absence'
  | 'gaze_wander'
  | 'gaze_occluded'
  | 'device_glance'
  | 'virtual_camera'
  | 'spoof_suspected'
  | 'external_display'
  | 'display_change'
  | 'split_screen'
  | 'screen_captured'
  | 'hidden_overlay'
  | 'cheat_tool_process'
  | 'unauthorized_process'
  | 'ai_assistant_running'
  | 'screen_share_running'
  | 'phantom_hotkey'
  | 'phantom_hotkey_repeated'
  | 'in_app_assistant_during_attempt'
  | 'mcp_call_during_attempt'
  | 'foreign_accessibility_service'
  | 'debug_bridge_enabled'
  | 'obscured_touch'
  | 'response_below_reading_floor'
  | 'response_relay_lag'
  | 'response_idle_burst'
  | 'answer_change_after_idle'
  | 'gaze_down_then_response'
  | 'voice_then_response'
  | 'camera_degraded'

export interface IntegritySession {
  id: string
  enrollment_id: string | null
  status: IntegritySessionStatus
  integrity_score: number | null
  critical_count: number
  warning_count: number
  started_at: string
  ended_at: string | null
  /**
   * `local`; `device_attested` once this device's platform attestation
   * verified; `companion_attested` once a paired phone's did (a genuine phone
   * was present, nothing is claimed about this computer).
   */
  assurance_level: string
  /** Items whose first visit arrived with response-process timing. */
  response_items: number
  /** The locked trust profile; null until one is chosen. */
  trust_profile: TrustProfile | null
}

/**
 * Trust profile: the fixed signal set a session runs, chosen by the backend
 * at session start and locked (`alexandria_studio::integrity::TrustProfile`).
 */
export type TrustProfile = 'core' | 'attested' | 'camera' | 'full'
/** A signal a profile adds to the core set. */
export type ProfileSignal = 'device_attestation' | 'camera'

/**
 * Verification rung: positive evidence that the learner did the work,
 * independent of the device (`alexandria_studio::integrity::VerificationRung`).
 * A ladder: each rung needs every rung below it.
 */
export type VerificationRung = 'none' | 'process' | 'probed' | 'consistent' | 'live'

/** A signal's certified rates (`measurement::CertifiedSignal`). */
export interface CertifiedSignal {
  llr: number
  precision: number
  recall: number
}

/** The certification a coverage statement's rates come from. */
export interface CoverageCertificationRef {
  version: string
  date: string
  digest: string
  corpus_digest: string
}

/**
 * What a session under a trust profile and verification rung checked and did
 * not check. Content-addressed: credentials carry its digest, resolved offline
 * by `integrity_coverage_statement`.
 */
export interface CoverageStatement {
  format: number
  version: string
  profile: TrustProfile
  rung: VerificationRung
  checked: string[]
  not_checked: string[]
  platform_ceilings: string[]
  measurement: string
  certification: CoverageCertificationRef | null
  certified_signals: Record<string, CertifiedSignal>
}
export type ProfileExclusionReason =
  | 'not_attested'
  | 'no_camera'
  | 'camera_not_consented'
  | 'not_benchmarked'
  | 'over_budget'

/** One flag per capability: what the device has, or what was consented. */
export interface SentinelCapabilities {
  camera: boolean
  microphone: boolean
  companion_phone: boolean
}

/** Request for `integrity_select_profile`. */
export interface ProfileRequest {
  capabilities: SentinelCapabilities
  consent: SentinelCapabilities
  /** Assessments only: the sponsor role whose policy sets the floor. */
  role_assessment_id: string | null
  /**
   * Assessments only: the credential request whose issuance policy sets the
   * floor, read from the request as this device verified it. Never with a role.
   */
  exchange_request_id?: string | null
}

export interface ProfileExclusion {
  profile: TrustProfile
  reasons: ProfileExclusionReason[]
}

/** One device's camera benchmark, per pass (`sentinel::camera_budget`). */
export interface DeviceBenchmark {
  detect_ms: number
  liveness_ms: number
  track_ms: number
}

/** The most a camera profile may spend per pass, and its detection cadence. */
export interface CameraBudget {
  detect_ms: number
  liveness_ms: number
  track_ms: number
  /** Longest gap between detector runs while a face is tracked, in ms. */
  detect_interval: number
}

/** A policy floor judged against a session. */
export interface PolicyFloor {
  required: TrustProfile | null
  profile: TrustProfile | null
  satisfied: boolean
  missing: ProfileSignal[]
}

/** Reply of `integrity_select_profile`. */
export interface SelectedProfile {
  profile: TrustProfile
  inputs: {
    device_attested: boolean
    capabilities: SentinelCapabilities
    consent: SentinelCapabilities
    budget: { camera: boolean; full: boolean } | null
    floor: TrustProfile | null
  }
  excluded: ProfileExclusion[]
  not_run: ProfileSignal[]
  benchmark: DeviceBenchmark | null
  camera_budget: CameraBudget
  full_budget: CameraBudget
  policy_floor: PolicyFloor
}

/** Result of `integrity_attest_session` (mobile device attestation). */
export interface AttestSessionResponse {
  supported: boolean
  stored: boolean
  assurance_level: string
  unverified?: { outcome: 'no_trust_material' } | { outcome: 'failed'; reason: string } | null
}

/** Window camera scores; what a paired phone sends when it is the camera. */
export type CameraFeatures = NonNullable<WindowFeatures['camera']>

/** Desktop: the one-time code a paired phone joins with. */
export interface CompanionOfferResponse {
  code: string
  /** Unix seconds. */
  expires_at: number
}

/** Desktop: a phone joined the session and its attestation was stored. */
export interface CompanionPaired {
  assurance_level: string
  camera: boolean
  unverified?: AttestSessionResponse['unverified']
}

/** Phone: this phone joined a desktop session. */
export interface CompanionJoined {
  session_id: string
  assurance_level: string
  camera: boolean
}

// ---------------------------------------------------------------------------
// Sentinel backend ML (Rust: tract + candle). Mirrors the structs in
// `src-tauri/src/sentinel/types.rs` + `src-tauri/src/commands/sentinel_ml.rs`.
// ---------------------------------------------------------------------------

export interface KeystrokeEvent {
  key: string
  dwellMs: number
  flightMs: number
}

export interface MousePoint {
  x: number
  y: number
  t: number
}

export interface DigraphFeatures {
  dwellMs1: number
  dwellMs2: number
  flightMs: number
  speedRatio: number
}

export interface ScorePasteResponse {
  features: number[]
  score: number
  classifier: LoadedClassifierInfo
}

export interface LoadedClassifierInfo {
  source: 'bundled'
  version: string
}

// One detected face from the backend YuNet detector. Bbox is
// `[x, y, w, h]` and landmarks are `[right_eye, left_eye, nose,
// right_mouth, left_mouth]`, all in original-frame pixels.
export interface FaceDetection {
  bbox: [number, number, number, number]
  landmarks5: [number, number][]
  score: number
}

// Head-pose / gaze estimate for one camera frame. `screenX/Y` are the
// calibrated point-of-regard in normalized screen space, present only
// when a per-user calibration model exists.
export interface GazeEstimate {
  yaw: number
  pitch: number
  screenX: number | null
  screenY: number | null
  onScreen: boolean
  occluded: boolean
  confidence: number
}

export interface ScoreGazeResponse {
  estimate: GazeEstimate
  faceCount: number
  /** Best detection for overlay — present when a face was found. */
  detection?: FaceDetection | null
  /**
   * Presentation-attack estimate, present only on ticks a trigger ran it
   * (new face track, confidence drop, slow refresh). Advisory per tick.
   */
  liveness?: LivenessEstimate | null
  /** True when the face was tracked from the last detection, not detected. */
  tracked: boolean
}

/**
 * `sentinel_score_gaze` reply: the tick, or `{ dropped: true }` when a newer
 * frame replaced this one before the inference thread reached it.
 */
export type ScoreGazeReply = ScoreGazeResponse | { dropped: true }

export function isDroppedGaze(reply: ScoreGazeReply | null | undefined): reply is { dropped: true } {
  return typeof reply === 'object' && reply !== null && 'dropped' in reply && reply.dropped === true
}

export interface LivenessEstimate {
  /** Probability the face is a live person in front of the camera. */
  real_prob: number
  spoof_suspected: boolean
}

// Per-frame gaze features (head-pose proxies + coarse iris offset),
// captured during the wizard's 9-point calibration step.
export interface GazeFeatures {
  yaw: number
  pitch: number
  roll: number
  irisDx: number
  irisDy: number
}

// One labeled calibration sample: features paired with the known
// screen target the user was looking at.
export interface GazeCalibSample {
  yaw: number
  pitch: number
  roll: number
  irisDx: number
  irisDy: number
  targetX: number
  targetY: number
}

export interface UserModelStatus {
  model_kind: 'keystroke_ae' | 'mouse_cnn' | string
  trained_epochs: number
  training_samples: number
  train_loss: number | null
  updated_at: string
}

export interface TrainKeystrokeAeResponse {
  train_loss: number
  training_samples: number
  trained_epochs: number
}

export interface TrainMouseCnnResponse {
  train_loss: number
  training_samples: number
  trained_epochs: number
}

export interface TrainGazeCalibResponse {
  train_loss: number
  training_samples: number
  trained_epochs: number
}

/** Parsed labeled-samples blob returned by `sentinel_holdout_evaluate`. */
export interface SentinelPriorBlob {
  schema_version: number
  model_kind: string
  label: string
  samples: unknown[]
  notes?: string | null
  contributor_attribution?: string | null
}

export interface IntegritySnapshot {
  id: string
  session_id: string
  typing_score: number | null
  mouse_score: number | null
  human_score: number | null
  tab_score: number | null
  paste_score: number | null
  devtools_score: number | null
  camera_score: number | null
  composite_score: number | null
  ai_paste_anomaly: number | null
  gaze_offscreen_ratio: number | null
  anomaly_flags: string[]
  captured_at: string
  /** Session status once this snapshot counted; set only on submit. */
  session_status?: IntegritySessionStatus
  /** The window's consistency score; set only on submit. */
  consistency_score?: number
  /** What the fusion saw once this snapshot counted; set only on submit. */
  fusion?: FusionSummary
}

/**
 * Integrity session status. A single flag sends a session to `review`;
 * `flagged` needs two independent channels over threshold or a failed
 * verification; only backend-recorded tamper flags `suspended` it.
 */
export type IntegritySessionStatus = 'active' | 'completed' | 'review' | 'flagged' | 'suspended'

/** One evidence channel in a session's fusion (`alexandria_studio::integrity`). */
export interface ChannelEvidence {
  channel: string
  /** Accumulated log-likelihood ratio; zero when no signal has a ratio. */
  llr: number
  over_threshold: boolean
  signals: string[]
}

export interface FusionSummary {
  manifest_version: string
  profile: string
  /** Null when the manifest certifies nothing for this profile. */
  threshold: number | null
  channels: ChannelEvidence[]
  /** Observed signals with no measured ratio: they contributed zero. */
  advisory: string[]
}

/**
 * Raw features of one snapshot window, submitted by the collector. Mirrors
 * `alexandria_studio::integrity::WindowFeatures`; measurements only.
 */
export interface WindowFeatures {
  typing: {
    keystrokes: number
    mean_dwell_ms: number
    mean_flight_ms: number | null
    speed_wpm: number
  }
  mouse: {
    points: number
    velocity_samples: number
    mean_velocity: number
    velocity_variance: number
  }
  baseline: {
    typing_samples: number
    avg_dwell_ms: number
    avg_flight_ms: number
    speed_wpm: number
    mouse_samples: number
    avg_velocity: number
  } | null
  focus: {
    tab_switches: number
    unfocused_ms: number
    app_switches: number
    app_unfocused_ms: number
    environment_changed: boolean
  }
  clipboard: { paste_events: number; pasted_chars: number }
  /** Latest native display sample; null where the platform has no probe. */
  display: {
    display_count: number
    external_display: boolean
    split_screen: boolean
    screen_captured: boolean
    native_toggle: boolean
  } | null
  display_changes: number
  /** Null off Android. */
  android: { foreign_accessibility_services: number; adb_enabled: boolean } | null
  obscured_touches: number
  /** Null on mobile and Wayland. */
  overlay: { suspicious: number; scanned: number; allowlisted: number } | null
  /** Null on mobile. */
  processes: { categories: WatchCategory[]; watched: number; scanned: number } | null
  /** Null when the global hotkey monitor is not running. */
  hotkeys: { native: number; phantom: number } | null
  /** Present only while the camera is opted in. */
  camera: {
    device_virtual: boolean | null
    face_present: boolean | null
    face_count: number | null
    face_consistency: number | null
    face_similarity: number | null
    face_match: boolean | null
    consecutive_no_face: number
    face_checks: number
    face_absent_checks: number
    gaze_checks: number
    gaze_offscreen_checks: number
    gaze_occluded_checks: number
    gaze_down_glances: number
    liveness_checks: number
    liveness_spoof_checks: number
    liveness_real_prob: number | null
  } | null
  models: {
    paste_anomaly: number | null
    keystroke_anomaly: number | null
    mouse_human_prob: number | null
    advisory_enabled: boolean
    paste_classifier_enabled: boolean
  }
  /** Response-process timing per item; null where nothing is answered. */
  response: ResponseFeatures | null
}

/**
 * How a learner answers an item: the timing features are the same for each.
 * `voice` is a spoken answer to a question heard in an interview.
 */
export type ResponseInputKind = 'choice' | 'text' | 'plugin' | 'voice'

/**
 * Mirrors `alexandria_studio::integrity::ResponseFeatures`: per-visit
 * aggregates only; the input timeline stays on the client.
 */
export interface ResponseFeatures {
  /** Item visits that ended in this window. */
  items: ItemResponse[]
  baseline: ResponseBaseline | null
  /** Response events that followed a gaze-down within a few seconds. */
  gaze_down_then_response: number
  /** Response events that followed a second-voice event within a few seconds. */
  voice_then_response: number
}

export interface ItemResponse {
  item_id: string
  input: ResponseInputKind
  /** Characters to read: prompt plus options. */
  chars: number
  /** Bank difficulty 1 to 5, or null. */
  difficulty: number | null
  /** A return to an item already visited; never judged against the floor. */
  revisit: boolean
  first_input_ms: number
  commit_ms: number
  revisions: number
  idle_bursts: number
  changes_after_idle: number
}

/** First-visit timings from earlier sessions (`history`) or this attempt. */
export interface ResponseBaseline {
  source: 'attempt' | 'history'
  items: ResponseBaselineItem[]
}

export interface ResponseBaselineItem {
  chars: number
  difficulty: number | null
  first_input_ms: number
}

/** Native display arrangement reported by `sentinel_display_topology`. */
export interface DisplayTopology {
  display_count: number
  external_display: boolean
  mirrored: boolean
  split_screen: boolean
  native_transitions?: number
  source: string
}

/** Android-only environment report from `sentinel_android_environment`. */
export interface AndroidEnvironment {
  accessibility_services: Array<{ id: string; system: boolean }>
  foreign_accessibility: string[]
  adb_enabled: boolean
  development_settings_enabled: boolean
  shield_active: boolean
  overlay_hiding_supported: boolean
  obscured_touches: number
  sdk_int: number
  source: string
}

/** Desktop hidden-overlay scan from `sentinel_hidden_overlay`. */
export interface OverlayWindow {
  pid: number
  owner: string
  title: string | null
  width: number
  height: number
  on_screen: boolean
  reason: string
}
export interface OverlayScan {
  suspicious: OverlayWindow[]
  allowlisted: number
  scanned: number
  source: string
}

/** Desktop process watchlist scan from `sentinel_process_scan`. */
export type WatchCategory =
  | 'ai_assistant' | 'interview_cheat' | 'remote_desktop' | 'virtual_camera' | 'screen_share' | 'virtual_machine'
export interface WatchedProcess {
  pid: number
  name: string
  identifier: string
  category: WatchCategory
  rule: string
}
export interface ProcessScan {
  watched: WatchedProcess[]
  scanned: number
  source: string
}

/** Desktop global-hotkey monitor state from `sentinel_hotkeys_status`. */
export interface HotkeyStatus {
  supported: boolean
  permission_granted: boolean
  running: boolean
  source: string
  os_combos: string[]
  cmd_is_system: boolean
}
export interface HotkeyEvent {
  at_ms: number
  combo: string
}

export interface BehavioralProfile {
  userId: string
  deviceFingerprint: string
  typingPattern: {
    avgDwellTime: number
    avgFlightTime: number
    speedWpm: number
    sampleCount: number
  }
  mousePattern: {
    avgVelocity: number
    avgAcceleration: number
    clickPrecision: number
    sampleCount: number
  }
  lastUpdated: number
  /** Recent first-visit response timings: the learner's response baseline. */
  responsePattern?: { recent: ResponseBaselineItem[] }
  aiModels?: {
    faceEnrollment?: {
      vector: number[]
      frameCount: number
      updatedAt: number
    }
  }
}

export interface StartSessionResponse {
  session_id: string
}

/** `integrity_submit_snapshot` request: raw features only; the backend scores. */
export interface SubmitSnapshotRequest {
  session_id: string
  element_id: string
  features: WindowFeatures
}

/** Content document structure returned from the content store */
export interface ContentDocument {
  content_type: string
  body: string
  metadata?: Record<string, unknown>
}

/** Quiz question model embedded in content */
export interface QuizQuestion {
  id: string
  type: 'single_choice' | 'multiple_choice' | 'true_false' | 'short_answer'
  prompt: string
  options?: string[]
  correct_indices?: number[]
  correct_answer?: string
  explanation?: string
  /** Optional three-step hint ladder for practice quizzes, shown one step at a time offline. */
  hints?: string[]
  points: number
  difficulty: number
}

/** A complete quiz/assessment definition */
export interface QuizDefinition {
  title: string
  description?: string
  time_limit_seconds?: number
  pass_threshold: number
  questions: QuizQuestion[]
  skill_tags?: { skill_id: string; weight: number }[]
}

/** Result of completing a quiz */
export interface QuizResult {
  total_points: number
  earned_points: number
  score: number
  passed: boolean
  answers: { question_id: string; correct: boolean; points: number }[]
  time_spent_seconds: number
}

// ---- P2P ----

export interface P2PStatus {
  is_running: boolean
  peer_id: string | null
  listening_addresses: string[]
  connected_peers: number
  subscribed_topics: string[]
  nat_status: string
  relay_addresses: string[]
}

/// Connected peer info returned by `p2p_peers`.
///
/// Currently the backend returns just the peer ID string for each
/// connected peer. Address and protocol info may be added later when
/// the swarm command channel supports richer queries.
export type PeerInfo = string

// ---- Tutoring ----

/** What a call is for; see src/utils/callKinds.ts. */
export type CallKind =
  | 'tutoring'
  | 'classroom'
  | 'interview_panel'
  | 'interview_candidate'
  | 'interview_assistant'
  | 'plugin'

export interface TutoringSessionInfo {
  id: string
  title: string
  ticket: string | null
  status: 'active' | 'ended' | 'cancelled'
  created_at: string
  ended_at: string | null
  kind: CallKind
  /** The classroom, interview or plugin element the call belongs to. */
  context_id: string | null
  /** Who opened the room: this profile (with its DID) when it hosted, else the name the host announced. */
  host?: PersonRef | null
  /** Other names announced in the call. */
  participants?: PersonRef[]
}

export interface TutoringPeer {
  node_id: string
  display_name: string | null
  broadcasts: string[]
  connected: boolean
  mic_on?: boolean | null
  speaking?: boolean | null
}

export interface TutoringSessionStatus {
  requires_guardian: boolean
  invitation?: string | null
  session_id: string
  session_title: string
  ticket: string
  peers: TutoringPeer[]
  video_enabled: boolean
  audio_enabled: boolean
  self_speaking?: boolean
  screen_sharing: boolean
  /** The camera peers see, by the system's name for it; null when the camera is off or the screen is shared. */
  camera_name?: string | null
  started_at: number
}

export interface TutoringVideoFrame {
  node_id: string
  jpeg_b64: string
  width: number
  height: number
}

export interface TutoringChatMessage {
  sender: string
  sender_name: string | null
  text: string
  timestamp: number
}

export interface TutoringTranscriptMessage {
  sender: string
  sender_name: string | null
  text: string
  confidence: number | null
  timestamp: number
}

/** A voice the candidate's microphone heard start (`tutoring:voice-onset`). */
export interface VoiceOnsetEvent {
  /** Milliseconds since the Unix epoch. */
  at_ms: number
  /** `primary`: the voice heard on this device from the start; `other`: one pitched well apart from it. */
  speaker: 'primary' | 'other'
}

/** The candidate's answer to a marked question, as their app timed it. */
export interface InterviewAnswerSignal {
  question_id: string
  /** From the end of the question to the candidate's first speech. */
  latency_ms: number
  /** Median latency of the candidate's own first answers; null until three. */
  baseline_ms: number | null
  gaze_down_before: boolean
  second_voice_before: boolean
}

/**
 * Mirrors `tutoring::interview_signal::InterviewSignal` (serde's external
 * tagging): the panel marks a question; the candidate's app sends an answer's
 * timing or a second voice. Travels over the call's encrypted room channel.
 */
export type InterviewSignal =
  | { question: { question_id: string } }
  | { answer: InterviewAnswerSignal }
  | 'second_voice'
  /** Panel to candidate: an unscripted live segment was completed. */
  | { live_segment: { segment_id: string } }

/** `tutoring:interview-signal`: a signal from another participant in the call. */
/** Whose interview choices a room-channel message carries. */
export type InterviewConsentSubject = 'candidate' | { panelist: { member_id: string } }

/** One participant's interview choices. Camera and voice checks are part of the integrity check. */
export interface InterviewConsentChoices {
  transcript: boolean
  integrity: boolean
  camera: boolean
  voice: boolean
}

/** A participant's choices as their own device announced them; `sender` is the signing node. */
export interface InterviewConsentMessage {
  sender: string
  sender_name: string | null
  subject: InterviewConsentSubject
  choices: InterviewConsentChoices
  timestamp: number
}

export interface InterviewSignalMessage {
  sender: string
  sender_name: string | null
  signal: InterviewSignal
  timestamp: number
}

export interface DeviceCheckResult {
  has_camera: boolean
  camera_name: string | null
  has_audio: boolean
  error: string | null
}

export interface AudioDeviceInfo {
  id: string
  name: string | null
  is_default: boolean
}

export interface CameraDeviceInfo {
  index: string
  name: string
}

export interface DeviceList {
  audio_inputs: AudioDeviceInfo[]
  audio_outputs: AudioDeviceInfo[]
  cameras: CameraDeviceInfo[]
  selected_audio_input: string | null
  selected_audio_output: string | null
}

export interface AudioLevelEvent {
  mic_level: number
  output_level: number
}

// ---- Interview assistant ----

export type InterviewStatus = 'draft' | 'ready' | 'live' | 'completed'
export type InterviewParticipantRole = 'interviewer' | 'candidate' | 'observer'
export type InterviewCriterionStatus = 'not_covered' | 'partial' | 'covered'
export type InterviewTranscriptSource = 'local_stt' | 'remote_stt' | 'manual'
export type InterviewFollowupStatus = 'suggested' | 'asked' | 'dismissed'

export interface InterviewSession {
  id: string
  title: string
  objective: string | null
  role_assessment_id: string | null
  tutoring_session_id: string | null
  status: InterviewStatus
  duration_minutes: number
  retention_days: number
  record_audio: boolean
  record_video: boolean
  sentinel_enabled: boolean
  integrity_session_id: string | null
  summary: string | null
  conclusion: string | null
  created_at: string
  started_at: string | null
  ended_at: string | null
  expires_at: string
}

export interface InterviewParticipant {
  id: string
  session_id: string
  peer_id: string | null
  display_name: string
  role: InterviewParticipantRole
  pseudonym: string
  consent_transcription: boolean
  consent_audio_recording: boolean
  consent_video_recording: boolean
  consent_sentinel: boolean
  consent_camera: boolean
  /** Voice checks in the participant's integrity check. */
  consent_voice: boolean
  consented_at: string | null
  revoked_at: string | null
  /** Where the recorded choices were given; null until they answer. */
  consent_source: InterviewConsentSource | null
  /** The organisation's id for a panel member, shared by the panel's devices. */
  member_id: string | null
  /** The participant this device answers for itself. */
  this_device: boolean
}

export type InterviewConsentSource = 'own_device' | 'hand_over'

export interface InterviewCriterion {
  id: string
  session_id: string
  label: string
  position: number
  status: InterviewCriterionStatus
  notes: string | null
  /** Follow-up questions authored for this criterion. */
  follow_ups: string[]
}

export interface InterviewTranscriptSegment {
  id: string
  session_id: string
  participant_id: string
  speaker_label: string
  text: string
  start_ms: number
  end_ms: number
  is_final: boolean
  confidence: number | null
  source: InterviewTranscriptSource
  created_at: string
}

export interface InterviewNote {
  id: string
  session_id: string
  text: string
  is_private: boolean
  created_at: string
  updated_at: string
}

export interface InterviewFollowup {
  id: string
  session_id: string
  source_segment_id: string | null
  criterion_id: string | null
  question: string
  reason: string
  status: InterviewFollowupStatus
  created_at: string
}

export interface InterviewScorecardRating {
  coverage: InterviewCriterionStatus
  criterion: string
  rating: number | null
}

export interface InterviewSentScorecard {
  ratings: InterviewScorecardRating[]
  recommendation: 'strong_yes' | 'yes' | 'no' | 'strong_no'
  notes: string
  sent_at: string
}

export interface InterviewPanelSeat {
  organization: string
  sent_scorecard: InterviewSentScorecard | null
}

/** A seat on an organisation's interview panel held on this device (`interview_panel_seats`). */
export interface HeldPanelSeat {
  /** The local interview session the seat is attached to; its lobby is `/panel/{session_id}`. */
  session_id: string
  organization: string
  title: string
  status: InterviewStatus
  created_at: string
  ended_at: string | null
  scorecard_sent_at: string | null
}

export interface InterviewBundle {
  session: InterviewSession
  participants: InterviewParticipant[]
  criteria: InterviewCriterion[]
  transcript: InterviewTranscriptSegment[]
  notes: InterviewNote[]
  followups: InterviewFollowup[]
  panel_seat?: InterviewPanelSeat | null
}

export interface CreateInterviewRequest {
  title: string
  objective?: string
  role_assessment_id?: string
  tutoring_session_id?: string
  duration_minutes: number
  retention_days: number
  record_audio: boolean
  record_video: boolean
  sentinel_enabled: boolean
  participants: Array<{
    display_name: string
    role: InterviewParticipantRole
    peer_id?: string
  }>
  /** A label, or a label with follow-ups authored for it. */
  criteria: Array<string | { label: string; follow_ups: string[] }>
}

/** A live signal on the candidate's answer that can suggest a follow-up. */
export type InterviewSignalConcern = 'relay_lag' | 'gaze_down' | 'second_voice'

export interface InterviewConsentRequest {
  consent_transcription: boolean
  consent_audio_recording: boolean
  consent_video_recording: boolean
  consent_sentinel: boolean
  consent_camera: boolean
  consent_voice: boolean
}

export interface AppendInterviewTranscriptRequest {
  session_id: string
  participant_id: string
  speaker_label: string
  text: string
  start_ms: number
  end_ms: number
  is_final: boolean
  confidence?: number
  source: InterviewTranscriptSource
}

// ---- Health ----

export interface HealthResponse {
  status: string
  version: string
  database: string
}

// ---- Classrooms ----

export interface Classroom {
  id: string
  name: string
  description: string | null
  icon_emoji: string | null
  /** The owner's short-form did:peer:4. */
  owner_did: string
  invite_code: string | null
  /** Shareable invite (`alexandria-classroom:…`), when this device can share the classroom. */
  invite?: string | null
  status: 'active' | 'archived'
  created_at: string
  updated_at: string
  member_count: number | null
  my_role: 'owner' | 'moderator' | 'member' | null
  /** The owner and moderators by name. */
  owner?: PersonRef | null
  moderators?: PersonRef[]
}

export interface ClassroomMember {
  classroom_id: string
  /** The member's short-form did:peer:4. */
  did: string
  role: 'owner' | 'moderator' | 'member'
  display_name: string | null
  /** Public `@username`, when the member shared one. */
  username?: string | null
  joined_at: string
}

export interface ClassroomChannel {
  id: string
  classroom_id: string
  name: string
  description: string | null
  channel_type: 'text' | 'announcement'
  position: number
  created_at: string
}

export interface ClassroomMessage {
  id: string
  channel_id: string
  classroom_id: string
  /** The sender's short-form did:peer:4. */
  sender_did: string
  sender_name: string | null
  content: string
  deleted: boolean
  edited_at: string | null
  sent_at: string
  received_at: string
}

export interface JoinRequest {
  id: string
  classroom_id: string
  /** The requester's short-form did:peer:4. */
  did: string
  display_name: string | null
  /** Public `@username`, when the requester shared one. */
  username?: string | null
  message: string | null
  status: 'pending' | 'approved' | 'denied'
  reviewed_by: string | null
  requested_at: string
  reviewed_at: string | null
}

/** This device's own request to join a classroom, until the owner admits it. */
export interface ClassroomJoin {
  classroom_id: string
  /** The classroom's name as the invite gave it. */
  name: string
  status: 'pending' | 'denied'
  requested_at: string
}

export interface ClassroomCall {
  id: string
  classroom_id: string
  channel_id: string | null
  title: string
  ticket: string | null
  started_by: string
  status: 'active' | 'ended'
  started_at: string
  ended_at: string | null
}

// Tauri event payloads
export interface ClassroomMessageEvent {
  classroom_id: string
  channel_id: string
  message: {
    id: string
    channel_id: string
    classroom_id: string
    sender_did: string
    sender_name: string | null
    content: string
    sent_at: string
  }
}

export interface ClassroomMetaEvent {
  classroom_id: string
  event_type:
    | 'JoinRequest'
    | 'MemberApproved'
    | 'MemberDenied'
    | 'MemberLeft'
    | 'MemberKicked'
    | 'RoleChanged'
    | 'CallStarted'
    | 'CallEnded'
    | 'ChannelCreated'
    | 'ChannelDeleted'
    /** This device's copy of the classroom was brought up to date. */
    | 'Synced'
    /** This device's person is no longer in the classroom. */
    | 'Removed'
  data: Record<string, unknown> | null
}

// ---------------------------------------------------------------------------
// Verifiable Credentials (VC-first migration, PRs 2–13)
//
// All field names mirror the Rust serde wire format (snake_case). The VC
// envelope itself uses snake_case keys too — the project's domain types
// don't apply `rename_all = "camelCase"`.
// ---------------------------------------------------------------------------

export type CredentialType =
  | 'FormalCredential'
  | 'AssessmentCredential'
  | 'AttestationCredential'
  | 'RoleCredential'
  | 'DerivedCredential'
  | 'SelfAssertion'

export type AcceptanceDecision = 'accept' | 'pending' | 'reject'

export type VerificationPendingReason =
  | 'issuer_key_missing'
  | 'issuer_key_unavailable'
  | 'status_list_missing'
  | 'status_list_unavailable'
  | 'suspension_list_missing'
  | 'suspension_list_unavailable'
  | 'supersession_state_unavailable'
  | 'integrity_anchor_unavailable'

/** Mirrors `domain::credential_anchor::AnchorStatus`. */
export type AnchorStatus = 'pending' | 'outcome_unknown' | 'submitted' | 'confirmed' | 'failed'

/**
 * Mirrors `domain::credential_anchor::CredentialAnchorState`: where a
 * credential's Cardano anchor stands. Credentials this node issued go through
 * the batch queue; a received one is `confirmed` once its imported receipt
 * verifies against the ledger.
 */
export interface CredentialAnchorState {
  credential_id: string
  status: AnchorStatus
  tx_hash: string | null
  attempts: number
  last_error: string | null
  /** The last error is one a wallet balance fixes (fee or collateral). */
  needs_funds: boolean
  enqueued_at: string
  confirmed_at: string | null
}

/**
 * Strongly-typed view over a `credentialSubject`'s skill properties.
 * The on-disk shape is W3C VC v2 — these fields live directly on the
 * subject (not nested under a `claim` discriminator). Use
 * `extractSkillClaim` to read one out of a `CredentialSubject`.
 */
export interface SkillClaim {
  skillId: string
  level: number
  score: number
  evidenceRefs: string[]
  rubricVersion?: string | null
  assessmentMethod?: string | null
}

export interface RoleClaim {
  role: string
  scope?: string | null
}

/**
 * Request-side IPC enum. The frontend submits this when issuing a
 * credential; the backend folds the inner fields into a
 * `CredentialSubject`. NOT the storage shape — see `CredentialSubject`.
 */
export type IssueClaimRequest =
  | ({ kind: 'skill' } & SkillClaim)
  | ({ kind: 'role' } & RoleClaim)
  | ({ kind: 'custom' } & Record<string, unknown>)

/**
 * `credentialSubject` per W3C VC v2 §4.4: an `id` plus open-ended
 * inline properties. Skill / role claims are read out via the
 * `extractSkillClaim` / `extractRoleClaim` helpers below.
 */
export interface CredentialSubject {
  id: string
  [property: string]: unknown
}

/** Read a SkillClaim out of a subject if one is present. */
export function extractSkillClaim(subject: CredentialSubject): SkillClaim | null {
  if (typeof subject.skillId !== 'string') return null
  return {
    skillId: subject.skillId,
    level: typeof subject.level === 'number' ? subject.level : 0,
    score: typeof subject.score === 'number' ? subject.score : 0,
    evidenceRefs: Array.isArray(subject.evidenceRefs)
      ? (subject.evidenceRefs as string[])
      : [],
    rubricVersion: typeof subject.rubricVersion === 'string' ? subject.rubricVersion : null,
    assessmentMethod:
      typeof subject.assessmentMethod === 'string' ? subject.assessmentMethod : null,
  }
}

/** Read a RoleClaim out of a subject if one is present. */
export function extractRoleClaim(subject: CredentialSubject): RoleClaim | null {
  if (typeof subject.role !== 'string') return null
  return {
    role: subject.role,
    scope: typeof subject.scope === 'string' ? subject.scope : null,
  }
}

export interface CredentialStatus {
  id: string
  type: string
  statusPurpose: string
  statusListIndex: string
  statusListCredential: string
}

export interface TermsOfUse {
  policyVersion: string
  usage: string
}

export interface Proof {
  '@context'?: string[]
  type: string
  cryptosuite: string
  created: string
  verificationMethod: string
  proofPurpose: string
  proofValue: string
}

/**
 * On-chain witness for auto-earned credentials. When present, the
 * credential was minted by a Cardano completion validator and the
 * tx hash can be resolved on Cardano to confirm the witness.
 */
export interface Witness {
  tx_hash: string
  validator_script_hash: string
  validator_name: string
}

// Sentinel assessment-integrity attestation embedded in a credential at
// issuance (§ Integrity→VC bridge). Part of the signed envelope.
export interface IntegrityAssertion {
  sessionId: string
  status: string
  integrityScore?: number | null
  criticalCount: number
  warningCount: number
  /** Achieved assurance. Alexandria issuers only produce 'local'; 'anchored' and 'high_assurance' are reserved. */
  assuranceLevel: string
  /** Terminal commitment root of the snapshot stream, if attested. */
  commitmentRoot?: string | null
  /** Anchor reference (DHT/chain) for the commitment root, if anchored. */
  anchorRef?: string | null
  generatedAt: string
  /** Locked trust profile; absent when the session never chose one. */
  trustProfile?: TrustProfile | null
  /** Verification rung, separate from the device axis (`assuranceLevel`). */
  verificationRung?: VerificationRung | null
  /** Digest of the coverage statement for this profile and rung. */
  coverageStatementDigest?: string | null
  /** Signal sets the profile ran: 'core', 'device_attestation', 'camera'. */
  signalsRun?: string[]
  /** Signals the profile ran that were lost or stopped counting. */
  signalsDegraded?: string[]
  /** Signals the profile does not include. */
  signalsNotRun?: string[]
  /**
   * Fraction of committed windows that carried camera checks, in [0,1]. Set
   * only when the profile includes the camera; absent from credentials issued
   * before the field existed.
   */
  cameraCoverage?: number | null
  /** Outcome of the follow-up probes, when any probe step ran. */
  probe?: IntegrityProbeSummary | null
  /**
   * Who held the answers. Absent from credentials issued before the field
   * existed, which read as 'device'. 'issuer' on a self-issued credential is
   * invalid.
   */
  answerCustody?: AnswerCustody | null
}

/** Mirrors `alexandria_verify::integrity::AnswerCustody`. */
export type AnswerCustody = 'device' | 'issuer'

/** Mirrors `alexandria_verify::custody::CustodyDefect`. */
export type CustodyDefect =
  | 'issuer_custody_self_issued'
  | 'issuer_custody_unproven'
  | 'hosted_attempt_self_issued'
  | 'hosted_attempt_invalid'
  | 'hosted_attempt_custody_mismatch'

/** The probe step of an integrity session, as a credential states it. */
export interface IntegrityProbeSummary {
  outcome: VerificationOutcome
  policies: ProbePolicy[]
  satisfied: number
  failed: number
  skipped: number
}

export interface VerifiableCredential {
  '@context': string[]
  /** W3C VC v2 §4.3 — optional. Locally-issued credentials always have one. */
  id?: string | null
  type: string[]
  /** The issuer's DID, or an issuer object whose `id` is the DID (VC 2.0). */
  issuer: CredentialIssuer
  /** Optional long-form `did:peer:4` document committing to the issuer's four keys. */
  issuerDidDocument?: string | null
  validFrom: string
  validUntil?: string | null
  credentialSubject: CredentialSubject
  /** One entry or several (VC 2.0); issued credentials carry a revocation and a suspension entry. */
  credentialStatus?: CredentialStatus | CredentialStatus[] | null
  termsOfUse?: TermsOfUse | null
  witness?: Witness | null
  integrity?: IntegrityAssertion | null
  /** VC 2.0 `relatedResource`; names the coverage statement when `integrity` does. */
  relatedResource?: RelatedResource[]
  /** VC 2.0 `evidence`: attestation, assessed-credential or hosted-attempt
   *  entries, read with guards (`utils/hostedEvidence`). */
  evidence?: unknown[]
  /** W3C Data Integrity proof set (`eddsa-jcs-2022` + `mldsa65-jcs-2024`). */
  proof: Proof[]
}

/**
 * Mirrors `alexandria_verify::vc::CredentialIssuer`. `name` and `domain` are
 * the issuer's own statement; `OrganisationBacking` says whether the domain
 * stands behind the key.
 */
export type CredentialIssuer =
  | string
  | { id: string; name?: string; domain?: string; [extra: string]: unknown }

/** The issuer's DID, whichever form the credential uses. */
export function issuerDid(issuer: CredentialIssuer): string {
  return typeof issuer === 'string' ? issuer : issuer.id
}

/** Mirrors `alexandria_verify::vc::RelatedResource`. */
export interface RelatedResource {
  id: string
  digestSRI?: string
  digestMultibase?: string
  mediaType?: string
}

// Issuance-time integrity gate (§ Integrity→VC bridge). Evaluated
// against the bound session; on violation, issuance is refused.
export interface IssuancePolicy {
  min_integrity?: number | null
  max_critical?: number | null
  max_warning?: number | null
  require_clean?: boolean
  required_assurance_level?: VerifiedAssuranceLevel | null
  /**
   * Probe policy for attempts made for this role; overrides the assessment's
   * unless 'none'. At issuance anything but 'none' requires the probe step to
   * have run under it with no failed probe.
   */
  probe_policy?: ProbePolicy | null
  /**
   * The saved model connection that writes follow-ups under the 'llm' probe
   * policy. Without one a generated follow-up is skipped.
   */
  probe_connection_id?: string | null
  /**
   * Minimum trust profile, judged at attempt start and again at issuance. The
   * camera profiles carry their own camera coverage minimum.
   */
  min_trust_profile?: TrustProfile | null
  /** Minimum verification rung, judged at issuance. */
  min_verification_rung?: VerificationRung | null
  /** Required answer custody: 'issuer' is met only by 'issuer'; 'device' accepts either. */
  required_answer_custody?: AnswerCustody | null
  /**
   * The lowest score, a fraction from 0 to 1, that earns the credential.
   * Unset means the default, 0.7.
   */
  pass_mark?: number | null
}

export interface IssueCredentialRequest {
  credential_type: CredentialType
  subject: string
  claim: IssueClaimRequest
  evidence_refs: string[]
  expiration_date?: string | null
  /** §11.4 supersession: id of the prior credential this replaces. */
  supersedes?: string | null
  /** § Integrity→VC bridge: bind issuance to a Sentinel session. */
  integrity_session_id?: string | null
  /** Optional issuance gate; requires integrity_session_id. */
  integrity_policy?: IssuancePolicy | null
}

// --- Enterprise sponsors + role/JD assessments (productization P2) -------

export interface Organization {
  id: string
  name: string
  owner_address: string
  did?: string | null
  created_at: string
}

export interface RoleAssessment {
  id: string
  org_id: string
  role_title: string
  job_description?: string | null
  course_id?: string | null
  skill_ids: string[]
  issuance_policy?: IssuancePolicy | null
  required_assurance_level?: VerifiedAssuranceLevel | null
  status: string
  created_at: string
  updated_at: string
}

/** One learner attempt made for a role (sponsor issuance picker). */
export interface RoleAttemptSummary {
  attempt_id: string
  subject_did: string
  skill_id: string
  integrity_session_id?: string | null
  score?: number | null
  passed?: boolean | null
  credential_id?: string | null
  started_at: string
  graded_at?: string | null
  ended_at?: string | null
  end_reason?: string | null
}

/** One signal a reviewed session raised (`sentinel::surface::ReviewSignal`). */
export interface ReviewSignal {
  signal: string
  channel: string
  /** Committed windows it fired in. */
  windows: number
  /** No measured ratio: it added nothing to the posterior. */
  advisory: boolean
  /** The rates it was certified at, when admitted to the profile. */
  certified: CertifiedSignal | null
}

/** A finished session rescored for a sponsor's review queue. */
export interface SessionReview {
  session_id: string
  status: IntegritySessionStatus
  trust_profile: TrustProfile | null
  rung: VerificationRung
  /** Summed log-likelihood ratio: posterior log-odds over the prior. */
  posterior_llr: number
  threshold: number | null
  manifest_version: string
  signals: ReviewSignal[]
}

/** A role attempt's session in `list_role_session_reviews`, most suspicious first. */
export interface RoleSessionReview {
  attempt_id: string
  subject_did: string
  integrity_session_id: string
  score: number | null
  passed: boolean | null
  review: SessionReview
}

export interface CreateRoleAssessmentRequest {
  org_id: string
  role_title: string
  job_description?: string | null
  course_id?: string | null
  skill_ids?: string[]
  issuance_policy?: IssuancePolicy | null
  required_assurance_level?: VerifiedAssuranceLevel | null
}

export interface VerificationResult {
  credentialId: string
  validSignature: boolean
  /** Required cryptosuites absent from the credential's proof set; omitted while empty. */
  missingRequiredSuites?: string[]
  issuerResolved: boolean
  revoked: boolean
  statusValid: boolean
  expired: boolean
  subjectBound: boolean
  integrityAnchored: boolean
  /** §11.3: temporary invalidation window currently active. */
  suspended: boolean
  /** §11.4: a newer credential supersedes this one. */
  superseded: boolean
  /** A `relatedResource` names a coverage statement other than the assertion's; omitted while false. */
  coverageStatementMismatch?: boolean
  /** What is wrong with the credential's answer custody; any one rejects. Omitted while empty. */
  custodyDefects?: CustodyDefect[]
  verificationTime: string
  /** Earliest `validFrom` among the signed status lists read; omitted when none was read. */
  statusValidFrom?: string
  pendingReasons: VerificationPendingReason[]
  /** What the credential's device attestation evidence proved. */
  attestation: AttestationOutcome
  /**
   * `device_attested` only for verified credential-bound evidence from the
   * attempt's own device; `companion_attested` when a paired phone produced it.
   */
  verifiedAssuranceLevel: VerifiedAssuranceLevel
  acceptanceDecision: AcceptanceDecision
}

/** Mirrors `alexandria_verify::attestation::Platform`. */
export type AttestationPlatform = 'ios' | 'android'

/** Mirrors `alexandria_verify::attestation::InvalidReason`. */
export type AttestationInvalidReason =
  | 'malformed_evidence'
  | 'duplicate_evidence'
  | 'missing_integrity_assertion'
  | 'untrusted_chain'
  | 'wrong_nonce'
  | 'wrong_app_id'
  | 'key_mismatch'
  | 'counter'
  | 'environment_not_accepted'
  | 'invalid_signature'
  | 'device_integrity'
  | 'binding_mismatch'
  | 'companion_mismatch'

/** Mirrors `alexandria_verify::attestation::AttestationOutcome`. */
export type AttestationOutcome =
  | { outcome: 'not_supplied' }
  | {
      outcome: 'verified_credential_bound'
      platform: AttestationPlatform
      /** A paired phone produced the evidence for a desktop session; omitted while false. */
      companion?: boolean
    }
  | {
      outcome: 'verified_session_bound'
      platform: AttestationPlatform
      /** A paired phone produced the evidence for a desktop session; omitted while false. */
      companion?: boolean
    }
  | { outcome: 'unverifiable'; platform: AttestationPlatform }
  | { outcome: 'invalid'; reason: AttestationInvalidReason }

/** Mirrors `alexandria_verify::attestation::VerifiedAssuranceLevel`. */
export type VerifiedAssuranceLevel = 'local' | 'companion_attested' | 'device_attested'

/** Mirrors `alexandria_verify::trust::TrustInvalidReason`. */
export type TrustInvalidReason =
  | 'inconsistent_verification_result'
  | 'issuer_unresolved'
  | 'invalid_signature'
  | 'missing_required_suite'
  | 'subject_not_bound'
  | 'invalid_status_reference'
  | 'revoked'
  | 'expired'
  | 'suspended'
  | 'superseded'
  | 'integrity_anchor_missing'
  | 'type_not_allowed'
  | 'invalid_attestation'
  | 'issuer_custody_self_issued'
  | 'issuer_custody_unproven'
  | 'hosted_attempt_self_issued'
  | 'hosted_attempt_invalid'
  | 'hosted_attempt_custody_mismatch'

/** Mirrors `alexandria_verify::trust::EndorsementMismatch`. */
export type EndorsementMismatch =
  | 'wrong_network'
  | 'subject_mismatch'
  | 'not_skill_claim'
  | 'course_document_not_claimed'
  | 'completion_root_not_claimed'

/** Mirrors `alexandria_verify::org::OrganisationBacking`. */
export type OrganisationBacking =
  | { outcome: 'verified'; name: string; domain: string }
  | { outcome: 'key_not_listed' }
  | { outcome: 'wrong_domain' }
  | { outcome: 'invalid_descriptor' }
  | { outcome: 'descriptor_not_supplied' }

/** Mirrors `alexandria_verify::trust::EndorsementOutcome`. */
export type EndorsementOutcome =
  | { outcome: 'not_supplied' }
  | { outcome: 'not_applicable'; reason: EndorsementMismatch }
  | { outcome: 'invalid_evidence' }
  | { outcome: 'threshold_unmet'; required_attestors: number; valid_attestors: number }

/** What one status-list publication pass did (`publish_status_lists`). */
export interface StatusPublishReport {
  /** List ids the host now serves at their current version. */
  published: string[]
  /** One line per list that could not be pushed; it stays pending. */
  errors: string[]
}

/**
 * Mirrors `alexandria_verify::trust::CredentialTrust`. A trust state describes
 * provenance only; it never grants a privilege by itself.
 */
export type CredentialTrust =
  | { state: 'invalid'; reasons: TrustInvalidReason[] }
  | { state: 'pending'; reasons: VerificationPendingReason[] }
  | { state: 'verified_self_claim'; endorsement: EndorsementOutcome; attestation: AttestationOutcome }
  | {
    state: 'verified_issuer_signed'
    issuer: string
    attestation: AttestationOutcome
    /** Present when the issuer names a domain or a descriptor was supplied. */
    organisation?: OrganisationBacking
  }
  | {
    state: 'verified_course_endorsement'
    course_id: string
    course_document_cid: string
    course_document_version: number
    attestors: string[]
    attestation: AttestationOutcome
  }

/**
 * Mirrors `domain::credential_trust::Provenance`: exactly one of the three
 * things a reader can rely on for a verified credential, strongest first.
 */
export type Provenance =
  | { kind: 'organisation'; name: string; domain: string }
  | { kind: 'device_attested'; platform: AttestationPlatform }
  /**
   * `attestation` says what the credential's evidence, if any, did prove; a
   * paired phone's evidence verifies credential-bound with `companion` set.
   */
  | { kind: 'self_reported'; attestation: AttestationOutcome }

/** Mirrors `domain::credential_trust::SuspensionState`, read from the suspension list. */
export type SuspensionState =
  | { state: 'not_suspended' }
  | { state: 'suspended' }
  | { state: 'unknown'; reason: VerificationPendingReason }
  | { state: 'no_list' }

/**
 * Mirrors `domain::credential_trust::CredentialTrustView`, what
 * `get_credential_trust` returns: what a credential view states about trust.
 */
export interface CredentialTrustView {
  /** Classification under the default policy, which rejects a suspended credential. */
  trust: CredentialTrust
  /** Judged with suspension set aside; `null` while invalid for another reason or pending. */
  provenance: Provenance | null
  /** Who signed the credential, when that is not its subject. */
  issuer: string | null
  /** Organisation backing of the issuer key, when it was judged. */
  organisation: OrganisationBacking | null
  suspension: SuspensionState
  /** The coverage statement the integrity assertion names, when this build resolves it. */
  coverage_statement: CoverageStatement | null
}

// --- Survivability bundle (§20.4) ----------------------------------------

export interface CredentialBundle {
  /** `alexandria-credential-bundle/2.0` as written; `/1.0` still opens. */
  format_version: string
  /** Long-form `did:peer:4` documents for issuers referenced in this bundle. */
  did_documents?: string[]
  credentials: VerifiableCredential[]
  /** The issuer's signed list document for each status list the credentials name and the exporter holds. */
  status_list_credentials: VerifiableCredential[]
  /** Anchor receipts for the credentials, where the exporter holds one. */
  anchor_receipts?: AnchorReceipt[]
  /** The coverage statements the credentials' integrity assertions name. */
  coverage_statements?: CoverageStatement[]
}

// --- Sharing one credential (§14.20.5) ------------------------------------

/** Mirrors `domain::credential_share::LinkWithheld`: why a share offers the file and no link. */
export type LinkWithheld =
  | { reason: 'no_verify_page' }
  | { reason: 'too_long'; length: number; limit: number }

/** Mirrors `domain::credential_share::SharePreview`: the share file verified as a checker would. */
export interface SharePreview {
  /** The verdict, pending reasons and status date (`statusValidFrom`). */
  result: VerificationResult
  /** Who stands behind the credential, read from the same share file. */
  trust: CredentialTrustView
  /** Pending because the device does not yet hold the issuer's signed status. */
  issuer_status_missing: boolean
}

/** Mirrors `domain::credential_share::CredentialShare`, what `share_credential` returns. */
export interface CredentialShare {
  /** A credential bundle holding the one credential, JCS-canonical. */
  share_file: string
  /** The verify page's address, `#`, then the encoded share file; `null` when withheld. */
  link: string | null
  link_withheld: LinkWithheld | null
  preview: SharePreview
}

/** Anchor ledger / timestamping backend kind (verification library `AnchorKind`). */
export type AnchorKind = 'cardano' | 'opentimestamps'

/** Common Merkle inclusion fields shared by every anchor receipt. */
export interface AnchorReceiptBase {
  v: number
  /** The leaf's position in the batch, from 0. */
  leaf_index: number
  leaf_count: number
  /** RFC 9162 audit path, leaf to root, lower-case hex. */
  path: string[]
  /** The batch root, lower-case hex. */
  root: string
  issuer_did: string
}

/** Cardano anchor receipt carrying signed transaction CBOR for offline verification. */
export interface CardanoAnchorReceipt extends AnchorReceiptBase {
  kind: 'cardano'
  network: string
  tx_hash: string
  signed_tx_cbor: string
  anchored_at?: string
  block_height?: number
  slot?: number
}

/** OpenTimestamps v1 anchor receipt carrying a hash-only `.ots` proof. */
export interface OpenTimestampsAnchorReceipt extends AnchorReceiptBase {
  kind: 'opentimestamps'
  network: string
  ots_proof: string
  bitcoin_block_height?: number
  anchored_at?: string
}

/** Proof that a credential is a leaf of an anchored batch (verification library `AnchorReceipt`). */
export type AnchorReceipt = CardanoAnchorReceipt | OpenTimestampsAnchorReceipt

// --- Selective-disclosure presentations (§18) ----------------------------

export interface CreatePresentationRequest {
  credential_ids: string[]
  /** Dot-separated field paths to reveal, e.g. `["credentialSubject.level"]`. */
  reveal: string[]
  audience: string
  nonce: string
}

export interface PresentationProof extends Proof {
  challenge?: string
  domain?: string
  expires?: string
}

/** A W3C Verifiable Presentation signed by its holder. */
export interface VerifiablePresentation {
  '@context': string[]
  id?: string
  type: string[]
  holder: string
  verifiableCredential?: unknown[]
  proof: PresentationProof
  [extra: string]: unknown
}

/** The selective-disclosure presentation the app builds. */
export type PresentationEnvelope = VerifiablePresentation

export type PresentationVerification =
  | 'accepted'
  | 'bad_signature'
  | 'audience_mismatch'
  | 'replayed'
  | 'malformed'
  | 'expired'

// --- Credential disclosure history & delivery checks ---------------------

/** Confirmed delivery channels recorded only after the action succeeds. */
export type ConfirmedDisclosureKind =
  | 'share_link_copied'
  | 'share_file_exported'
  | 'share_sheet_handoff'
  | 'selective_presentation_copied'

/** Legacy kinds written at preparation time before delivery tracking existed. */
export type LegacyDisclosureKind =
  | 'share_file'
  | 'share_link'
  | 'selective_presentation'

/** Mirrors `credentials::disclosure::DisclosureKind`. */
export type DisclosureKind = ConfirmedDisclosureKind | LegacyDisclosureKind

/** Mirrors `credentials::disclosure::DisclosureHistoryEntry`. */
export interface DisclosureHistoryEntry {
  id: string
  credential_id: string
  kind: DisclosureKind
  audience: string | null
  revealed_fields: string[]
  shared_at: string
}

/** Mirrors `credentials::disclosure::CheckDisclosureRequest`. */
export interface CheckCredentialDisclosureRequest {
  credential_ids: string[]
  kind: ConfirmedDisclosureKind
  includes_link?: boolean
}

/** Mirrors `credentials::disclosure::RecordDisclosureRequest`. */
export interface RecordCredentialDisclosureRequest {
  credential_ids: string[]
  kind: ConfirmedDisclosureKind
  audience?: string | null
  revealed_fields?: string[]
}

// --- PinBoard (§12 + §20.4) ----------------------------------------------

export interface PinboardCommitment {
  id: string
  pinner_did: string
  pinner_did_document?: string | null
  subject_did: string
  scope: string[]
  commitment_since: string
  revoked_at: string | null
  signature: string
  public_key: string
}

export interface QuotaBreakdown {
  subject_authored_bytes: number
  pinboard_bytes: number
  cache_bytes: number
  enrollment_bytes: number
  total_quota_bytes: number
}

// --- Aggregation / derived state (§14, §16) -------------------------------

export interface DerivedSkillState {
  subject: string
  skill_id: string
  raw_score: number
  confidence: number
  trust_score: number
  level: number
  evidence_mass: number
  unique_issuer_clusters: number
  active_evidence_count: number
  calculation_version: string
  sources: string[]
  computed_at: string
}

// =====================================================
// Community plugin system — Phase 1
// See docs/plugins.md
// =====================================================

/** Capabilities a plugin can declare. Only these are recognized at the
 *  protocol level in v1; adding more requires a host release. */
export type PluginCapability =
  | 'microphone'
  | 'camera'
  | 'midi'
  | 'fullscreen'
  | 'clipboard'
  | 'storage'
  | 'ml_inference'
  | 'instructor_review'

export type PluginKind = 'interactive' | 'graded'

export type PluginPermissionScope = 'once' | 'session' | 'always'

/** Parsed plugin manifest. Shape matches the Rust `PluginManifest`. */
export interface PluginManifest {
  id: string
  version: string
  api_version: string
  host_min_version: string
  name: string
  description: string | null
  author_did: string
  author_did_document?: string | null
  kinds: PluginKind[]
  authoring?: boolean
  capabilities: PluginCapability[]
  grader: PluginGraderRef | null
  content_schema_cid: string | null
  submission_schema_cid: string | null
  subject_tags: string[]
  platforms: string[]
  /** Where store review finds the runs backing the platform claims. */
  test_record?: string | null
  icon_path: string | null
  entry: string
  /** Optional external URL where users can donate to the plugin author.
   *  Surfaced as a button in the Settings → Plugins page. */
  donate_url: string | null
  /** Plugin ids this plugin depends on (`did:peer:4<hash>#<slug>`). Installing
   *  this plugin auto-installs them; uninstalling a still-depended-on plugin
   *  is refused. */
  dependencies: string[]
  /** Author-declared settings rendered on the plugin's settings page
   *  (`/settings/plugins/:cid`). Empty when the plugin declares none. */
  settings: PluginSettingSpec[]
}

/** Setting types this host renders. `speech_packs` is a host widget that
 *  stores no value. Any other `type` string is from a newer host: it parses
 *  but is skipped. */
export type PluginSettingType = 'toggle' | 'select' | 'number' | 'text' | 'speech_packs'

/** One choice of a `select` setting. */
export interface PluginSettingOption {
  value: string
  label: string
}

/** One entry of a manifest's `settings` array. Labels and descriptions come
 *  from the plugin author and render as plain text. Mirrors the Rust
 *  `PluginSettingSpec`. */
export interface PluginSettingSpec {
  key: string
  type: string
  label: string
  description: string | null
  default: unknown
  options: PluginSettingOption[]
  min: number | null
  max: number | null
  step: number | null
  max_length: number | null
  keywords: string[]
}

/** Current values of a plugin's value-bearing settings, defaults filled in.
 *  The same map reaches the plugin as `init.settings`. */
export type PluginSettingValues = Record<string, unknown>

/** One setting in the global Settings search index. */
export interface PluginSettingsIndexSetting {
  key: string
  label: string
  description: string | null
  keywords: string[]
}

/** One installed plugin in the global Settings search index
 *  (`plugin_settings_index`). */
export interface PluginSettingsIndexEntry {
  plugin_cid: string
  name: string
  description: string | null
  icon_path: string | null
  subject_tags: string[]
  enabled: boolean
  settings: PluginSettingsIndexSetting[]
}

/** Phase-2 grader reference. Ignored in Phase 1 even if present. */
export interface PluginGraderRef {
  cid: string
  blake3: string
  entrypoint: string
}

/** A built-in plugin this device can use but has not stored yet. */
export interface AvailablePlugin {
  /** Manifest id; a lesson stores it with `version` as its minimum. */
  plugin_id: string
  name: string
  version: string
  /** Bytes the plugin takes up once installed. */
  size_bytes: number
}

/** A plugin installed on this node. */
export interface InstalledPlugin {
  /** BLAKE3 of this exact version's manifest: its directory and asset URL. */
  plugin_cid: string
  /** Manifest id shared by every version of the plugin. */
  plugin_id: string
  name: string
  version: string
  author_did: string
  install_path: string
  source: 'local_file' | 'p2p' | 'builtin'
  manifest_json: string
  installed_at: string
  /** Disabled plugins remain installed but the player refuses to mount them. */
  enabled: boolean
}

export type IrlCompletionRule = 'submission' | 'released_passing'

export interface IrlRubricLevel {
  id: string
  label: string
  description: string
  /** Fraction in 0.0..=1.0 (e.g. 0.0, 0.5, 0.8, 1.0). */
  score: number
}

export interface IrlRubricCriterion {
  id: string
  title: string
  description: string
  /** Positive weight; normalized across criteria. */
  weight: number
  levels: IrlRubricLevel[]
}

export interface IrlReviewConfig {
  format_version: number
  prompt: string
  /** Comma-separated MIME/extensions (e.g. "image/*,application/pdf,.png"). */
  accept: string
  max_file_bytes: number
  max_files: number
  rubric: IrlRubricCriterion[]
  completion_rule: IrlCompletionRule
  /** Score threshold (0.0..=1.0) for `released_passing`; defaults to 0.6. */
  pass_score: number
  due_at: string | null
  cutoff_at: string | null
  max_attempts: number | null
  default_skills: string[]
}

export type PluginEvaluatorKind = 'human' | 'automatic' | 'mixed' | 'practice'

export interface PluginCapabilitySummary {
  plugin_id: string
  expected_evidence: string
  evaluator_kind: PluginEvaluatorKind
  platforms: string[]
  mobile_compatibility_declared: boolean
  credential_eligible: boolean
}

export interface PreviewReceipt {
  element_id: string
  config_hash: string
  learner_previewed_at: string | null
  reviewer_previewed_at: string | null
  verified: boolean
}

// ---- Guardian links (parental oversight & per-recipient family access) ----

export type GuardianLinkStatus = 'pending' | 'active' | 'paused' | 'revoked'

export interface GuardianLinkInfo {
  id: string
  /** 'ward' (this profile is the child) | 'guardian' (this profile oversees). */
  side: 'ward' | 'guardian'
  peer_did: string
  peer_display_name: string | null
  status: GuardianLinkStatus
  child_birthdate: string | null
  created_at: string
  last_sync_at: string | null
  linked_from: string | null
  paused_at: string | null
  resume_from: string | null
  link_label: string
  /** When the other device on this link was last heard from here. */
  peer_seen_at: string | null
}

/** Whose turn it is while a guardian link is being made. */
export type GuardianActivationStep = 'code' | 'reaching' | 'confirm' | 'finishing' | 'linked' | 'away'

/** When the other linking device was last heard from: within ~15 s, earlier, or never. */
export type GuardianActivationPresence = 'open' | 'seen' | 'never'

/** One guardian link being made, as the activation tracker shows it (`guardian_activation_list`). */
export interface GuardianActivation {
  /** The link id on the adult's side; the invite's hash on the learner's. */
  id: string
  side: 'child' | 'guardian'
  step: GuardianActivationStep
  /** The other person's display name or `@username`; never a DID. */
  other_name: string | null
  presence: GuardianActivationPresence
  other_seen_at: string | null
  /** The adult device's next try, while it tries every few seconds. */
  next_retry_at: string | null
  /** Three picture keys both screens show for this link. */
  pictures: string[]
  /** The learner's code and when it stops working. */
  code: string | null
  expires_at: string | null
  /** The adult's offer the learner answers. */
  offer_id: string | null
  /** The learner said yes, as far as this device knows. */
  answered: boolean
}

export interface PauseNoticePreview {
  link_id: string
  recipient_name: string
  notice_text: string
  effective_at: string
  already_delivered_count: number
  pending_discard_count: number
  reason_stays_private: boolean
}

export type AssessmentDisclosureScope =
  | 'none'
  | 'outcome_only'
  | 'outcome_and_feedback'
  | 'outcome_and_evidence'

export interface AssessmentDisclosureInput {
  share_breakdown?: boolean
  link_id: string
  disclosure_scope: AssessmentDisclosureScope
  preview_summary?: string
}

export interface AssessmentDisclosurePreview {
  share_breakdown?: boolean
  link_id: string
  recipient_name: string
  link_status: GuardianLinkStatus
  disclosure_scope: AssessmentDisclosureScope
  will_share: boolean
  example_summary: string
  locked: boolean
}

export interface AssessmentDisclosureRecord {
  id: string
  attempt_id: string
  link_id: string
  disclosure_scope: AssessmentDisclosureScope
  is_practice: boolean
  preview_summary: string
  locked_at: string
}

export type OneTimeShareItemKind =
  | 'drawing'
  | 'note'
  | 'attempt'
  | 'work_sample'
  | 'activity_response'

export type ShareHelpStyle =
  | 'let_me_try_first'
  | 'work_it_out_with_me'
  | 'just_showing'

export interface OneTimeShareInput {
  recipient_link_ids: string[]
  item_kind: OneTimeShareItemKind
  source_id?: string | null
  title: string
  summary: string
  learner_words?: string | null
  help_style?: ShareHelpStyle | null
  attachment_cid?: string | null
}

export interface ShareRecipientSummary {
  link_id: string
  display_name: string
  status: GuardianLinkStatus
}

export interface OneTimeSharePreview {
  recipients: ShareRecipientSummary[]
  excluded_recipients: ShareRecipientSummary[]
  item_kind: OneTimeShareItemKind
  title: string
  summary: string
  learner_words: string | null
  help_style: ShareHelpStyle | null
  attachment_cid: string | null
}

export interface GuardianShareRecord {
  id: string
  share_group_id: string
  link_id: string
  item_kind: OneTimeShareItemKind
  source_id: string | null
  title: string
  summary: string
  learner_words: string | null
  help_style: ShareHelpStyle | null
  attachment_cid: string | null
  delivery_status: 'waiting_for_connection' | 'delivered' | 'seen' | 'recipient_unavailable' | 'discarded'
  created_at: string
  delivered_at: string | null
  seen_at: string | null
}

export interface GuardianActivityItemRecord {
  id: string
  link_id: string
  idempotency_key: string
  item_kind: string
  source_entity_id: string
  title: string
  summary: string
  evidence_level:
    | 'summary'
    | 'score_only'
    | 'feedback'
    | 'evidence'
    | 'shared_item'
    | 'notice'
    | 'help_request'
  data: Record<string, unknown>
  occurred_at: string
  received_at: string
  seen_at: string | null
}

export interface GuardianOutboxRecord {
  id: string
  link_id: string
  idempotency_key: string
  item_kind: string
  source_entity_id: string | null
  status: 'queued' | 'held' | 'delivered' | 'discarded'
  auth_state: 'authorized' | 'uncertain' | 'revoked' | 'paused'
  attempts: number
  last_error: string | null
  created_at: string
  updated_at: string
  delivered_at: string | null
}

// ---- Instructor dashboard ----

export interface CourseOverview {
  course_id: string
  title: string
  kind: string
  status: string
  enrollment_count: number
  completed_count: number
  avg_score: number | null
  last_activity: string | null
  pending_reviews: number
}

export interface CourseLearner {
  learner_did: string | null
  enrollment_id: string
  display_name: string | null
  enrolled_at: string
  enrollment_status: string
  completed_elements: number
  total_elements: number
  avg_score: number | null
  time_spent_seconds: number
  last_activity: string | null
}

export type ReviewReason = 'conflict' | 'recommended' | 'escalated'

export interface InboxItem {
  review_reason?: ReviewReason | null
  delivery?: IrlStaffReview['delivery']
  reviewer_did?: string | null
  course_id?: string | null
  review_course_id?: string | null
  kind: 'irl_submission' | 'join_request'
  id: string
  title: string
  subtitle: string | null
  created_at: string
  target_id: string
}

export interface ReviewQueueItem {
  review_reason?: ReviewReason | null
  reviewer_did?: string | null
  course_id?: string | null
  review_type: string
  review_course_id?: string | null
  id: string
  activity_title: string
  created_at: string
}

/** One row in the IRL Review submission inbox. */
export interface IrlSubmission {
  course_id?: string | null
  frozen_prompt?: string | null
  plugin_version?: string | null
  id: string
  /** The reviewing plugin's manifest id. */
  plugin_id: string
  element_id: string | null
  enrollment_id: string | null
  learner_did: string
  /** Opaque plugin-defined payload (e.g. `{ files: [...], comment: string }`). */
  submission_json: string
  /** JSON array of skill tags the learner self-declared. */
  skills_json: string
  status: 'pending' | 'reviewed' | 'rejected'
  reviewer_did: string | null
  score: number | null
  feedback: string | null
  /** JSON object mapping skill tag → 0..=1 rating. */
  skill_ratings_json: string | null
  created_at: string
  reviewed_at: string | null
}

/** A persisted capability grant record. */
export interface PluginPermissionRecord {
  /** Grants follow the plugin's manifest id across versions. */
  plugin_id: string
  capability: PluginCapability
  scope: PluginPermissionScope
  granted_at: string
  granted_until: string | null
}

// ---- Plugin discovery ----

/** A row in the local plugin discovery cache. */
export interface PluginCatalogEntry {
  plugin_cid: string
  name: string
  version: string
  author_did: string
  description: string | null
  api_version: string
  kinds: PluginKind[]
  capabilities: PluginCapability[]
  subject_tags: string[]
  platforms: string[]
  has_grader: boolean
  grader_cid: string | null
  /** `'gossip'` | `'builtin'` | `'local'` */
  source: string
  announced_at: string
  last_seen_at: string
  /** The author is a first-party publisher (network profile trust roots). */
  first_party: boolean
  /** Manifest id (`did:peer:4<hash>#<slug>`) for a built-in in this build; null otherwise. */
  plugin_id: string | null
}


// ---- Skill graph (public) + learning path ----
// Mirrors src-tauri/src/p2p/graph_fetch.rs + commands/graph.rs.

export interface PublicGraphNode {
  id: string
  name: string
  bloom_level: string
  subject_name: string | null
  /** Whether the owner exposes this earned skill publicly. */
  public: boolean
  /** Whether the owner has opted to teach this skill (highlight). */
  teaching: boolean
}

export interface PublicGraphEdge {
  skill_id: string
  prerequisite_id: string
}

export interface PublicSkillGraph {
  subject_did: string
  nodes: PublicGraphNode[]
  edges: PublicGraphEdge[]
}

/** Per-skill preference stored in the `instructor.graph_prefs` setting. */
export interface GraphNodePref {
  public: boolean
  teaching: boolean
}

export interface CourseRec {
  id: string
  title: string
}

export type LearningStepStatus = 'earned' | 'available' | 'locked'

export interface LearningPathStep {
  skill_id: string
  name: string
  bloom_level: string
  subject_name: string | null
  status: LearningStepStatus
  is_goal: boolean
  prerequisite_ids: string[]
  course_recs: CourseRec[]
}

export interface LearningPath {
  goal_skill_ids: string[]
  steps: LearningPathStep[]
  total: number
  earned_count: number
}

/** Registry claim for a username (subset the UI cares about). */
export interface UsernameClaim {
  username: string
  did: string
  claimed_at: number
  receipts?: { relay_peer_id: string; received_at: number }[] | null
  receipt?: { relay_peer_id: string; received_at: number } | null
  anchor?: { tx_hash: string; slot: number } | null
}

export interface GoalBadgeChoice {
  family: 'shield' | 'pennant' | 'star'
  seed: string
}

/** A skill graph the learner is working toward. Stored as a JSON array
 *  in the `learner.targets` synced setting. */
export interface Goal {
  id: string
  label: string
  badge?: GoalBadgeChoice
  /** DID of the instructor whose graph this goal came from, if any. */
  source_did?: string | null
  goal_skill_ids: string[]
  created_at: string
  /** How this goal was set: a curated template, parsed JD, learning objective or an opening. */
  kind?: 'exam' | 'curriculum' | 'job_role' | 'jd' | 'learning_goal' | 'opportunity'
  /** Template slug (e.g. 'cbse.grade10', 'engineering_manager') when kind is a template;
   *  Cloud origin + listing id (`<origin>/<listing>`) for an opening. */
  source_key?: string
  /** The JD link for a job description; the `opportunity` link for an opening. */
  source_url?: string
  resolution_provenance?: 'template' | 'jd_parsed' | 'goal_parsed' | 'opportunity'
  /** Skill-graph version the target ids were authored against. */
  taxonomy_version?: string
  /** When the opening behind an `opportunity` goal closed. The goal stays. */
  closed_at?: string
}

/** A curated goal → skill map (exam / curriculum / job role). */
export interface GoalTemplate {
  id: string
  kind: 'exam' | 'curriculum' | 'job_role'
  key: string
  label: string
  board?: string
  grade?: string
  skill_ids: string[]
  taxonomy_version?: string
  ratified: boolean
}

/** One extracted candidate skill from a parsed job description. */
export interface SkillSuggestion {
  skill_id: string
  name: string
  score: number
  matched: string
}

/** Result of resolving a goal input to target skills. */
export interface GoalResolution {
  label: string
  goal_skill_ids: string[]
  suggestions: SkillSuggestion[]
  taxonomy_version?: string
  resolution_provenance: 'template' | 'jd_parsed' | 'goal_parsed' | 'opportunity'
}

/** A question as served during an assessment — options shuffled, no answer key. */
export interface ServedQuestion {
  id: string
  prompt: string
  options: string[]
  /** More than one option may be correct; otherwise exactly one must be chosen. */
  multiple: boolean
  /** Bank difficulty, 1 to 5; with the item's length it sets the reading floor. */
  difficulty: number
}

export interface StartedAttempt {
  private_retry?: boolean
  audience_locked?: boolean
  attempt_id: string
  skill_id: string
  pass_threshold: number
  questions: ServedQuestion[]
  draft_answers: SubmittedAnswer[]
  /** The sponsor role the attempt is for, when the learner chose one. */
  role?: AttemptRoleTarget | null
  /** The role's minimum trust profile judged before the first item. */
  policy_floor: PolicyFloor
}

/** A published sponsor role a learner can assess a skill for. */
export interface AttemptRoleTarget {
  role_assessment_id: string
  role_title: string
  org_name: string
  /** The role's minimum trust profile runs the camera. */
  camera_required: boolean
  /** The role's follow-ups are written by its model connection ('llm'); the
   *  learner is asked before the attempt whether their answers may leave the
   *  device for that. */
  generated_probes: boolean
  /** The role requires `device_attested`: it is taken on a phone that attests
   *  itself, and a desktop refuses to start it (`verified_device_required`). */
  verified_device_required: boolean
}

/** One submitted answer: the served option positions the learner selected. */
export interface SubmittedAnswer {
  question_id: string
  selected: number[]
}

export interface GradeResult {
  score: number
  passed: boolean
  credential_id: string | null
  /** What attestation evidence the credential issued by this grading
   *  carries. Absent when nothing was issued. */
  attestation_evidence?: AttestationEvidenceBinding
}

/** Device attestation evidence in an issued credential: none, bound to this
 *  credential, or only the session's evidence (and why it could not be
 *  bound). */
export type AttestationEvidenceBinding =
  | { binding: 'none' }
  | { binding: 'credential' }
  | { binding: 'session'; reason: string }

/** Where an attempt's follow-up probes come from (assessment or role policy). */
export type ProbePolicy = 'none' | 'reseed' | 'authored' | 'plugin' | 'llm'

/** A probe as served after submission: the public half only. For a choice
 *  item `content` carries `prompt`, `options` (this probe's own order) and
 *  `kind`; `probe: 'complement'` asks for every option that is not correct. */
export interface ServedProbe {
  id: string
  item_kind: 'mcq' | 'plugin'
  content: Record<string, unknown>
  time_box_ms: number
  /** Time left once rendered; null before the first render. */
  remaining_ms: number | null
}

export interface ProbeAnswerReceipt {
  probe_id: string
  /** False when the answer arrived after the time box (recorded as skipped). */
  in_time: boolean
}

export type VerificationOutcome = 'satisfied' | 'failed' | 'skipped'

/** One verification result in a session's commitment chain. */
export interface VerificationResult {
  id: string
  session_id: string
  attempt_id: string | null
  step: string
  policy: string
  outcome: VerificationOutcome
  reason: string | null
  subject_ref: string | null
  detail: Record<string, unknown>
  commitment_hash: string
  recorded_at: string
}

/** Every verification result of a session; `outcome` null when none ran. */
export interface VerificationSummary {
  session_id: string
  outcome: VerificationOutcome | null
  policies: string[]
  satisfied: number
  failed: number
  skipped: number
  results: VerificationResult[]
}

export type ItemProbeKind = 'follow_up' | 'variant'

/** An instructor-authored follow-up or seeded variant of an item. */
export interface ItemProbe {
  id: string
  item_id: string
  probe_kind: ItemProbeKind
  content_public: Record<string, unknown>
  /** Present only on probes the viewer wrote. */
  grader_private: Record<string, unknown> | null
  time_box_ms: number | null
  author_did: string
  mine: boolean
  created_at: string
}

export interface ItemProbeInput {
  id?: string | null
  item_id: string
  probe_kind: ItemProbeKind
  content_public: Record<string, unknown>
  grader_private?: Record<string, unknown> | null
  time_box_ms?: number | null
}

/** One skill in a goal assessment plan, with assessability resolved. */
export interface GoalAssessmentStep {
  skill_id: string
  name: string
  bloom_level: string
  /** "earned" | "available" | "locked". */
  status: string
  is_goal: boolean
  /** A ratified assessment exists for this skill. */
  has_assessment: boolean
  /** The learner can start an attempt right now. */
  assessable_now: boolean
  /** When an attempt becomes available again, if cooling down. */
  cooldown_until: string | null
  /** Why this skill cannot be assessed now; null when assessable. */
  blocked_reason: string | null
}

/** An ordered, prerequisite-sequenced plan for assessing a goal's skills. */
export interface GoalAssessmentPlan {
  steps: GoalAssessmentStep[]
  assessable_count: number
  /** First assessable skill in prerequisite order — the natural "start here". */
  next_skill_id: string | null
  goals_earned: number
  goals_total: number
}

/** The goal the learner is setting (matches the Rust `GoalInput` enum). */
export type GoalInput =
  | { kind: 'exam'; key: string }
  | { kind: 'curriculum'; board: string; grade: string }
  | { kind: 'job_role'; key: string }
  | { kind: 'jd_text'; text: string }
  | { kind: 'learning_goal'; text: string }
  | { kind: 'jd_link'; url: string }
  | { kind: 'opportunity'; opportunity_id: string }
export type CompletionWitnessStatus = 'not_requested' | 'pending' | 'submitted' | 'outcome_unknown' | 'confirmed' | 'failed_on_chain' | 'unavailable'

export interface CompletionWitnessState {
  status: CompletionWitnessStatus
  tx_hash: string | null
}

export interface CompletionWitnessResult {
  claim_id: string
  witness_status: CompletionWitnessStatus
  tx_hash: string
  completion_root: string
  leaves: string[]
  credential_ids: string[]
  endorsement_request: CourseCompletionBinding | null
  endorsement_missing_evidence: CourseEvidenceRequirement[]
}

export interface CompletionEvidence {
  kind: string
  format_version: number
  id: string
  digest: string
}

export interface CourseCompletionBinding {
  format_version: number
  network_id: string
  subject_did: string
  course_id: string
  course_document_cid: string
  course_document_version: number
  completion_root: string
  evidence: CompletionEvidence[]
  witness_tx_hash?: string | null
}

export interface StudioSource { id: string; title: string; text: string; selected: boolean }
export interface TutorPolicy { enabled: boolean; guidance: 'socratic' | 'balanced' | 'direct'; initial_prompt: string }
export interface CourseStudio { audience: string; prerequisites: string; outcome: string; initial_prompt: string; sources: StudioSource[]; tutor: TutorPolicy }
export interface StudioConnection { id: string; name: string; endpoint: string; model: string; location: ConnectionLocation; capability: 'text'; supports_images?: boolean; enabled: boolean; has_key: boolean; context_tokens?: number | null; protocol?: Protocol; auth?: 'api_key' | 'chatgpt_plan' }
export interface StudioRole { role: string; connection_id: string | null; initial_prompt: string }
export interface StudioSettings { roles: StudioRole[] }
export interface StudioStep { id: string; role: string; connection_id: string | null; initial_prompt: string }
export interface StudioWorkflow { id: string; name: string; initial_prompt: string; steps: StudioStep[] }
export interface StudioDocument<T> { id: string; revision: number; value: T }
export interface StudioRunStep { role: string; connection: StudioConnection; effective_prompt: string; output: string | null }
export interface StudioRun { id: string; course_id: string; element_id: string; workflow_name: string; workflow_revision: number; target_fingerprint: string; original_content: string | null; context: string; status: string; steps: StudioRunStep[]; error: string | null; created_at: string; applied_fingerprint: string | null; draft?: DraftMeta | null }
/** Mirrors `DraftKind` in `crates/alexandria-studio/src/model.rs`. */
export type DraftKind = 'summary' | 'quiz' | 'hint_ladder' | 'flashcards' | 'image_description' | 'activity_plan' | 'activity' | 'video_scenes'
/** Mirrors `DraftMeta`: a run that is an author's draft; unreviewed text is machine-made. */
export interface DraftMeta { kind: DraftKind; reviewed: boolean; edited: boolean; image_index?: number; reviewed_output?: DraftContent | null; item?: string | null; kept_element_id?: string | null; brief?: DraftBrief | null }
/** Mirrors `Summary` in `crates/alexandria-studio/src/drafts/kinds.rs`. */
export interface DraftSummary { summary: string; key_terms: { term: string; definition: string }[] }
/** Mirrors `Quiz` in `crates/alexandria-studio/src/drafts/kinds.rs`. */
export interface DraftQuiz { questions: { question: string; options: string[]; correct_index: number }[] }
/** Mirrors `HintLadder` in `crates/alexandria-studio/src/drafts/kinds.rs`. */
export interface DraftHintLadder { hints: string[] }
/** Mirrors `Flashcards` in `crates/alexandria-studio/src/drafts/kinds.rs`. */
export interface DraftFlashcards { cards: { front: string; back: string }[] }
/** Mirrors `ActivityPlugin` in `crates/alexandria-studio/src/drafts/activity.rs`. */
export interface ActivityPlugin { plugin_id: string; min_version: string }
/** Mirrors `Activity` in `crates/alexandria-studio/src/guides.rs`; only what the review panel reads. */
export interface ActivityGuide { id: string; name: string; checked_by: 'grader' | 'instructor' | 'practice'; content_schema: unknown; answer_schema?: unknown }
/** Mirrors `Brief` in `crates/alexandria-studio/src/drafts/activity.rs`. */
export type DraftBrief =
  | { step: 'plan'; choices: { activity: string; name: string }[] }
  | { step: 'write'; activity: string; plugin: ActivityPlugin; goal: string; guide: ActivityGuide }
  | { step: 'scenes'; scene?: string; request: string }
/** Mirrors `Plan` in `crates/alexandria-studio/src/guides.rs`. */
export interface DraftPlan { suggestions: { activity: string; tests: string; why: string }[] }
/** Mirrors `Filled` in `crates/alexandria-studio/src/guides.rs`. */
export interface DraftActivity { title: string; content: unknown; right?: unknown; wrong?: unknown }
/** Any validated draft body, discriminated by `DraftMeta.kind`. */
export type DraftContent = DraftSummary | DraftQuiz | DraftHintLadder | DraftFlashcards | DraftPlan | DraftActivity | { description: string }
/** Mirrors `DraftLabels`: the headings and titles a kept draft is written under. */
export interface DraftLabels { summary_heading: string; key_terms_heading: string; flashcards_heading?: string; quiz_title?: string }
export interface TutorMessage { role: 'learner' | 'tutor'; text: string; created_at: string }
export interface TutorThread { id: string; course_id: string; element_id: string; connection_id: string; messages: TutorMessage[] }
export interface TutorReply { thread: TutorThread; provider_location: 'local' | 'cloud' }
// ─── Global AI chat (src-tauri/src/commands/ai_chat.rs) ─────────────────
export type ChatMessageStatus = 'complete' | 'streaming' | 'interrupted' | 'failed' | 'cancelled'
/** A thread found by local search. `snippet` marks matches with U+0002 and U+0003. */
export interface ChatSearchHit { thread: ChatThread; message_id: string | null; snippet: string | null }
/** `title_origin`: `placeholder` (cut from the first message), `automatic` (named after the first exchange) or `typed`; a typed title is never replaced. */
export interface ChatThread { id: string; title: string; title_origin: 'placeholder' | 'automatic' | 'typed'; mode: 'ask' | 'learn' | 'practice'; connection_id: string | null; model_id: string | null; revision: number; reviewed_scope: string | null; created_at: string; updated_at: string }
export interface ChatSourceRef { id: string; kind: 'lesson' | 'goal' | 'note' | 'notebook'; label: string; course_id: string; element_id: string }
export interface ChatMessage { id: string; thread_id: string; position: number; role: 'user' | 'assistant'; reply_to: string | null; version: number; content: string; status: ChatMessageStatus; error: string | null; connection_id: string | null; connection_name: string | null; model_id: string | null; location: ChatLocation | null; input_tokens: number | null; output_tokens: number | null; cached_input_tokens: number | null; sources: ChatSourceRef[]; created_at: string; completed_at: string | null }
export interface ChatBinding { id: string; thread_id: string; kind: 'lesson' | 'goal' | 'note' | 'notebook'; course_id: string; element_id: string; label: string; created_at: string }
export interface ChatPracticeAttempt { answer: string; correct: boolean; assisted: boolean; created_at: string }
export interface ChatPracticeView { id: string; message_id: string; skill: string; kind: 'numeric' | 'multiple_choice' | 'short_text'; prompt: string; options: string[]; hints: string[]; hints_total: number; revealed: boolean; solved: boolean; solved_independently: boolean; answer: string | null; explanation: string | null; attempts: ChatPracticeAttempt[] }
/** Mirrors `GuardianApproval` in `src-tauri/src/domain/guardian_approval.rs`: a model connection's request as chat reads it. */
export interface ChatGuardianApproval { id: string; connection_id: string; connection_name: string; endpoint: string; model: string; status: GuardianRequestStatus; requested_at: string; decided_at: string | null }
/** Mirrors `GuardianRequestKind` in `src-tauri/src/domain/guardian_approval.rs`. */
export type GuardianRequestKind = 'ai_connection' | 'record_destination' | 'org_grant' | 'application'
/** Mirrors `GuardianRequestStatus` in `src-tauri/src/domain/guardian_approval.rs`. */
export type GuardianRequestStatus = 'pending' | 'approved' | 'declined' | 'cancelled' | 'withdrawn' | 'expired'
/** Mirrors `GuardianAnswer` in `src-tauri/src/domain/guardian_approval.rs`. */
export type GuardianAnswer = 'allow' | 'decline' | 'withdraw'
/** Mirrors `DestinationAsk`: a record destination as its guardian sees it (never the store's key or secret). */
export interface GuardianDestinationAsk { endpoint: string; location: 'device' | 'private_network' | 'remote'; course_titles: string[]; include_interactions: boolean; identifier: 'pairwise' | 'real_did'; actor_name: string }
/** Mirrors `GrantAsk` and its parts: an organisation grant as the guardian sees it. */
export interface GuardianGrantAsk {
  organisation: string
  domain: string
  purpose: string
  skills: { name: string; bloom_level: string }[]
  keep_in_sync: boolean
  records: { course_titles: string[]; include_interactions: boolean; identifier: 'pairwise' | 'real_did' | 'proposed'; proposed_home_page: string | null } | null
}
/** Mirrors `ApplicationCredentialAsk`: a credential an application will share. */
export interface GuardianApplicationCredentialAsk { credential_id: string; name: string; issuer: string; decision: string | null }
/** Mirrors `ApplicationAsk`: an application exactly as the employer will receive it, and the opening it answers. */
export interface GuardianApplicationAsk {
  title: string
  organisation: string
  domain: string | null
  verification_level: VerificationLevel | null
  pay_range: string
  pay_basis: string | null
  opening_version: string | null
  display_name: string
  email: string
  summary: string
  answers: { label: string; answer: string }[]
  credentials: GuardianApplicationCredentialAsk[]
  /** Days the employer can read the credentials. */
  share_days: number
  content_digest: string
}
/** Mirrors `ApprovalPayload`, tagged by kind. */
export type GuardianApprovalPayload =
  | { kind: 'ai_connection'; connection_name: string; endpoint: string; model: string }
  | ({ kind: 'record_destination' } & GuardianDestinationAsk)
  | ({ kind: 'org_grant' } & GuardianGrantAsk)
  | ({ kind: 'application' } & GuardianApplicationAsk)
/** Mirrors `WardApproval`: a request as the ward sees it. */
export interface WardApproval { id: string; kind: GuardianRequestKind; subject: string; payload: GuardianApprovalPayload; status: GuardianRequestStatus; requested_at: string; expires_at: string | null; decided_at: string | null; decided_by_name: string | null; note: string | null; dismissed: boolean }
/**
 * Mirrors `GrantRequestView`: a supervised learner's grant request. `state`
 * follows it past the guardian's answer: `closed` (declined, cancelled or
 * expired; the choices are gone), `allowed` (being sent), `done`, `lapsed`
 * (allowed after the access request expired), `withdrawing`, `withdrawn`.
 */
export interface GuardianGrantRequest {
  id: string
  change: 'grant' | 'keep_in_sync'
  access_request_id: string | null
  grant_id: string | null
  payload: GuardianGrantAsk
  status: GuardianRequestStatus
  decided_by_name: string | null
  note: string | null
  requested_at: string
  expires_at: string | null
  decided_at: string | null
  state: 'waiting' | 'closed' | 'allowed' | 'done' | 'lapsed' | 'withdrawing' | 'withdrawn'
  last_error: string | null
}
/** Mirrors `GuardianWardRequest`: a ward's request as a guardian sees it. */
export interface GuardianWardRequest { id: string; link_id: string; ward_name: string | null; kind: GuardianRequestKind; payload: GuardianApprovalPayload; status: GuardianRequestStatus; by_other: boolean; by_name: string | null; requested_at: string; expires_at: string | null; received_at: string; decided_at: string | null; delivered: boolean }
export interface ChatMemoryItem { id: string; kind: 'preference' | 'observation'; content: string; status: 'proposed' | 'approved'; active: boolean; thread_id: string | null; source_message_id: string | null; revision: number; created_at: string; updated_at: string }
export interface ChatThreadDetail { thread: ChatThread; messages: ChatMessage[]; bindings: ChatBinding[]; practice: ChatPracticeView[]; memory_proposals: ChatMemoryItem[]; artifacts: ChatArtifact[]; active_run_id: string | null }
/** The shape of each proposal body by kind. The kinds come from the backend; a kind without a shape here is a type error. */
interface ChatArtifactBodies {
  note: { text: string }
  flashcards: { cards: { front: string; back: string }[] }
  goal: { text: string; goal_id?: string }
  goal_change: { goal_id: string; rename?: string; add: { id: string; name: string }[]; remove: { id: string; name: string }[]; text: string }
  course_note: { course_id: string; element_id: string; lesson: string; text: string }
  enroll: { course_id: string; goal_id: string; text: string }
}
export type ChatArtifactBody = { [K in ProposalKind]: { kind: K } & ChatArtifactBodies[K] }[ProposalKind]
/** Something a chat asked to save or change. A proposal waits for the learner to allow or decline it; once allowed, notes and flashcards are `saved` (and outlive their chat) and everything else is `added` where it belongs; a declined one stays as a record. */
export interface ChatArtifact { id: string; status: 'proposed' | 'saved' | 'added' | 'declined'; title: string; body: ChatArtifactBody; sources: ChatSourceRef[]; thread_id: string | null; message_id: string | null; created_at: string; updated_at: string }
/** A learner's note anchored to a course, lesson, sub-screen, or video timestamp. */
export type CourseNoteAnchorKind = 'course' | 'element' | 'subscreen' | 'video_timestamp'
export interface CourseNote {
  id: string
  course_id: string
  course_title: string | null
  element_id: string | null
  element_title: string | null
  title: string | null
  body: string
  origin: 'chat' | 'learner' | null
  anchor_kind: CourseNoteAnchorKind
  anchor_label: string | null
  anchor_subscreen: string | null
  video_timestamp_seconds: number | null
  created_at: string
  updated_at: string
}
export interface CreateCourseNoteRequest {
  course_id: string
  element_id?: string | null
  title?: string | null
  body: string
  anchor_kind?: CourseNoteAnchorKind | null
  anchor_label?: string | null
  anchor_subscreen?: string | null
  video_timestamp_seconds?: number | null
  video_duration_seconds?: number | null
}
export interface ChatStatus { assessment_active: boolean }
export interface ChatDestination { connection_id: string; connection_name: string; location: ChatLocation; host: string; model_id: string }
export interface ChatReviewItem { kind: 'instructions' | 'message' | 'history' | 'lesson' | 'goal' | 'note' | 'notebook' | 'memory'; label: string; tokens: number; required: boolean; included: boolean; binding_id: string | null; memory_id: string | null; truncated: boolean }
export interface ChatPreparedMessage { prepare_id: string; digest: string; expires_at: string; destination: ChatDestination; items: ChatReviewItem[]; omitted_turns: number; estimated_input_tokens: number; budget_tokens: number; output_reserve_tokens: number; estimate_kind: 'conservative'; requires_review: boolean; fits: boolean }
export interface ChatStartedRun { run_id: string; thread_id: string; user_message: ChatMessage; assistant_message: ChatMessage; existing: boolean }
export type ChatEvent = { run_id: string; thread_id: string; seq: number } & (
  | { kind: 'run_started' }
  | { kind: 'text_delta'; text: string }
  | { kind: 'usage_updated'; input_tokens: number | null; output_tokens: number | null; cached_input_tokens: number | null }
  | { kind: 'run_completed'; finish: string }
  | { kind: 'run_failed'; error: string; partial: boolean }
  | { kind: 'run_cancelled'; error: string | null }
  | { kind: 'thread_titled'; title: string }
)
/** Something the current page offers to attach. Offering attaches nothing. */
/** Something a page offers to chat. A goal offer leaves `course_id` empty and carries the goal id in `element_id`, as its attachment does. */
export interface ChatOffer { kind: 'lesson' | 'goal'; course_id: string; element_id: string; label: string }
export interface ChatModelChoices { models: string[]; suggested: string | null }

export interface LessonFeedback { id: string; course_id: string; element_id: string; element_title: string; rating: number; comment: string; created_at: string }

export interface StudioAssistantGrant {
  id: string
  client_name: string
  scopes: string[]
  expires_at: number
}
export interface StudioAssistantActivity { at: number; tool: string; detail: string; outcome: string }
export interface StudioAssistantAccess {
  available: boolean
  grants: StudioAssistantGrant[]
  activity: Record<string, StudioAssistantActivity[]>
}
export interface StudioAssistantConnection {
  grant: StudioAssistantGrant
  connection_file: string
}
export interface PersonhoodLabResult {
  elapsed_ms: number
  peak_rss_bytes: number
}

export interface PersonhoodLabStatus {
  enabled: boolean
  phase: string
  key_status: string
  downloaded_bytes: number
  total_bytes: number
  elapsed_ms: number
  error: string | null
  result: PersonhoodLabResult | null
}

export type PersonhoodLabAction = 'download' | 'prove' | 'cancel' | 'remove_key'


export type DecisionMode = 'off' | 'shadow' | 'assist'
export type DecisionTask = 'job_description' | 'learning_goal' | 'document_claim' | 'studio_review' | 'search' | 'tutor'
export interface DecisionSettings { mode: DecisionMode; cloud_allowed: boolean; tasks: DecisionTask[]; retain_learning_shadow: boolean }
export interface DecisionJudgment { value: string; confidence: number; probabilities: Record<string, number> }
export interface LearningDecisionReview {
  status: string
  names: Record<string, string>
  evidence: Record<string, string>
  record: null | {
    schema_version: number; task: DecisionTask; taxonomy_digest: string; taxonomy_revision: string
    source_hash: string; model: string; rubric_version: string
    decisions: { skill_id: string; relation: DecisionJudgment; bloom: DecisionJudgment; evidence: { start: number; end: number } | null }[]
  }
}

export interface PersonhoodPrivateReceipt {
  id: string
  kind: 'synthetic_diagnostic'
  subject_did: string
  network_id: string
  created_at: number
  expires_at: number
}

export interface CredentialRequest {
  id: string
  audience: string
  nonce: string
  organization: string
  subject_did: string
  skill_id: string
  network_id: string
  taxonomy_digest: string
  purpose: string
  role_label: string
  require_new_assessment: boolean
  created_at: number
  expires_at: number
  /**
   * The policy the organisation will judge the answer against before issuing
   * its own credential. Covered by the organisation's proof; never carries
   * `probe_connection_id`. Absent when the request names no policy.
   */
  issuance_policy?: IssuancePolicy
}

/**
 * What an attempt answering a credential request runs under, from the
 * request as this device verified it (`exchange_prepare_assessment`).
 */
export interface RequestAttemptTarget {
  request_id: string
  organization: string
  role_label: string
  issuance_policy: IssuancePolicy | null
  /** The policy's minimum trust profile runs the camera. */
  camera_required: boolean
  /** The policy's minimum trust profile needs device attestation. */
  attestation_required: boolean
}

// ── Hosted attempts (`hosted_attempt_*`) ──────────────────────────
// An assessment request whose organisation holds the answers runs on its
// hosted service. Mirrors `assessment::hosted::wire` and
// `commands::hosted_attempt`.

/** What the candidate sees and accepts before the first item. */
export interface HostedTerms {
  format: string
  organisation: string
  role: string
  items: number
  max_probes: number
  /** `any` or `device_attested`. */
  device_requirement: string
  retakes: { limit: number; wait_days: number; abandoned_counts: boolean }
  disconnect_grace_secs: number
  retention_days: number
  /** The consent text, in order. */
  statements: string[]
}

export interface HostedTermsReply {
  terms: HostedTerms
  terms_digest: string
  /** An attempt to resume. */
  open_attempt: string | null
  attempts_used: number
  attempts_allowed: number
  /** Set while a retake wait runs. */
  next_attempt_at: string | null
  can_open: boolean
}

/** One item, held in memory while shown and never stored. */
/** The bundled plugin a hosted plugin item is shown in (`wire::PluginRef`). */
export interface HostedPluginRef {
  /** Exact bundled manifest CID, from services that name the plugin that way. */
  cid?: string
  /** Manifest id; the device fills it in before the item is shown. */
  id?: string | null
  /** Oldest version that shows the item; filled in with `id`. */
  min_version?: string | null
  /** The code the editor opens with. */
  starter: string
}

export interface HostedItem {
  seq: number
  probe: boolean
  /** `plugin`: shown in the bundled plugin `plugin` names, answered with its submission. */
  kind: 'choice' | 'plugin'
  /** A plugin item's prompt. */
  question: string
  /** Empty for a plugin item. */
  options: string[]
  select: 'one' | 'many' | 'submission'
  time_limit_ms: number
  sent_at: string
  /** On the service's clock, which keeps running while disconnected. */
  remaining_ms: number
  plugin?: HostedPluginRef | null
}

export interface HostedAttemptState {
  attempt: {
    id: string
    status: string
    opened_at: string
    items: number
    answered: number
    max_probes: number
    requires_attested: boolean
    ready_to_close: boolean
  }
  /** Null once every item is answered, and while a probe waits for Start. */
  item: HostedItem | null
  /** A probe is next: its limit, shown before Start; its text and clock
   *  arrive with `hosted_attempt_start_probe`. */
  pending_probe?: { time_limit_ms: number } | null
}

/** A refusal code in plain words (`assessment::hosted::refusal`). */
export interface HostedRefusal {
  code: string
  message: string
  retake_may_help: boolean
}

export type HostedIssuance =
  | { state: 'issued'; credential_id: string; collected: string | null }
  | { state: 'refused'; refusal: HostedRefusal }
  | { state: 'held'; waiting_for: string }
  | { state: 'none' }

export interface HostedOutcome {
  attempt_id: string
  result: {
    score: { correct: number; total: number; fraction: number }
    probes: { max: number; asked: number; passed: number; failed: number; late: number; unavailable: number; probed: boolean }
    flagged: boolean
  }
  issuance: HostedIssuance
}

/** What this device can contribute to a trust profile floor (`integrity_device_support`). */
export interface DeviceSupport {
  platform_attestation: boolean
  /** A phone can be paired (desktop builds). It is present and attested
   *  during the session; it does not verify this computer. */
  companion_phone: boolean
  /** Android phones can reach `device_attested` on this build; until then
   *  only an iPhone can. */
  android_attestation: boolean
  /** This device can reach `device_attested`, so it can start an attempt
   *  whose policy requires a verified device. */
  verified_device: boolean
}

export interface InterviewInvite {
  id: string
  audience: string
  nonce: string
  organization: string
  subject_did: string
  role_label: string
  message: string
  mode: 'video' | 'call' | 'in_person' | 'alexandria'
  proposed_slots: number[]
  meeting_url: string | null
  run_id: string | null
  created_at: number
  expires_at: number
  /** The organisation asks the candidate to run the integrity check during the call. */
  integrity_check?: boolean
}

/** An interview invitation as Alexandria Cloud relayed it, with who really sent it. */
export interface OrgInterview {
  directory_url: string
  invite: InterviewInvite
  orgProof: OrgProof | null
  org: OrgCheck
}

export interface OfferTerms {
  id: string
  audience: string
  nonce: string
  organization: string
  subject_did: string
  interview_id: string
  role_label: string
  terms: string
  start_date: string | null
  created_at: number
  expires_at: number
}

/** An offer as Alexandria Cloud relayed it, with who really sent it. */
export interface OrgOffer {
  directory_url: string
  offer: OfferTerms
  orgProof: OrgProof | null
  org: OrgCheck
}

export interface HiringRecord {
  id: string
  kind: 'interview' | 'offer'
  directory_url: string
  organization: string
  role_label: string
  decision: 'accept' | 'decline'
  chosen_slot: number | null
  meeting_url: string | null
  responded_at: string
  payload_json: string
}

/** An assessment or credential request as Alexandria Cloud relayed it. */
export interface OrgCredentialRequest {
  directory_url: string
  request: CredentialRequest
  orgProof: OrgProof | null
  org: OrgCheck
}

/** An organisation's signature over one payload, made with a key its domain publishes. */
export interface OrgProof {
  domain: string
  verificationMethod: string
  created: string
  jws: string
}

/**
 * Who sent something, as checked against the file its domain publishes.
 * `name` is only ever set when `verified`; an unverified sender has no name
 * the app can vouch for.
 */
export interface OrgCheck {
  domain: string | null
  name: string | null
  verified: boolean
  problem: string | null
}

/** What came back from Alexandria Cloud, and what could not be asked. */
export interface CloudPull<T> {
  items: T[]
  problems: CloudProblem[]
}

export interface CloudProblem {
  /** The service that could not be asked (today always Alexandria Cloud). */
  directory: string
  detail: string
}

/** An organisation asking to see some of a learner's skills. Wire shape, snake_case. */
export interface AccessRequest {
  id: string
  audience: string
  nonce: string
  organization: string
  subject_did: string
  skill_ids: string[]
  purpose: string
  network_id: string
  created_at: number
  expires_at: number
  /** Learning records asked for, beside or instead of skills. */
  records?: AccessRecordScope
}

/** The records part of an access request or grant (alexandria_verify::access::RecordScope). */
export interface AccessRecordScope {
  course_ids: string[]
  kinds: ('completion' | 'interaction')[]
  account?: RecordAccount
}

/** One requested skill, as the learner can answer it. */
export interface SkillChoice {
  skillId: string
  name: string
  /** A skill without evidence is shown but cannot be shared: there is nothing to send. */
  hasEvidence: boolean
  /** 0 (remember) … 5 (create). */
  bloomLevel: number | null
  /** Score 1–5. */
  level: number | null
}

export interface AccessRequestItem {
  grantTerms?: { days: number; authority: 'recipient_only' | 'hiring_panel' } | null
  directoryUrl: string
  request: AccessRequest
  orgProof: OrgProof | null
  org: OrgCheck
  skills: SkillChoice[]
  /** The records part of the request, as the consent screen shows it. */
  records: RecordShareOffer | null
  /** The Cloud's id for the organisation: a lookup key only, outside what it signed. */
  cloudOrgId: string | null
}

/** Access the learner has given an organisation. Times are unix seconds unless noted. */
export interface GrantView {
  expiresAt?: number | null
  grantId: string
  /** The Cloud the grant was sent to. */
  cloudUrl: string
  /** That Cloud's id for the organisation, used to find its openings; null when the Cloud did not answer. */
  orgId: string | null
  orgDomain: string
  orgName: string
  purpose: string
  skills: SkillChoice[]
  sync: boolean
  grantedAt: number
  syncedAt: number | null
  syncError: string | null
  revokedAt: number | null
  /** RFC 3339, as Alexandria Cloud reports it. */
  lastViewedAt: string | null
  viewCount: number | null
  /** The learning records this grant shares, if any. */
  records: GrantRecords | null
  /** On a supervised profile: the guardian who allowed it. */
  allowedBy: string | null
  /** The guardian who withdrew it, if one did, and when (RFC 3339). */
  withdrawnBy: string | null
  withdrawnAt: string | null
}

/** Mirrors `GrantOutcome`: approving an access request granted it, or asked a guardian. */
export type GrantOutcome =
  | { outcome: 'granted'; grant: GrantView }
  | { outcome: 'asked'; request: GuardianGrantRequest }

export interface GrantsView {
  grants: GrantView[]
  problems: CloudProblem[]
}

export interface SyncReport {
  sent: number
  unchanged: number
  failed: string[]
}

/** The credential exchange share: a presentation carrying one credential and the request it answers. */
export interface SignedCredentialShare extends VerifiablePresentation {
  request: CredentialRequest
  issuerState?: unknown
}

export interface ShareableCredential {
  id: string
  issuer: string
  issued_at: string
  /** The request's issuance policy, judged by the shared rule, accepts it (true without a policy). */
  meets_policy: boolean
  /** The first unmet requirement's stable code, when refused. */
  refusal_code: string | null
  /** The refusal in words, when refused. */
  refusal: string | null
}

export interface OpinionExample {
  id: string
  subject_field_id: string
  title: string
  summary: string
  thumbnail_cid: string | null
  video_cid: string
  duration_seconds: number
}

export interface DiscussionContent {
  title: string
  body: string
  post_kind: 'text' | 'link' | 'video'
  url: string | null
  video_cid: string | null
  thumbnail_cid: string | null
}
export type DiscussionAction =
  | { kind: 'post' | 'edit_post'; content: DiscussionContent }
  | { kind: 'comment' | 'edit_comment'; body: string }
  | { kind: 'delete' }
  | { kind: 'vote'; value: number }
  | { kind: 'report'; reason: string }
export interface DiscussionRequest {
  entity_id?: string
  thread_id?: string
  parent_id?: string
  subject_field_id: string
  action: DiscussionAction
}
export interface DiscussionItem {
  id: string
  thread_id: string
  parent_id: string | null
  subject_field_id: string
  author_did: string
  /** The author's DID with the name they signed into this item. */
  author: PersonRef
  content: DiscussionContent | null
  body: string
  created_at: number
  edited: boolean
  deleted: boolean
  score: number
  my_vote: number
  comment_count: number
  reported: boolean
  credential_proof_ids: string[]
}
export interface DiscussionAccess {
  actor_did: string
  eligible_fields: string[]
  governed_fields: string[]
}

// ---- Test councils (test networks only; mirrors domain/council.rs) ----

export type CouncilBallot = 'for' | 'against' | 'abstain'
export type CouncilProposalStatus = 'discussion' | 'voting' | 'counting' | 'passed' | 'rejected'

export interface CouncilsView {
  active: boolean
  can_set_up: boolean
  councils: CouncilView[]
  now: number
}

export interface CouncilView {
  id: string
  name: string
  subject_field_id: string
  field_icon: string | null
  following: boolean
  member: boolean
  short: boolean
  needed: number
  discussion_secs: number
  voting_secs: number
  created_at: number
  people: CouncilPerson[]
  proposals: CouncilProposal[]
  reports: CouncilReport[]
}

export interface CouncilPerson {
  id: string
  display_name: string | null
  username: string | null
  is_you: boolean
  seat: number | null
}

export type CouncilChange =
  | { adds: 'skill'; name: string; subject_id: string; subject: string; prerequisite_id?: string; prerequisite?: string }
  | { adds: 'subject'; name: string }
  | { adds: 'pass_mark'; bank_id: string; assessment: string; from_percent: number; to_percent: number }

export interface CouncilProposal {
  id: string
  status: CouncilProposalStatus
  change: CouncilChange
  summary: string
  proposer_id: string
  created_at: number
  voting_opens_at: number
  voting_closes_at: number
  closed_at: number | null
  votes: CouncilVote[]
  comments: CouncilComment[]
}

export interface CouncilVote {
  person_id: string
  ballot: CouncilBallot | null
  cast_at: number | null
  counted: boolean
}

export interface CouncilComment {
  id: string
  parent_id: string | null
  author_id: string
  body: string
  created_at: number
}

export type CouncilProposalDraft =
  | { adds: 'skill'; name: string; subject_id: string; prerequisite_id: string | null }
  | { adds: 'subject'; name: string }
  | { adds: 'pass_mark'; bank_id: string; to_percent: number }

export interface CouncilAssessment {
  bank_id: string
  label: string
  pass_percent: number
  recent_scores: number[]
}

// ---- Copying reports (mirrors domain/council_case.rs) ----

export type CouncilFinding = 'copied' | 'credit' | 'not_copied'
export type CouncilReportStage = 'reply' | 'review' | 'opening' | 'ruled' | 'appeal' | 'no_ruling' | 'withdrawn'
export type CouncilReportCan = 'reply' | 'fix' | 'withdraw' | 'ask' | 'step_aside' | 'review' | 'appeal' | 'decide' | 'check' | 'move_on'

export type CouncilReportAction =
  | { type: 'reply'; text: string }
  | { type: 'review'; finding: CouncilFinding; reason: string }
  | { type: 'appeal'; reason: string }
  | { type: 'decide'; overturn: boolean }
  | { type: 'check'; fix_id: string; ok: boolean }
  | { type: 'fix' | 'withdraw' | 'ask' | 'step_aside' | 'move_on' }

export interface CouncilReport {
  id: string
  stage: CouncilReportStage
  deadline: number | null
  created_at: number
  public: boolean
  course: CouncilReportCourse
  source: CouncilReportCourse
  matches: CouncilReportMatch[]
  statement: string
  reply: string | null
  fix_id: string | null
  fixed_at: number | null
  reviews: CouncilReview[]
  own_review: { finding: CouncilFinding; reason: string } | null
  ruling: { finding: CouncilFinding; agreed: number; at: number } | null
  split: boolean
  appeal: CouncilAppeal | null
  appeal_until: number | null
  fix_accepted: boolean | null
  fixed_lessons: CouncilLessonText[]
  removed_lessons: string[]
  can: CouncilReportCan[]
}

export interface CouncilReportCourse {
  id: string
  title: string
  author_id: string
  published_at: number
}

export interface CouncilReportMatch {
  lesson: string
  paragraph: number
  text: string
  source_lesson: string
  source_paragraph: number
  source_text: string
}

export interface CouncilReview {
  person_id: string
  signed: boolean
  finding: CouncilFinding | null
  reason: string | null
}

export interface CouncilAppeal {
  reason: string
  at: number
  panel: { person_id: string; signed: boolean }[]
  overturned: boolean | null
}

export interface CouncilLessonText {
  id: string
  title: string
  paragraphs: string[]
}

export interface CouncilReportOptions {
  council_id: string
  reply_secs: number
  author_name: string | null
  course: CouncilCitableCourse
  own: CouncilCitableCourse[]
  paused_until: number | null
}

export interface CouncilCitableCourse {
  id: string
  cid: string
  title: string
  published_at: number
  lessons: CouncilLessonText[]
}

/** A pair of matching paragraphs, counted from 0 in each lesson. */
export interface CouncilReportPair {
  lesson_id: string
  paragraph: number
  source_lesson_id: string
  source_paragraph: number
}

/** What a course page says about copying. */
export interface CourseCopying {
  can_report: boolean
  report: { council_id: string; report_id: string } | null
  ruling: CourseCopyingRuling | null
}

export interface CourseCopyingRuling {
  council_id: string
  report_id: string
  council: string
  at: number
  source_id: string
  source_title: string
  source_author: string | null
  blocks_you: boolean
}

export interface SeedResource {
  id: string
  title: string
  category: string
  description: string
  dependencies: string[]
  installed: boolean
}
/** What Settings shows under Developer: published test-network alphas have only the test-data picker. */
export interface DeveloperAccess {
  test_data: boolean
  tools: boolean
}
export interface SeedCatalog {
  enabled: boolean
  resources: SeedResource[]
}
export interface SeedResult {
  id: string
  status: 'added' | 'kept' | 'failed' | 'removed'
  error: string | null
}
export interface SeedProgress {
  id: string
  title: string
  completed: number
  total: number
  phase: 'installing' | 'compiling' | 'completed'
}
export interface SeedDraft {
  id: string
  title: string
  body: string
  subject_field_id: string | null
}

export interface SeedResetEffect {
  label: string
  count: number
  action: 'remove' | 'detach'
}
export interface SeedResetItem {
  id: string
  title: string
  can_reset: boolean
  reason: string | null
  effects: SeedResetEffect[]
}
export interface SeedResetPlan {
  resources: SeedResetItem[]
  token: string
}

// ── Notifications ──────────────────────────────────────────────
// Mirrors `src-tauri/src/domain/notification.rs`. The vocabularies are
// generated from the same module into `@/generated/notification-vocab`.

export type {
  NotificationKind,
  NotificationPermissionOutcome,
  NotificationSource,
  PushErrorCode,
} from '@/generated/notification-vocab'

/** One row in the per-profile notifications inbox. */
export interface AppNotification {
  id: string
  kind: NotificationKind
  title: string
  body: string
  route: string | null
  source: NotificationSource
  created_at: string
  read_at: string | null
  payload: Record<string, unknown> | null
}

/** Whether this device is registered for push, and with which service. */
export interface PushStatus {
  enabled: boolean
  pending_cleanup: boolean
  pending_registration: boolean
  /** Push is on but organisations are off, so nothing is registered with Cloud. */
  paused_by_organisations: boolean
  supported: boolean
  registered: boolean
  platform: string | null
  cloud_origin: string | null
  last_error_code: PushErrorCode | null
  /** Untranslated failure text for diagnostics; never shown as the message. */
  last_error_detail: string | null
}

/** Locally resolved tap; profile and origin are never taken from provider data. */
export interface NotificationOpen {
  network_id: string
  id: string
  profile_id: string
  recipient: string | null
  route: string
}

export interface SafetyEndpoint {
  addresses: string[]
  did: string
  peer: string
}
export interface SafetyHelpView {
  can_provision: boolean
  endpoint: SafetyEndpoint | null
  contacts: { id: string; name: string; kind: 'family' | 'verified_independent' }[]
  untested: SafetyHelpView['contacts']
  requests: { id: string; route: string; recipient: string; status: 'waiting_for_connection' | 'delivered' | 'seen' | 'recipient_unavailable' }[]
}
export interface SafetyInboxItem {
  sender: string
  route: string
  id: string
  seen: boolean
  received_at: string
}

export interface NotebookCover {
  cover_preset: 'paper_fox' | 'garden' | 'stars'
  cover_image: string | null
  cover_story: string
  accent_color: 'copper' | 'teal' | 'violet'
  chart_pattern: 'solid' | 'striped' | 'dotted'
}

export interface GuardianNotebook {
  display_name: string | null
  cover: NotebookCover
  highlight: GuardianActivityItemRecord | null
  last_received_at: string | null
  recommendation: {
    activity: 'paper_strips' | 'review_together'
    evidence: GuardianActivityItemRecord
  } | null
}

export interface LocalNotebook {
  child_key: string
  display_name: string
  cover: NotebookCover
}

export interface SavedRecallQuestion {
  id: string
  question_text: string
  course_id: string | null
  element_id: string | null
  lesson_title: string
}

export interface NotebookWork {
  id: string
  kind: 'note' | 'attempt' | 'lesson' | 'activity'
  title: string
  body: string | null
  score: number | null
}

export type * from './familyPlanner'
export interface SearchPackStatus {
  state: 'absent' | 'downloading' | 'ready' | 'damaged' | 'wrong_revision'
  size_bytes: number
}

// ─── Pronunciation checks (src-tauri/src/speech) ───────────────────────────

/** A downloadable pronunciation-check language pack (device-wide). */
export interface SpeechPack {
  /** Pack id: a language code, or `en-enhanced` for the optional English upgrade. */
  lang: string
  name: string
  native_name: string
  model_id: string
  model_label: string
  /** Bytes still to download; 0 when the model is already on disk. */
  download_bytes: number
  size_bytes: number
  installed: boolean
  /** Other packs that share this pack's model download. */
  shared_with: string[]
  /** For an upgrade pack, the language whose checks it improves. */
  upgrades: string | null
  /** Checks in this language are often wrong with the current model. */
  limited_accuracy: boolean
}

/** Payload of the `speech-pack-progress` event. */
export interface SpeechPackProgress {
  model_id: string
  lang: string
  downloaded: number
  total: number
}

export type SpeechWordStatus = 'clear' | 'unclear' | 'missed'

export interface SpeechWordScore {
  word: string
  score: number
  status: SpeechWordStatus
}

/** Result of `speech_check`. */
export interface SpeechCheckResult {
  heard: string
  overall: number
  words: SpeechWordScore[]
}

// ─── Course-scoped staff grants (src-tauri/src/domain/course_staff.rs) ─────

export type CourseStaffRole = 'owner' | 'co_instructor' | 'teaching_assistant'

export interface CourseStaffEntry {
  staff_did: string
  role: CourseStaffRole
  can_release_grades: boolean
  granted_at: string
}

export interface CourseStaffListPayload {
  format_version: number
  course_id: string
  owner_did: string
  version: number
  updated_at: string
  entries: CourseStaffEntry[]
}

export interface CourseStaffList {
  payload: CourseStaffListPayload
  owner_public_key_hex: string
  signature_hex: string
}

export interface StaffCapabilities {
  role: CourseStaffRole | null
  can_review: boolean
  can_manage_staff: boolean
  can_manage_co_instructors: boolean
  can_release_grades: boolean
  can_edit_course: boolean
}

export interface CourseStaffMembership {
  course_id: string
  course_title: string
  owner_did: string
  capabilities: StaffCapabilities
}

export interface CourseStaffHandoff {
  id: string
  course_id: string
  from_staff_did: string
  to_owner_did: string
  attempt_id: string | null
  reason: string
  list_version: number
  handed_off_at: string
}

export type UnclaimedRouting =
  | { kind: 'course_owner'; owner_did: string }
  | { kind: 'staff_pool'; owner_did: string; active_staff_dids: string[] }

export interface IrlEvidenceRevision {
  evidence_hash: string
  number: number
  submitted_at: string
  late: boolean
  receipt: 'saved_local' | 'transferring' | 'received_by_staff' | 'replacement_needs_reopen'
  received_at: string | null
  comment: string
  skills: string[]
  files: { name: string; mime: string; size: number }[]
}

export interface IrlAttempt {
  revision_of_attempt_id: string | null
  id: string
  number: number
  enrollment_id: string
  element_id: string
  course_id: string
  course_document_cid: string | null
  course_document_version: number | null
  course_version: number | null
  activity_version: string
  plugin_cid: string
  plugin_version: string
  config: IrlReviewConfig
  started_at: string
  submitted_at: string | null
  review_state: 'claimed' | 'revision_requested' | 'recommended' | 'released' | null
  replacement_requested_at: string | null
  outcomes: IrlLearnerOutcome[]
  revisions: IrlEvidenceRevision[]
}

export interface IrlReviewDraft {
  manual_score: number | null
  revision: number
  base_version: number
  viewport: Record<string, unknown>
  criterion: string | null
  marks: Record<string, string>
  feedback: string
  private_note: string
}

export type IrlDecisionKind =
  | { kind: 'release' | 'recommend'; score: number }
  | { kind: 'revision'; new_due_at: string | null }
  | { kind: 'escalate'; reason: string }

export interface IrlDecision {
  operation_id: string
  draft: IrlReviewDraft
  decision: IrlDecisionKind
}

export interface IrlLearnerOutcome {
  operation_id: string
  version: number
  revision: number
  kind: 'released' | 'revision_requested'
  score: number | null
  marks: Record<string, string>
  feedback: string
  new_due_at: string | null
  correction_reason: string | null
  created_at: string
}

export interface IrlStaffReview {
  delivery?: 'queued' | 'saved' | 'delivered' | 'rejected' | 'conflict' | null
  actor_did: string
  learner_did: string
  attempt: IrlAttempt
  reviewer_did: string | null
  capabilities: StaffCapabilities
  decision_version: number
  conflicted: boolean
  draft: IrlReviewDraft | null
  notes: { clock: 'submitted_at' | 'received_at' | null; disputed_at: string | null; author_did: string; text: string; revision: number | null; created_at: string }[]
  decisions: { applied_version: number | null; reviewer_did: string; request: IrlDecision; created_at: string }[]
  conflict_ids: string[]
}

// ---- Opportunities (mirrors src-tauri/src/domain/opportunity.rs) ----

export type VerificationLevel = 'unverified' | 'domain_verified' | 'entity_verified'
export type OpportunitySource = 'link' | 'directory'

export interface OpportunityStage {
  key: string
  label: string
  timing: string
  expected_minutes: number | null
}

/** One asked skill, at a Bloom rank from 0 (remember) to 5 (create). */
export interface SkillRequirement {
  skill_id: string
  min_bloom: number
}

export interface RequirementGroup {
  mode: 'all' | 'any' | 'at_least'
  minimum: number
  priority: string
  requirements: SkillRequirement[]
}

export interface ChangeNotice {
  id: string
  category: string
  summary: string
  details: string
  effective_at: string | null
  created_at: string
}

export interface Opportunity {
  id: string
  cloud_origin: string
  org_id: string
  listing_id: string
  version_id: string
  revision: number
  organisation: string
  title: string
  pay_range: string
  /** `equity_only` or `cofounder` for an opening that pays no salary. */
  pay_basis: string | null
  /** The structured pay, when the listing gives it. */
  pay: OpportunityPay | null
  location: string
  schedule: string
  eligibility: string
  responsibilities: string
  start_date: string | null
  closes_at: string | null
  effort_minutes: number | null
  native_requirements: string | null
  process: string | null
  stages: OpportunityStage[]
  groups: RequirementGroup[]
  notices: ChangeNotice[]
  domain: string | null
  /** Null when the listing does not state a level. */
  verification_level: VerificationLevel | null
  /** When this device's own DNS check last passed. */
  domain_checked_at: string | null
  /** When this device found the domain's record listing the key the Cloud names for the organisation. */
  domain_bound_at: string | null
  source: OpportunitySource
  opened_at: string
  refreshed_at: string
  closed_at: string | null
}

/** Measured over the last year by the employer's Cloud. A withheld median is null, never zero. */
export interface EmployerFacts {
  org_id: string
  window_days: number
  minimum_sample: number
  response_hours_median: number | null
  responded: number
  feedback_due: number
  feedback_on_time: number
  feedback_late: number
  feedback_overdue: number
  interviews_held: number
  employer_no_shows: number
  fetched_at: string
}

export interface OpportunityDetail {
  opportunity: Opportunity
  facts: EmployerFacts | null
}

export interface OpportunityLinkCheck {
  cloud_origin: string
  host: string
  network_cloud: boolean
  opportunity_id: string | null
}

export interface DirectoryOpening {
  listing_id: string
  organisation: string
  title: string
  effort_minutes: number
  closes_at: string
  location: string | null
  opportunity_id: string | null
}

export interface DirectoryPage {
  cloud_origin: string
  org_id: string
  items: DirectoryOpening[]
  next_offset: number | null
}

export interface KnownOrganisation {
  cloud_origin: string
  org_id: string
  name: string
  verification_level: VerificationLevel | null
  domain: string | null
}

export type GapState = 'met' | 'below' | 'missing' | 'unknown_skill'

export interface GapCredential {
  id: string
  credential_type: string
  level: number
}

export interface GapRow {
  skill_id: string
  skill_name: string | null
  min_bloom: number
  held_bloom: number | null
  state: GapState
  credentials: GapCredential[]
}

export interface GroupProgress {
  mode: 'all' | 'any' | 'at_least'
  priority: string
  minimum: number
  total: number
  met: number
  rows: GapRow[]
}

export interface OpportunityGap {
  opportunity_id: string
  groups: GroupProgress[]
}

// ── Applications (src-tauri/src/domain/application.rs) ─────────────────────

export type ApplicationState = 'draft' | 'awaiting_guardian' | 'submitted' | 'withdraw_pending' | 'withdrawn' | 'closed'
export type ApplicationSharePhase = 'staged' | 'shared' | 'revoke_pending' | 'revoked'

/** An application to a Cloud listing, held on this device. Never carries its token. */
export interface Application {
  id: string
  opportunity_id: string | null
  cloud_origin: string
  org_id: string
  listing_id: string
  version_id: string | null
  organisation: string
  title: string
  state: ApplicationState
  public_stage: string | null
  public_stage_label: string | null
  receipt_id: string | null
  share_days: number
  created_at: string
  submitted_at: string | null
  withdraw_requested_at: string | null
  withdrawn_at: string | null
  last_synced_at: string | null
}

export interface ApplicationShare {
  id: string
  application_id: string
  credential_id: string
  phase: ApplicationSharePhase
  /** Cloud's verdict: `accepted`, `pending` or `rejected`. */
  decision: string | null
  expires_at: string | null
  created_at: string
  revoked_at: string | null
}

export interface ApplicationForm {
  display_name: string
  email: string
  summary: string
  answers: Record<string, string>
  referral_confirmed: boolean
}

export interface ListingQuestion {
  id: string
  label: string
  kind: 'text' | 'yesNo' | string
  required: boolean
  when: { id: string; equals: string } | null
}

export interface ApplicationEvent {
  label: string
  detail: string | null
  at: string
}

export interface ApplicationDetail {
  application: Application
  shares: ApplicationShare[]
  form: ApplicationForm
  questions: ListingQuestion[]
  events: ApplicationEvent[]
  /** The stages the pinned listing plans, in order. */
  stages: { key: string; label: string }[]
  /** Stages, notices, interview and feedback events, newest first. */
  messages: HiringMessage[]
  /** The feedback duty and, once sent, the feedback. */
  feedback: InterviewFeedback | null
  rounds: InterviewRound[]
}

/** Mirrors `OpportunityPay`: amounts are decimal text in whole units of `currency`. */
export interface OpportunityPay {
  basis: 'paid' | 'equity_only' | 'cofounder' | string
  from: string
  to: string
  currency: string
  per: 'year' | 'month' | 'week' | 'day' | 'hour' | null
  equity: string
  offer: string
}

export type HiringMessageKind =
  | 'milestone'
  | 'stage_changed'
  | 'notice'
  | 'interview_offered'
  | 'feedback_sent'
  | 'feedback_overdue'
  | 'closed'
  | 'no_show_reported'

/** Mirrors `HiringMessage`: one event on an application's page, kept on this device. */
export interface HiringMessage {
  id: string
  application_id: string
  kind: HiringMessageKind
  /** A known stage (`review`, …) or step (`submitted`, …), or a notice's category. */
  code: string | null
  /** As the employer or Cloud wrote it. */
  title: string
  body: string
  at: string
  received_at: string
  read_at: string | null
}

export type CriterionResult = 'met' | 'partly' | 'not_shown'

/** Mirrors `FeedbackCriterion`. Levels are Bloom ranks, 0 Remember … 5 Create. */
export interface FeedbackCriterion {
  skill_id: string
  asked_level: number | null
  shown_level: number | null
  result: CriterionResult
  evidence: string
}

/** Mirrors `InterviewFeedback`. */
export interface InterviewFeedback {
  application_id: string
  state: 'not_owed' | 'due' | 'overdue' | 'sent'
  due_at: string | null
  working_days: number
  /** ISO 3166-1 alpha-2, or null when only weekends are skipped. */
  country: string | null
  sent_at: string | null
  criteria: FeedbackCriterion[]
  /**
   * `verified` only when this device checked the organisation's signature
   * against the keys its domain lists; `unconfirmed` when the signature holds
   * under a key the domain lists but not the DID the listing named for the
   * organisation.
   */
  signature: 'none' | 'unchecked' | 'verified' | 'unconfirmed' | 'failed'
  signed_by: string | null
  signed_domain: string | null
  plan_made_at: string | null
}

/** Mirrors `InterviewRound`: a round as the application follows it, for no-show reports. */
export interface InterviewRound {
  round_id: string
  title: string
  status: string
  starts_at: string | null
  duration_minutes: number
  /** Where this device's no-show report stands; null before one is made. */
  no_show: 'pending' | 'reported' | 'already_recorded' | null
  no_show_reported_at: string | null
}

/** Mirrors `LearningProposal`. */
export interface LearningProposal {
  skill_id: string
  result: CriterionResult
  asked_level: number | null
  shown_level: number | null
  action: 'learn' | 'strength'
}

/** Mirrors `LearningPlan`: worked out on this device; never sent. */
export interface LearningPlan {
  application_id: string
  opportunity_id: string | null
  proposals: LearningProposal[]
  plan_made_at: string | null
}

export interface ApplicationSharePreview {
  credential_id: string
  decision: string
  acceptable: boolean
  fields: string[]
}

export interface EmployerViewPreview {
  display_name: string
  email: string
  summary: string
  answers: { label: string; answer: string }[]
  shares: ApplicationShare[]
  share_days: number
  blind_by_default: boolean
}


// ---- Interview agenda and booking (mirrors src-tauri/src/domain/interview_booking.rs) ----

export type AgendaItemKind = 'criterion' | 'exercise' | 'candidate_questions' | 'other'

export interface AgendaItem {
  /** Empty for the candidate's questions, which the screen names itself. */
  title: string
  minutes: number
  kind: AgendaItemKind
  skill_id: string | null
  /** Bloom rank (0 Remember … 5 Create) the panel probes. */
  probe_bloom: number | null
}

export interface InterviewAgenda {
  round_id: string
  total_minutes: number
  /** Null while the employer has set no agenda; `items` is then empty. */
  candidate_minutes: number | null
  items: AgendaItem[]
}

export type SlotState = 'offered' | 'booked'

export interface ScheduleSlot {
  round_id: string
  slot_id: string
  starts_at: string
  ends_at: string
  zone: string
  state: SlotState
}

export interface ScheduleRound {
  round_id: string
  revision: number
  title: string
  zone: string
  duration_minutes: number
  /** offered | booked | alternatives | cancelled | completed (others pass through). */
  status: string
  slots: ScheduleSlot[]
  booked_slot_id: string | null
  interview_id: string | null
}

export interface InterviewSchedule {
  application_id: string
  cloud_origin: string
  organisation: string
  rounds: ScheduleRound[]
}

export type ScheduleChange =
  | { action: 'book'; slot_id: string }
  | { action: 'alternatives'; note: string }
  | { action: 'cancel' }

export type ScheduleChangeOutcome = 'done' | 'slot_unavailable' | 'changed'

export interface ScheduleChangeResult {
  outcome: ScheduleChangeOutcome
  revision: number | null
}

export interface InterviewRoundLink {
  application_id: string
  round_id: string
}

export interface BusyWindow {
  starts_at: string
  ends_at: string
}

export interface BusyImport {
  windows: BusyWindow[]
  skipped: number
}

export type CalendarSupport = 'native' | 'file_only'
export type CalendarPermission = 'granted' | 'denied' | 'not_asked'

export interface CalendarAccess {
  platform_support: CalendarSupport
  permission: CalendarPermission
}
