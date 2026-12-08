import { describe, expect, it } from 'vitest'
import router from '@/router'

// `router.resolve` matches a path without navigating, so these assert route
// matching alone and never run the access guard.
describe('unmatched routes', () => {
  it('sends an arbitrary unknown path to the not-found page', () => {
    expect(router.resolve('/no/such/page').name).toBe('not-found')
  })

  it('does not shadow the routes that do exist', () => {
    expect(router.resolve('/home').name).toBe('home')
    expect(router.resolve('/settings').name).toBe('settings')
    expect(router.resolve('/dashboard/sentinel').name).toBe('dashboard-sentinel')
  })
})
