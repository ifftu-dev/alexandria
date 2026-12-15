// Dedicated i18n message catalog for Track 16 (Profile Sync, Encrypted
// Preference Backups, and Separate Account Recovery).
//
// Shared wiring: merge these keys under `dashboard.sync` in global locale
// files (`src/locales/<lang>/dashboard.json`). Until merged, `useSyncBackupI18n`
// checks vue-i18n first and falls back to this catalog so translations work
// automatically once wired.

import { useI18n } from 'vue-i18n'

export const SYNC_BACKUP_MESSAGES: Record<string, string> = {
  'dashboard.sync.tabs.sync': 'Sync & devices',
  'dashboard.sync.tabs.backup': 'Preference backup',
  'dashboard.sync.tabs.recovery': 'Account recovery',

  'dashboard.sync.offline.nodeStoppedTitle': 'P2P node is offline',
  'dashboard.sync.offline.nodeStoppedBody':
    'Local changes are saved and queued on this device. Start the P2P node in System settings to pair or sync with your other devices.',
  'dashboard.sync.offline.peersUnreachable':
    '{count} paired device could not be reached. Queued changes stay on this device and will sync when that device is online.',
  'dashboard.sync.offline.peerStatusSynced': 'Synced',
  'dashboard.sync.offline.peerStatusOffline': 'Offline',
  'dashboard.sync.offline.peerStatusError': 'Failed',

  'dashboard.sync.device.rename': 'Rename',
  'dashboard.sync.device.saveName': 'Save name',
  'dashboard.sync.device.namePlaceholder': 'e.g. Work Laptop',
  'dashboard.sync.device.unnamed': 'Unnamed device',
  'dashboard.sync.device.remove': 'Remove',
  'dashboard.sync.device.removeConfirmTitle': 'Remove paired device?',
  'dashboard.sync.device.removeConfirmBody':
    'Removing {name} deletes its shared sync key from this device. It will no longer sync until you pair it again.',
  'dashboard.sync.device.removeConfirmAction': 'Remove device',

  'dashboard.sync.categories.heading': 'Per-profile sync categories',
  'dashboard.sync.categories.subtitle':
    'Choose which preference and learning categories sync across devices paired to this profile. Grants, secrets, and device layouts never sync.',
  'dashboard.sync.categories.neverSynced':
    'Never synced: vault keys, mnemonics, API keys, organisation or assistant grants, guardian links, and device-only layouts.',
  'dashboard.sync.categories.appearance.label': 'Appearance & media',
  'dashboard.sync.categories.appearance.desc': 'Theme, language, skill graph view, and video defaults',
  'dashboard.sync.categories.input.label': 'Keyboard shortcuts',
  'dashboard.sync.categories.input.desc': 'Custom keybindings for actions',
  'dashboard.sync.categories.learning.label': 'Learning progress & goals',
  'dashboard.sync.categories.learning.desc': 'Enrollments, lesson progress, bookmarks, notes, and learning goals',
  'dashboard.sync.categories.notifications.label': 'Notifications',
  'dashboard.sync.categories.notifications.desc': 'In-app notification preferences (push tokens stay per-device)',
  'dashboard.sync.categories.chat.label': 'AI chat preferences',
  'dashboard.sync.categories.chat.desc': 'Review-before-send and automatic title settings',
  'dashboard.sync.categories.guardian.label': 'Guardian view',
  'dashboard.sync.categories.guardian.desc': 'Guardian home start screen preference',
  'dashboard.sync.categories.integrity.label': 'Integrity checks',
  'dashboard.sync.categories.integrity.desc': 'Sentinel assessment scoring and input capture preferences',
  'dashboard.sync.categories.privacy.label': 'Privacy & visibility',
  'dashboard.sync.categories.privacy.desc': 'Organisation requests, status host, and talent index consent',

  'dashboard.sync.conflicts.heading': 'Conflict handling',
  'dashboard.sync.conflicts.subtitle':
    'Choose what happens when this device and a paired device change the same preference while offline.',
  'dashboard.sync.conflicts.strategyLabel': 'Conflict rule on this device',
  'dashboard.sync.conflicts.lww.label': 'Newest wins (LWW)',
  'dashboard.sync.conflicts.lww.desc': 'Automatically keep whichever device wrote last.',
  'dashboard.sync.conflicts.manual.label': 'Ask me to review',
  'dashboard.sync.conflicts.manual.desc': 'Keep local value and list conflicts here so you can choose.',
  'dashboard.sync.conflicts.keep_local.label': 'Keep local & log',
  'dashboard.sync.conflicts.keep_local.desc': 'Always preserve this device and record remote differences.',
  'dashboard.sync.conflicts.keep_remote.label': 'Prefer remote',
  'dashboard.sync.conflicts.keep_remote.desc': 'Apply incoming remote preferences when values differ.',
  'dashboard.sync.conflicts.pendingHeading': 'Pending conflicts ({count})',
  'dashboard.sync.conflicts.none': 'No unresolved conflicts.',
  'dashboard.sync.conflicts.localValue': 'This device',
  'dashboard.sync.conflicts.remoteValue': 'Paired device',
  'dashboard.sync.conflicts.keepLocalAction': 'Keep local',
  'dashboard.sync.conflicts.applyRemoteAction': 'Apply remote',

  'dashboard.sync.backup.heading': 'Encrypted preference backups',
  'dashboard.sync.backup.subtitle':
    'Export portable preferences for this profile in an AES-256-GCM file protected by an Argon2id passphrase.',
  'dashboard.sync.backup.scopeAlert':
    'Portable preferences only: grants, secrets (vault keys, mnemonics, API keys), and device layouts are excluded from every backup.',
  'dashboard.sync.backup.exportHeading': 'Create encrypted backup',
  'dashboard.sync.backup.selectCategories': 'Categories to include',
  'dashboard.sync.backup.passphraseLabel': 'Backup passphrase',
  'dashboard.sync.backup.passphrasePlaceholder': 'At least 8 characters',
  'dashboard.sync.backup.confirmPassphraseLabel': 'Confirm passphrase',
  'dashboard.sync.backup.confirmPassphrasePlaceholder': 'Re-enter passphrase',
  'dashboard.sync.backup.passphraseMismatch': 'Passphrases do not match.',
  'dashboard.sync.backup.passphraseShort': 'Use a passphrase of at least 8 characters.',
  'dashboard.sync.backup.exportAction': 'Create encrypted backup',
  'dashboard.sync.backup.exporting': 'Encrypting…',
  'dashboard.sync.backup.downloadAction': 'Download .json file',
  'dashboard.sync.backup.copyAction': 'Copy bundle',
  'dashboard.sync.backup.exportedSummary':
    'Encrypted {count} preferences with {cipher} ({kdf}). Excluded: {excluded}.',

  'dashboard.sync.restore.heading': 'Verify & selective restore',
  'dashboard.sync.restore.subtitle':
    'Decrypt and verify a backup first to inspect every difference before restoring selected preferences.',
  'dashboard.sync.restore.loadFile': 'Load backup file',
  'dashboard.sync.restore.bundleLabel': 'Encrypted backup JSON',
  'dashboard.sync.restore.bundlePlaceholder': 'Load a .alexandria-prefs.json file or paste its JSON here…',
  'dashboard.sync.restore.passphraseLabel': 'Backup passphrase',
  'dashboard.sync.restore.verifyAction': 'Verify & inspect diff',
  'dashboard.sync.restore.verifying': 'Verifying…',
  'dashboard.sync.restore.verifiedBadge': 'Verified ({cipher} · {kdf})',
  'dashboard.sync.restore.createdAt': 'Created {time}',
  'dashboard.sync.restore.summary':
    '{changed} changed · {unchanged} unchanged · {rejected} rejected',
  'dashboard.sync.restore.selectChanged': 'Select all changed',
  'dashboard.sync.restore.selectNone': 'Clear selection',
  'dashboard.sync.restore.currentLabel': 'Current',
  'dashboard.sync.restore.backupLabel': 'Backup',
  'dashboard.sync.restore.statusChanged': 'Changed',
  'dashboard.sync.restore.statusAdded': 'New override',
  'dashboard.sync.restore.statusUnchanged': 'Unchanged',
  'dashboard.sync.restore.statusRejected': 'Rejected',
  'dashboard.sync.restore.restoreAction': 'Restore selected ({count})',
  'dashboard.sync.restore.restoring': 'Restoring…',
  'dashboard.sync.restore.confirmTitle': 'Restore selected preferences?',
  'dashboard.sync.restore.confirmBody':
    'This will update {count} preferences on the active profile. Grants, secrets, and device layouts are never changed.',
  'dashboard.sync.restore.confirmAction': 'Apply selected',
  'dashboard.sync.restore.doneSummary':
    'Restored {applied} preferences ({skipped} skipped, {rejected} rejected).',

  'dashboard.sync.recovery.heading': 'Account recovery is separate',
  'dashboard.sync.recovery.subtitle':
    'Your cryptographic identity and wallet are recovered only with your 24-word recovery phrase — never from a preference backup.',
  'dashboard.sync.recovery.boundaryTitle': 'Why preference backups and account recovery are separate',
  'dashboard.sync.recovery.prefBackupCovers':
    'Encrypted preference backups store only portable UI, learning, chat, integrity, and privacy settings. They contain no private keys, mnemonics, API keys, grants, or device layouts.',
  'dashboard.sync.recovery.accountRecoveryCovers':
    'Account recovery uses your 24-word BIP-39 recovery phrase stored in your encrypted local vault. Exporting it requires re-entering your vault password under rate limiting.',
  'dashboard.sync.recovery.noCloudClaim':
    'Alexandria does not store your recovery phrase or backup passphrases on any server. If you lose your recovery phrase, no remote service can recover your account.',
  'dashboard.sync.recovery.openSecuritySettings': 'Open Security & Privacy settings',
}

function interpolate(template: string, params?: Record<string, string | number>): string {
  if (!params) return template
  return template.replace(/\{(\w+)\}/g, (_, key: string) =>
    key in params ? String(params[key]) : `{${key}}`,
  )
}

export function useSyncBackupI18n() {
  const { t, te } = useI18n()

  function st(key: string, params?: Record<string, string | number>): string {
    if (te(key)) {
      return params ? t(key, params) : t(key)
    }
    const fallback = SYNC_BACKUP_MESSAGES[key]
    return fallback ? interpolate(fallback, params) : key
  }

  return { st }
}
