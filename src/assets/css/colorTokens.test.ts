// @vitest-environment node
import { readFileSync } from 'node:fs'
import { expect, test } from 'vitest'
import { ATLAS_PALETTE_SIZE } from '@/components/skills/atlasPresentation'

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8')
const block = (css: string, selector: string) => css.match(new RegExp(`^${selector} \\{([\\s\\S]*?)^\\}`, 'm'))?.[1] ?? ''

test('the atlas field palette is a design token with light and dark values', () => {
  const css = read('./main.css')
  for (const theme of [block(css, ':root'), block(css, '\\.dark')]) {
    for (let slot = 0; slot < ATLAS_PALETTE_SIZE; slot++) expect(theme).toMatch(new RegExp(`--atlas-field-${slot}:`))
    expect(theme).not.toMatch(new RegExp(`--atlas-field-${ATLAS_PALETTE_SIZE}:`))
  }
})

test('every bundled subject field has a colour of its own', () => {
  const fields = JSON.parse(read('../../../bootstrap/public_taxonomy.json')).subject_fields as { atlas_slot: number }[]
  // Adding a bundled field beyond the palette means adding a light and dark colour first.
  expect(fields.length).toBeLessThanOrEqual(ATLAS_PALETTE_SIZE)
  expect(new Set(fields.map(field => field.atlas_slot % ATLAS_PALETTE_SIZE)).size).toBe(fields.length)
})
