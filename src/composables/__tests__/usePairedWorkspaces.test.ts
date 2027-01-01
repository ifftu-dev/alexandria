import { describe, expect, it } from 'vitest'
import { pairedOffer } from '../usePairedWorkspaces'

describe('workspaces offered after pairing', () => {
  it.each([
    ['macos', false, true],
    ['windows', false, true],
    ['android', true, true],
    ['ios', false, false],
    ['linux', true, false],
  ])('from %s, on a phone: %s, starts ticked: %s', (platform, thisIsPhone, ticked) => {
    expect(pairedOffer({ platform, workspaces: ['teach'] }, ['learn'], thisIsPhone)).toEqual({ ids: ['teach'], ticked })
  })

  it('offers only what is missing here and known to this build', () => {
    const device = { platform: 'macos', workspaces: ['teach', 'research', 'hiring'] }
    expect(pairedOffer(device, ['learn', 'teach'], false)?.ids).toEqual(['hiring'])
    expect(pairedOffer(device, ['learn', 'teach', 'hiring'], false)).toBeNull()
  })
})
