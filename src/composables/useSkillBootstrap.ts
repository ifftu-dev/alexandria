// Bootstrap the current skill graph from an uploaded resume / transcript /
// credential. The file is stored in the content store (for evidence), its text
// is matched on-device into skill suggestions the user confirms, and each
// confirmed skill becomes a self-asserted VC with a provenance tier.

import { useLocalApi } from './useLocalApi'
import { announceCredentialsChanged } from './credentialEvents'
import type { SkillSuggestion } from '@/types'

/** `self_declared` claims skills picked by hand, with no document behind them. */
export type DocType = 'resume' | 'transcript' | 'accredited_credential' | 'self_declared'

/**
 * Largest document the app reads (20 MiB); a larger file is neither read,
 * stored nor parsed. The limit is owned by `MAX_DOCUMENT_BYTES` in
 * `src-tauri/src/document_text.rs`, which also words the size error; keep the
 * two equal.
 */
export const MAX_DOCUMENT_BYTES = 20 * 1024 * 1024

export interface PickedFile {
  path: string
  /** Content hash of the stored evidence; absent when the file is over the size limit. */
  hash?: string
  size: number
  /** Extracted text; empty when none came back (too large, too slow, unreadable or scanned). */
  text: string
}

export function useSkillBootstrap() {
  const { invoke } = useLocalApi()

  /** Open the native OS file picker; returns the selected path (or null). */
  async function pickFile(): Promise<string | null> {
    const { open } = await import('@tauri-apps/plugin-dialog')
    const selected = await open({
      multiple: false,
      directory: false,
      title: 'Choose a resume, transcript, or credential',
    })
    return typeof selected === 'string' ? selected : null
  }

  /**
   * Read a picked file via the scope-checked fs plugin, store its bytes in the
   * content store (evidence), and extract its text on-device. Reads are gated
   * by the fs capability scope — the app never exposes arbitrary-path read
   * over IPC. A file over {@link MAX_DOCUMENT_BYTES} comes back with no text
   * and no hash; one within the limit is stored even when no text came back.
   */
  async function readFile(path: string): Promise<PickedFile> {
    const fs = await import('@tauri-apps/plugin-fs')
    // Size first, so an oversized file is never read. Some picked paths (e.g.
    // Android content URIs) cannot be stat'ed; the byte count below covers them.
    const statSize = await fs.stat(path).then((info) => info.size, () => null)
    if (statSize !== null && statSize > MAX_DOCUMENT_BYTES) return { path, size: statSize, text: '' }
    const bytes = await fs.readFile(path) // Uint8Array, scope-enforced
    if (bytes.length > MAX_DOCUMENT_BYTES) return { path, size: bytes.length, text: '' }
    const data = Array.from(bytes)
    const { hash, size } = await invoke<{ hash: string; size: number }>('content_add', { data })
    // Empty text (scanned PDF, unreadable or slow file) ⇒ the user pastes it.
    let text = ''
    try {
      text = await invoke<string>('bootstrap_extract_text', { data })
    } catch {
      /* no text came back — the screen asks the user to paste it */
    }
    return { path, hash, size, text }
  }

  /** Extract candidate skills from document text (suggestions only). */
  function extract(text: string): Promise<SkillSuggestion[]> {
    return invoke<SkillSuggestion[]>('bootstrap_extract', { text })
  }

  /** Claim the confirmed skills as self-asserted VCs; returns the count. */
  async function confirm(skillIds: string[], docType: DocType, contentHash?: string): Promise<number> {
    const claimed = await invoke<number>('bootstrap_confirm', {
      skillIds,
      docType,
      contentHash: contentHash ?? null,
    })
    if (claimed > 0) announceCredentialsChanged()
    return claimed
  }

  return { pickFile, readFile, extract, confirm }
}
