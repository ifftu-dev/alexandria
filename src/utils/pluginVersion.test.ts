import { describe, expect, it } from 'vitest'
import { compareVersions, newestPerPlugin } from './pluginVersion'
import type { InstalledPlugin } from '@/types'

function installed(plugin_id: string, version: string): InstalledPlugin {
  return {
    plugin_cid: `${plugin_id}@${version}`,
    plugin_id,
    name: plugin_id,
    version,
    author_did: 'did:peer:4zQm',
    install_path: '/p',
    source: 'builtin',
    manifest_json: '{}',
    installed_at: '',
    enabled: true,
  }
}

describe('pluginVersion', () => {
  it('orders versions numerically, not as text', () => {
    expect(compareVersions('1.10.0', '1.9.0')).toBeGreaterThan(0)
    expect(compareVersions('0.1.1', '0.1.1')).toBe(0)
    expect(compareVersions('2.0.0', '10.0.0')).toBeLessThan(0)
  })

  it('lists each plugin once, at its newest installed version', () => {
    const list = newestPerPlugin([
      installed('did:peer:4zQm#editor', '1.2.0'),
      installed('did:peer:4zQm#editor', '1.10.0'),
      installed('did:peer:4zQm#mcq', '1.0.0'),
    ])
    expect(list.map(p => `${p.plugin_id} ${p.version}`)).toEqual([
      'did:peer:4zQm#editor 1.10.0',
      'did:peer:4zQm#mcq 1.0.0',
    ])
  })
})
