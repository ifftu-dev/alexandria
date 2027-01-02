import type { ActivityPlugin, DraftBrief } from '@/types'

/** The part of JSON Schema a plugin guide may use (`alexandria_studio::guides`). */
export interface FieldSchema {
  type: 'object' | 'array' | 'string' | 'integer' | 'number' | 'boolean'
  properties?: Record<string, FieldSchema>
  items?: FieldSchema
  enum?: unknown[]
  minItems?: number
  maxItems?: number
  maxLength?: number
  /** A number that may be left out. */
  optional?: boolean
}

export type FieldValue = string | number | boolean | FieldValue[] | { [name: string]: FieldValue }

/** Lists of option numbers, stored from 0 and shown from 1. */
const POSITIONS = new Set(['correct_indices', 'selected_indices', 'selected', 'orders', 'answers'])
const CODE = new Set(['starter_code', 'source', 'stdin', 'expected_stdout', 'target', 'expression'])

export const shownFrom = (name: string, schema: FieldSchema) => (schema.type === 'integer' && POSITIONS.has(name) ? 1 : 0)
export const isCode = (name: string) => CODE.has(name)
/** Fields an author never fills in: a fixed value, or an item's own id. */
export const isInternal = (name: string, schema: FieldSchema) => name === 'id' || schema.enum?.length === 1
export const isScalar = (schema: FieldSchema) => schema.type !== 'object' && schema.type !== 'array'

/** A new, empty value of this shape, for an added list item. */
export function blank(schema: FieldSchema): FieldValue {
  if (schema.enum?.length) return schema.enum[0] as FieldValue
  switch (schema.type) {
    case 'object':
      return Object.fromEntries(Object.entries(schema.properties ?? {}).map(([name, field]) => [name, name === 'id' ? `item-${crypto.randomUUID().slice(0, 8)}` : blank(field)]))
    case 'array':
      return Array.from({ length: schema.minItems ?? 0 }, () => blank(schema.items ?? { type: 'string' }))
    case 'string': return ''
    case 'boolean': return false
    default: return 0
  }
}

/** The translation key of an activity's name, `mcq/choice` as `mcq_choice`. */
export const activityKey = (activity: string) => activity.replace(/[^a-z0-9]+/gi, '_')

/** `starter_code` as "Starter code", for a field no translation names. */
export function plainName(name: string): string {
  const words = name.replace(/_/g, ' ').trim()
  return words.charAt(0).toUpperCase() + words.slice(1)
}

export type WriteBrief = Extract<DraftBrief, { step: 'write' }>
export type { ActivityPlugin }
