import type { FieldSchema } from '../drafts/activityFields'
import { LOOKS, MOODS, PLACES, WEATHERS, type LayoutId, type Picture } from '@/media-studio/model'

const text = (maxLength: number): FieldSchema => ({ type: 'string', maxLength })
const many = (minItems: number, maxItems: number, items: FieldSchema): FieldSchema => ({ type: 'array', minItems, maxItems, items })
const one = (properties: Record<string, FieldSchema>): FieldSchema => ({ type: 'object', properties })
const at: FieldSchema = { type: 'integer', optional: true }
const number: FieldSchema = { type: 'number' }

/** What an author fills in for each picture. Limits match `readPlan`. */
export const PICTURE_FIELDS: Record<LayoutId, FieldSchema> = {
  title: one({ heading: text(90), detail: text(140) }),
  story: one({
    place: { type: 'string', enum: [...PLACES] },
    weather: { type: 'string', enum: [...WEATHERS] },
    sign: text(28),
    people: many(1, 3, one({
      name: text(20), look: { type: 'string', enum: [...LOOKS] }, mood: { type: 'string', enum: [...MOODS] }, says: text(90), at,
    })),
  }),
  steps: one({ heading: text(90), items: many(2, 5, one({ label: text(40), detail: text(80), at })) }),
  compare: one({ heading: text(90), sides: many(2, 2, one({ title: text(40), points: many(1, 4, text(70)), at })) }),
  bars: one({
    heading: text(90), prefix: text(4), suffix: text(12), series: many(1, 3, text(24)),
    groups: many(1, 6, one({ label: text(28), values: many(1, 3, number), at })),
  }),
  formula: one({ heading: text(90), lines: many(1, 4, one({ left: text(48), right: text(24), at })) }),
  schedule: one({
    heading: text(90), unit: text(12),
    tasks: many(1, 6, one({ label: text(28), start: number, length: number, critical: { type: 'boolean' }, at })),
  }),
  decision: one({ question: text(90), branches: many(2, 3, one({ answer: text(20), outcome: text(80), at })) }),
  question: one({ prompt: text(120), options: many(0, 4, text(70)) }),
}

/** Gives every group one value for each series, as bars need. */
export function settle(picture: Picture): Picture {
  if (picture.layout !== 'bars') return picture
  return { ...picture, groups: picture.groups.map(group => ({ ...group, values: picture.series.map((_, i) => group.values[i] ?? 0) })) }
}
