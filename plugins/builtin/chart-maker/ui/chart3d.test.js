import { expect, it } from 'vitest'
import { compileSystem } from './expr.js'
import { sampleImplicit2d, findKeyPoints } from './chart.js'
import { buildExplicitMesh, buildCylindricalMesh, buildParametricMesh, buildImplicitMesh } from './chart3d.js'

const BOX = { xMin: -5, xMax: 5, yMin: -5, yMax: 5, zMin: -5, zMax: 5 }

it('meshes explicit 3D saddle z = x^2/a^2 - y^2/b^2 with finite vertices and normals', () => {
  const sys = compileSystem(['z = x^2/a^2 - y^2/b^2', 'a = 1.94', 'b = 2.7'], { mode: '3d' })
  const mesh = buildExplicitMesh(sys.rows[0].fnXY, BOX, 24)
  expect(mesh.positions.length).toBeGreaterThan(1000)
  expect(mesh.normals.length).toBe(mesh.positions.length)
  expect(mesh.positions.every(Number.isFinite)).toBe(true)
  expect(mesh.normals.every(Number.isFinite)).toBe(true)
})

it('meshes cylindrical surface r = 2 {0 <= theta <= 2*pi} around radius 2', () => {
  const sys = compileSystem(['r = 2 {0 <= θ <= 2π}'], { mode: '3d' })
  const mesh = buildCylindricalMesh(sys.rows[0].fnTZ, BOX, sys.rows[0].thetaMin, sys.rows[0].thetaMax, 24, 10)
  expect(mesh.positions.length).toBeGreaterThan(500)
  for (let i = 0; i < mesh.positions.length; i += 3) {
    const r = Math.hypot(mesh.positions[i], mesh.positions[i + 1])
    expect(r).toBeCloseTo(2, 4)
  }
})

it('meshes implicit 3D sphere x^2 + y^2 + z^2 = 4 via Marching Tetrahedra', () => {
  const sys = compileSystem(['x^2 + y^2 + z^2 = 4'], { mode: '3d' })
  const mesh = buildImplicitMesh(sys.rows[0].fnXYZ, BOX, 14)
  expect(mesh.positions.length).toBeGreaterThan(300)
  for (let i = 0; i < mesh.positions.length; i += 3) {
    const r = Math.hypot(mesh.positions[i], mesh.positions[i + 1], mesh.positions[i + 2])
    expect(r).toBeGreaterThan(1.7)
    expect(r).toBeLessThan(2.3)
  }
})

it('meshes parametric 3D torus and samples 2D implicit circle + key points', () => {
  const sys3 = compileSystem(['((3 + cos(v))cos(u), (3 + cos(v))sin(u), sin(v))'], { mode: '3d' })
  const torus = buildParametricMesh(sys3.rows[0].fnUV, 0, Math.PI * 2, 0, Math.PI * 2, 16, 12)
  expect(torus.positions.length).toBeGreaterThan(500)

  const sys2 = compileSystem(['x^2 + y^2 = 4', 'y = x^2 - 1'], { mode: 'scientific' })
  const { segments } = sampleImplicit2d(sys2.rows[0].fnXY, { xMin: -5, xMax: 5, yMin: -5, yMax: 5 }, 32, 32)
  expect(segments.length).toBeGreaterThan(20)

  const kps = findKeyPoints(
    [{ kind: 'explicit', fn: sys2.rows[1].fn, colorIndex: 0 }],
    { xMin: -5, xMax: 5, yMin: -5, yMax: 5 },
  )
  // Expect y-intercept (0, -1) and roots (-1, 0), (1, 0)
  expect(kps.some((p) => Math.abs(p.x - 1) < 0.05 && Math.abs(p.y) < 0.05)).toBe(true)
  expect(kps.some((p) => Math.abs(p.x + 1) < 0.05 && Math.abs(p.y) < 0.05)).toBe(true)
  expect(kps.some((p) => Math.abs(p.x) < 0.05 && Math.abs(p.y + 1) < 0.05)).toBe(true)
})
