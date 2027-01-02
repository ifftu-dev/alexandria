import { translateIn } from '@/i18n'
import { loadLocaleMessages } from '@/i18n/loadLocale'
import { DEFAULT_LOCALE, isAppLocale } from '@/locales/meta'
import type { CreditText } from '@/media-studio/endcard'
import type { MadeWith } from '@/types'

/**
 * The credit drawn into a video, in the video's own language. People are named
 * for what they did, and AI for what it did, line by line.
 */
export async function creditText(made: readonly MadeWith[], author: string | null, language: string): Promise<CreditText> {
  const base = language.split('-')[0]
  const locale = isAppLocale(base) ? base : DEFAULT_LOCALE
  await loadLocaleMessages(locale)
  const say = (key: string, named: Record<string, string> = {}) => translateIn(locale, key, named)
  const name = author?.trim() || say('credits.video.instructor')
  const line = (part: 'words' | 'pictures' | 'voice', person: string) => {
    const ai = made.find(entry => entry.part === part)
    const value = !ai ? person : say(ai.by === 'ai' ? 'credits.video.ai' : 'credits.video.aiEdited', { model: ai.model, name })
    return { label: say(`credits.video.${part}`), value }
  }
  return {
    notice: made.length ? say('credits.ai.label') : '',
    heading: say('credits.video.heading'),
    lines: [line('words', name), line('pictures', say('credits.video.drawn', { name })), line('voice', name)],
  }
}
