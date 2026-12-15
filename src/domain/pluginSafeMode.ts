/**
 * Pure domain policy for plugin safe mode and capability grant posture.
 *
 * Keeps the existing plugin sandbox intact and grants zero new credential
 * authority: safe mode only tightens execution by pausing non-builtin
 * (community) plugins and blocking new capability grants on this device.
 */

import type {
  InstalledPlugin,
  PluginCapability,
  PluginPermissionRecord,
  PluginPermissionScope,
} from '@/types'

export interface PluginPermissionSummary {
  readonly totalPlugins: number
  readonly communityPlugins: number
  readonly activeGrants: number
}

export interface RevocablePluginGrant {
  readonly pluginId: string
  readonly capability: PluginCapability
}

/**
 * Built-in plugins stay available in safe mode; community / third-party plugins
 * are paused on this device until safe mode is turned off.
 */
export function isCommunityPlugin(plugin: Pick<InstalledPlugin, 'source'>): boolean {
  return plugin.source !== 'builtin'
}

export function isPluginBlockedBySafeMode(
  plugin: Pick<InstalledPlugin, 'source'>,
  safeMode: boolean,
): boolean {
  return safeMode && isCommunityPlugin(plugin)
}

/**
 * Resolve the effective grant scope when the user approves a capability request.
 * If persistent grants are disabled, `'always'` is downgraded to `'session'`
 * so no durable grant is written to the database.
 */
export function effectivePermissionScope(
  requested: PluginPermissionScope,
  allowPersistentGrants: boolean,
): PluginPermissionScope {
  if (!allowPersistentGrants && requested === 'always') {
    return 'session'
  }
  return requested
}

/**
 * Deduplicate `(plugin_id, capability)` grants across installed versions so a
 * bulk revoke issues one IPC call per unique grant.
 */
export function collectRevocableGrants(
  plugins: readonly Pick<InstalledPlugin, 'plugin_cid' | 'plugin_id'>[],
  permissionsByCid: Readonly<Record<string, readonly PluginPermissionRecord[] | undefined>>,
): RevocablePluginGrant[] {
  const seen = new Set<string>()
  const out: RevocablePluginGrant[] = []
  for (const plugin of plugins) {
    const records = permissionsByCid[plugin.plugin_cid] ?? []
    for (const record of records) {
      const key = `${plugin.plugin_id}\0${record.capability}`
      if (seen.has(key)) continue
      seen.add(key)
      out.push({ pluginId: plugin.plugin_id, capability: record.capability })
    }
  }
  return out
}

export function summarizePluginPermissions(
  plugins: readonly Pick<InstalledPlugin, 'plugin_cid' | 'plugin_id' | 'source'>[],
  permissionsByCid: Readonly<Record<string, readonly PluginPermissionRecord[] | undefined>>,
): PluginPermissionSummary {
  const communityPlugins = plugins.filter((p) => isCommunityPlugin(p)).length
  const activeGrants = collectRevocableGrants(plugins, permissionsByCid).length
  return {
    totalPlugins: plugins.length,
    communityPlugins,
    activeGrants,
  }
}
