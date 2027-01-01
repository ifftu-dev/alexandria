// After two devices pair, each offers the workspaces the other one shows. They
// start ticked between two devices of the same kind, and unticked between a
// phone and a computer. Nothing is added until the person says so.

import { isWorkspaceId, type WorkspaceId } from '@/workspaces/registry'

/** Mirrors `PairedDevice` in `src-tauri/src/p2p/device_sync.rs`. */
export interface PairedDevice {
  platform: string
  workspaces: string[]
}

export interface PairedOffer {
  ids: WorkspaceId[]
  ticked: boolean
}

const isPhone = (platform: string) => platform === 'ios' || platform === 'android'

/** What to offer here after pairing, or `null` when the other device adds nothing new. */
export function pairedOffer(device: PairedDevice, added: readonly WorkspaceId[], thisIsPhone: boolean): PairedOffer | null {
  const ids = device.workspaces.filter(isWorkspaceId).filter((id) => !added.includes(id))
  return ids.length ? { ids, ticked: isPhone(device.platform) === thisIsPhone } : null
}
