import { describe, expect, it } from 'vitest'
import type { PluginCatalogEntry } from '@/types'
import { linkedPlugin } from './pluginLink'

const entry = (plugin_cid: string, plugin_id: string | null) =>
  ({ plugin_cid, plugin_id }) as unknown as PluginCatalogEntry

describe('linkedPlugin', () => {
  const entries = [entry('a', 'did:peer:4zQm#chart-maker'), entry('b', null)]

  it('finds the entry a link names by manifest id', () => {
    expect(linkedPlugin(entries, 'did:peer:4zQm#chart-maker')?.plugin_cid).toBe('a')
    expect(linkedPlugin(entries, ['did:peer:4zQm#chart-maker', 'x'])?.plugin_cid).toBe('a')
  })

  it('ignores missing, empty, unknown and non-string values', () => {
    for (const q of [undefined, null, '', 'did:peer:4zQm#other', 42, []]) {
      expect(linkedPlugin(entries, q)).toBeNull()
    }
  })
})
