// The pictures both screens show while a guardian link is made. Keys come
// from the backend (`guardian_activation::PICTURES`); words are translated
// under `guardian.activation.pictures`.
export const ACTIVATION_PICTURES: Record<string, string> = {
  fox: '🦊', moon: '🌙', apple: '🍎', star: '⭐', fish: '🐟', tree: '🌳', boat: '⛵', kite: '🪁',
  bell: '🔔', leaf: '🍃', sun: '☀️', cake: '🎂', drum: '🥁', frog: '🐸', owl: '🦉', key: '🔑',
  shell: '🐚', rocket: '🚀', snail: '🐌', cloud: '☁️', house: '🏠', whale: '🐋', flower: '🌼', bee: '🐝',
  car: '🚗', hat: '🎩', book: '📖', lion: '🦁', duck: '🦆', pear: '🍐', train: '🚆', ball: '⚽',
}

/** A pasted invite code, read far enough to name the child (never by DID),
 *  or null when it is not a code from Alexandria. */
export function readInvite(code: string): { name: string | null } | null {
  try {
    const encoded = code.trim().replace(/-/g, '+').replace(/_/g, '/')
    const bytes = Uint8Array.from(atob(encoded), char => char.charCodeAt(0))
    const invite: unknown = JSON.parse(new TextDecoder().decode(bytes))
    if (!invite || typeof invite !== 'object' || !('child_did' in invite)) return null
    const raw = 'display_name' in invite && typeof invite.display_name === 'string' ? invite.display_name.trim() : ''
    return { name: raw && !raw.startsWith('did:') ? raw : null }
  } catch {
    return null
  }
}
