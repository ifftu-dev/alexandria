import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'

const account = vi.hoisted(() => ({ instructor: false, parent: false, staff: 0 }))
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({
    isInstructor: ref(account.instructor),
    isParent: ref(account.parent),
    staffCourses: ref(Array.from({ length: account.staff }, (_, i) => ({ course_id: `c${i}` }))),
  }),
}))

import router from './index'
import { hasRouteRight } from './routeRights'
import { NAV_DESTINATIONS } from '@/composables/useNavigationLayout'
import { WORKSPACE_IDS, WORKSPACES } from '@/workspaces/registry'

const routes = router.getRoutes().filter((route) => !route.redirect)
const meta = (path: string) => router.resolve(path).meta

beforeEach(() => Object.assign(account, { instructor: false, parent: false, staff: 0 }))

describe('route owners', () => {
  it('gives every route an owner and every menu entry the owner of its screen', () => {
    for (const route of routes) expect([...WORKSPACE_IDS, 'core'], route.path).toContain(route.meta.workspace)
    for (const destination of NAV_DESTINATIONS) {
      const target = meta(destination.path)
      expect(target.workspace, destination.id).toBe(destination.workspace)
      expect(target.alsoIn ?? [], destination.id).toEqual(expect.arrayContaining([...(destination.alsoIn ?? [])]))
    }
  })

  it('opens every menu entry, tab and start page of a workspace without leaving it', () => {
    for (const id of WORKSPACE_IDS) {
      const { menu, tabs, start } = WORKSPACES[id]
      const paths = [...menu, ...tabs].map((entry) => NAV_DESTINATIONS.find((d) => d.id === entry)!.path)
      for (const path of [...paths, start]) {
        const target = meta(path)
        expect([target.workspace, ...(target.alsoIn ?? [])], `${id}: ${path}`).toContain(id)
      }
    }
  })
})

describe('what each screen needs', () => {
  it('asks for a right on every teaching and family screen and nowhere else', () => {
    for (const route of routes) {
      const owned = route.meta.workspace === 'teach' || route.meta.workspace === 'family'
      expect(Boolean(route.meta.right), route.path).toBe(owned)
    }
  })

  // Nothing here reads a workspace: the account alone decides.
  it.each(routes.filter((route) => route.meta.right).map((route) => [route.path, route.meta.right!] as const))('%s', (_path, right) => {
    expect(hasRouteRight(right)).toBe(false)
    Object.assign(account, { instructor: right !== 'family', parent: right === 'family' })
    expect(hasRouteRight(right)).toBe(true)
    Object.assign(account, { instructor: right === 'family', parent: right !== 'family' })
    expect(hasRouteRight(right)).toBe(false)
  })

  it('lets course staff into the screens they help with, and not the author screens', () => {
    account.staff = 1
    expect(hasRouteRight('teach')).toBe(true)
    expect(hasRouteRight('author')).toBe(false)
  })

  it('opens interviews and panel rooms to anyone entitled to them', () => {
    for (const path of ['/interviews', '/panel/p1', '/interview-call/i1']) {
      expect(router.resolve(path).matched.length, path).toBeGreaterThan(0)
      expect(hasRouteRight(meta(path).right), path).toBe(true)
    }
  })
})
