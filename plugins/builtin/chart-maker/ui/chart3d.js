// Chart Maker's zero-dependency 3D WebGL renderer.
//
// Lazily loaded only when 3D mode is active. Disposes all WebGL buffers,
// shaders, and loses the context in `destroy()` to respect iOS WKWebView
// WebGL context limits.
//
// Features:
//   - Explicit 3D surfaces: z = f(x, y)
//   - Cylindrical surfaces: r = f(theta, z) with {theta_min <= theta <= theta_max}
//   - Parametric surfaces:  (x(u, v), y(u, v), z(u, v))
//   - Implicit 3D surfaces: F(x, y, z) = 0 via pure-JS Marching Tetrahedra
//     (compact, ambiguity-free, adaptive coarse/fine resolution on slider drag)
//   - 3D curves, points, vectors, target challenge markers, and z = c slice plane
//   - Fragment-shader bounding-cube clipping (razor-sharp cube faces) +
//     surface gridlines & contour lines + two-sided hemisphere/Phong shading
//   - Orbit, pan, zoom gestures + Home/XY/XZ/YZ camera presets + Perspective/Ortho

const PALETTE = [
  [0.24, 0.45, 0.92], // indigo/blue
  [0.86, 0.28, 0.28], // red
  [0.16, 0.68, 0.42], // emerald
  [0.88, 0.56, 0.12], // amber (target)
  [0.58, 0.34, 0.92], // violet
  [0.08, 0.68, 0.72], // teal
  [0.88, 0.32, 0.62], // pink
]

export function hexToRgb(hex, fallback) {
  if (!hex || typeof hex !== 'string') return fallback
  const m = hex.trim().match(/^#([0-9a-f]{6})$/i)
  if (!m) return fallback
  const n = parseInt(m[1], 16)
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255]
}

// ── Pure-JS mesh builders (exported for unit tests!) ────────────────────────

/** Push a triangle with flat/smooth normals into flat Float32 arrays. */
function pushTri(pos, norm, ax, ay, az, bx, by, bz, cx, cy, cz, nA, nB, nC) {
  if (!nA) {
    const ux = bx - ax
    const uy = by - ay
    const uz = bz - az
    const vx = cx - ax
    const vy = cy - ay
    const vz = cz - az
    let nx = uy * vz - uz * vy
    let ny = uz * vx - ux * vz
    let nz = ux * vy - uy * vx
    const len = Math.hypot(nx, ny, nz) || 1
    nx /= len
    ny /= len
    nz /= len
    nA = nB = nC = [nx, ny, nz]
  }
  pos.push(ax, ay, az, bx, by, bz, cx, cy, cz)
  norm.push(nA[0], nA[1], nA[2], nB[0], nB[1], nB[2], nC[0], nC[1], nC[2])
}

/** Build triangle mesh for explicit z = f(x, y) clipped smoothly in shader. */
export function buildExplicitMesh(fnXY, bounds, res = 60) {
  const { xMin, xMax, yMin, yMax, zMin, zMax } = bounds
  const dx = (xMax - xMin) / res
  const dy = (yMax - yMin) / res
  const zSpan = Math.max(1, zMax - zMin)
  const maxJump = zSpan * 2.5
  const verts = new Float64Array((res + 1) * (res + 1))

  for (let j = 0; j <= res; j++) {
    const y = yMin + j * dy
    for (let i = 0; i <= res; i++) {
      const x = xMin + i * dx
      let z
      try {
        z = fnXY(x, y)
      } catch {
        z = NaN
      }
      verts[j * (res + 1) + i] = Number.isFinite(z) && Math.abs(z) < zSpan * 25 ? z : NaN
    }
  }

  // Finite-difference vertex normals
  const normalAt = (i, j) => {
    const idx = j * (res + 1) + i
    const zc = verts[idx]
    const zl = i > 0 && Number.isFinite(verts[idx - 1]) ? verts[idx - 1] : zc
    const zr = i < res && Number.isFinite(verts[idx + 1]) ? verts[idx + 1] : zc
    const zd = j > 0 && Number.isFinite(verts[idx - (res + 1)]) ? verts[idx - (res + 1)] : zc
    const zu = j < res && Number.isFinite(verts[idx + (res + 1)]) ? verts[idx + (res + 1)] : zc
    const dzdx = (zr - zl) / ((i > 0 && i < res ? 2 : 1) * dx)
    const dzdy = (zu - zd) / ((j > 0 && j < res ? 2 : 1) * dy)
    const len = Math.hypot(-dzdx, -dzdy, 1) || 1
    return [-dzdx / len, -dzdy / len, 1 / len]
  }

  const pos = []
  const norm = []
  for (let j = 0; j < res; j++) {
    const y0 = yMin + j * dy
    const y1 = y0 + dy
    for (let i = 0; i < res; i++) {
      const x0 = xMin + i * dx
      const x1 = x0 + dx
      const i00 = j * (res + 1) + i
      const z00 = verts[i00]
      const z10 = verts[i00 + 1]
      const z11 = verts[i00 + res + 2]
      const z01 = verts[i00 + res + 1]
      if (!Number.isFinite(z00) || !Number.isFinite(z10) || !Number.isFinite(z11) || !Number.isFinite(z01)) {
        continue
      }
      // Skip cells entirely outside the bounding box in Z or with poles/jumps
      const lo = Math.min(z00, z10, z11, z01)
      const hi = Math.max(z00, z10, z11, z01)
      if (hi < zMin - 0.5 || lo > zMax + 0.5 || hi - lo > maxJump) continue
      const n00 = normalAt(i, j)
      const n10 = normalAt(i + 1, j)
      const n11 = normalAt(i + 1, j + 1)
      const n01 = normalAt(i, j + 1)
      pushTri(pos, norm, x0, y0, z00, x1, y0, z10, x1, y1, z11, n00, n10, n11)
      pushTri(pos, norm, x0, y0, z00, x1, y1, z11, x0, y1, z01, n00, n11, n01)
    }
  }
  return { positions: new Float32Array(pos), normals: new Float32Array(norm) }
}

/** Build triangle mesh for cylindrical surface r = f(theta, z). */
export function buildCylindricalMesh(fnTZ, bounds, thetaMin = 0, thetaMax = Math.PI * 2, resT = 64, resZ = 32) {
  const zMin = bounds.zMin
  const zMax = bounds.zMax
  const dt = (thetaMax - thetaMin) / resT
  const dz = (zMax - zMin) / resZ
  const pts = new Array((resT + 1) * (resZ + 1))

  for (let j = 0; j <= resZ; j++) {
    const z = zMin + j * dz
    for (let i = 0; i <= resT; i++) {
      const th = thetaMin + i * dt
      let r
      try {
        r = fnTZ(th, z)
      } catch {
        r = NaN
      }
      pts[j * (resT + 1) + i] = Number.isFinite(r) ? [r * Math.cos(th), r * Math.sin(th), z] : null
    }
  }

  const pos = []
  const norm = []
  for (let j = 0; j < resZ; j++) {
    for (let i = 0; i < resT; i++) {
      const k = j * (resT + 1) + i
      const a = pts[k]
      const b = pts[k + 1]
      const c = pts[k + resT + 2]
      const d = pts[k + resT + 1]
      if (!a || !b || !c || !d) continue
      pushTri(pos, norm, a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2])
      pushTri(pos, norm, a[0], a[1], a[2], c[0], c[1], c[2], d[0], d[1], d[2])
    }
  }
  return { positions: new Float32Array(pos), normals: new Float32Array(norm) }
}

/** Build triangle mesh for parametric surface (x(u, v), y(u, v), z(u, v)). */
export function buildParametricMesh(fnUV, uMin, uMax, vMin, vMax, resU = 48, resV = 48) {
  const du = (uMax - uMin) / resU
  const dv = (vMax - vMin) / resV
  const pts = new Array((resU + 1) * (resV + 1))
  for (let j = 0; j <= resV; j++) {
    const v = vMin + j * dv
    for (let i = 0; i <= resU; i++) {
      const u = uMin + i * du
      let p
      try {
        p = fnUV(u, v)
      } catch {
        p = null
      }
      pts[j * (resU + 1) + i] =
        p && Number.isFinite(p[0]) && Number.isFinite(p[1]) && Number.isFinite(p[2]) ? p : null
    }
  }
  const pos = []
  const norm = []
  for (let j = 0; j < resV; j++) {
    for (let i = 0; i < resU; i++) {
      const k = j * (resU + 1) + i
      const a = pts[k]
      const b = pts[k + 1]
      const c = pts[k + resU + 2]
      const d = pts[k + resU + 1]
      if (!a || !b || !c || !d) continue
      pushTri(pos, norm, a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2])
      pushTri(pos, norm, a[0], a[1], a[2], c[0], c[1], c[2], d[0], d[1], d[2])
    }
  }
  return { positions: new Float32Array(pos), normals: new Float32Array(norm) }
}

// 6-tetrahedron decomposition of a cube (Marching Tetrahedra — zero topological
// ambiguity and tiny code footprint compared to a 256-entry Marching Cubes table).
const CUBE_TETS = [
  [0, 5, 1, 6],
  [0, 1, 2, 6],
  [0, 2, 3, 6],
  [0, 3, 7, 6],
  [0, 7, 4, 6],
  [0, 4, 5, 6],
]

/** Build triangle mesh for general implicit 3D surface F(x, y, z) = 0 (spheres, hyperboloids, planes). */
export function buildImplicitMesh(fnXYZ, bounds, res = 22) {
  const { xMin, xMax, yMin, yMax, zMin, zMax } = bounds
  const dx = (xMax - xMin) / res
  const dy = (yMax - yMin) / res
  const dz = (zMax - zMin) / res
  const stride = res + 1
  const slice = stride * stride
  const field = new Float64Array(stride * slice)

  for (let k = 0; k <= res; k++) {
    const z = zMin + k * dz
    for (let j = 0; j <= res; j++) {
      const y = yMin + j * dy
      for (let i = 0; i <= res; i++) {
        const x = xMin + i * dx
        let v
        try {
          v = fnXYZ(x, y, z)
        } catch {
          v = NaN
        }
        field[k * slice + j * stride + i] = Number.isFinite(v) ? v : NaN
      }
    }
  }

  const gradNormal = (x, y, z) => {
    const hx = dx * 0.25
    const hy = dy * 0.25
    const hz = dz * 0.25
    const gx = fnXYZ(x + hx, y, z) - fnXYZ(x - hx, y, z)
    const gy = fnXYZ(x, y + hy, z) - fnXYZ(x, y - hy, z)
    const gz = fnXYZ(x, y, z + hz) - fnXYZ(x, y, z - hz)
    const len = Math.hypot(gx, gy, gz)
    if (!Number.isFinite(len) || len < 1e-10) return [0, 0, 1]
    return [gx / len, gy / len, gz / len]
  }

  const interp = (pa, pb, va, vb) => {
    const denom = vb - va
    const t = Math.abs(denom) < 1e-12 ? 0.5 : Math.max(0, Math.min(1, -va / denom))
    return [pa[0] + t * (pb[0] - pa[0]), pa[1] + t * (pb[1] - pa[1]), pa[2] + t * (pb[2] - pa[2])]
  }

  const pos = []
  const norm = []

  const emitTet = (p, v) => {
    const neg = []
    const posI = []
    for (let m = 0; m < 4; m++) {
      if (v[m] < 0) neg.push(m)
      else posI.push(m)
    }
    if (neg.length === 0 || posI.length === 0) return
    if (neg.length === 1 || posI.length === 1) {
      const a = neg.length === 1 ? neg[0] : posI[0]
      const others = neg.length === 1 ? posI : neg
      const q0 = interp(p[a], p[others[0]], v[a], v[others[0]])
      const q1 = interp(p[a], p[others[1]], v[a], v[others[1]])
      const q2 = interp(p[a], p[others[2]], v[a], v[others[2]])
      pushTri(
        pos,
        norm,
        q0[0], q0[1], q0[2],
        q1[0], q1[1], q1[2],
        q2[0], q2[1], q2[2],
        gradNormal(q0[0], q0[1], q0[2]),
        gradNormal(q1[0], q1[1], q1[2]),
        gradNormal(q2[0], q2[1], q2[2]),
      )
    } else {
      // 2 vs 2 -> quad split into 2 triangles
      const [a0, a1] = neg
      const [b0, b1] = posI
      const q0 = interp(p[a0], p[b0], v[a0], v[b0])
      const q1 = interp(p[a0], p[b1], v[a0], v[b1])
      const q2 = interp(p[a1], p[b1], v[a1], v[b1])
      const q3 = interp(p[a1], p[b0], v[a1], v[b0])
      const n0 = gradNormal(q0[0], q0[1], q0[2])
      const n1 = gradNormal(q1[0], q1[1], q1[2])
      const n2 = gradNormal(q2[0], q2[1], q2[2])
      const n3 = gradNormal(q3[0], q3[1], q3[2])
      pushTri(pos, norm, q0[0], q0[1], q0[2], q1[0], q1[1], q1[2], q2[0], q2[1], q2[2], n0, n1, n2)
      pushTri(pos, norm, q0[0], q0[1], q0[2], q2[0], q2[1], q2[2], q3[0], q3[1], q3[2], n0, n2, n3)
    }
  }

  for (let k = 0; k < res; k++) {
    const z0 = zMin + k * dz
    const z1 = z0 + dz
    for (let j = 0; j < res; j++) {
      const y0 = yMin + j * dy
      const y1 = y0 + dy
      for (let i = 0; i < res; i++) {
        const x0 = xMin + i * dx
        const x1 = x0 + dx
        const base = k * slice + j * stride + i
        const cv = [
          field[base],
          field[base + 1],
          field[base + stride + 1],
          field[base + stride],
          field[base + slice],
          field[base + slice + 1],
          field[base + slice + stride + 1],
          field[base + slice + stride],
        ]
        if (cv.some((val) => Number.isNaN(val))) continue
        const allNeg = cv.every((val) => val < 0)
        const allPos = cv.every((val) => val >= 0)
        if (allNeg || allPos) continue
        const cp = [
          [x0, y0, z0],
          [x1, y0, z0],
          [x1, y1, z0],
          [x0, y1, z0],
          [x0, y0, z1],
          [x1, y0, z1],
          [x1, y1, z1],
          [x0, y1, z1],
        ]
        for (const tet of CUBE_TETS) {
          emitTet(
            [cp[tet[0]], cp[tet[1]], cp[tet[2]], cp[tet[3]]],
            [cv[tet[0]], cv[tet[1]], cv[tet[2]], cv[tet[3]]],
          )
        }
      }
    }
  }
  return { positions: new Float32Array(pos), normals: new Float32Array(norm) }
}

// ── Matrix math (4x4 column-major) ──────────────────────────────────────────

function mat4Mul(a, b) {
  const o = new Float32Array(16)
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      o[c * 4 + r] =
        a[0 * 4 + r] * b[c * 4 + 0] +
        a[1 * 4 + r] * b[c * 4 + 1] +
        a[2 * 4 + r] * b[c * 4 + 2] +
        a[3 * 4 + r] * b[c * 4 + 3]
    }
  }
  return o
}

function mat4Perspective(fovRad, aspect, near, far) {
  const f = 1 / Math.tan(fovRad / 2)
  const nf = 1 / (near - far)
  return new Float32Array([
    f / aspect, 0, 0, 0,
    0, f, 0, 0,
    0, 0, (far + near) * nf, -1,
    0, 0, 2 * far * near * nf, 0,
  ])
}

function mat4Ortho(halfH, aspect, near, far) {
  const r = halfH * aspect
  const t = halfH
  const nf = 1 / (near - far)
  return new Float32Array([
    1 / r, 0, 0, 0,
    0, 1 / t, 0, 0,
    0, 0, 2 * nf, 0,
    0, 0, (far + near) * nf, 1,
  ])
}

function mat4LookAt(eye, target, up) {
  let zx = eye[0] - target[0]
  let zy = eye[1] - target[1]
  let zz = eye[2] - target[2]
  let len = Math.hypot(zx, zy, zz) || 1
  zx /= len; zy /= len; zz /= len

  let xx = up[1] * zz - up[2] * zy
  let xy = up[2] * zx - up[0] * zz
  let xz = up[0] * zy - up[1] * zx
  len = Math.hypot(xx, xy, xz) || 1
  xx /= len; xy /= len; xz /= len

  const yx = zy * xz - zz * xy
  const yy = zz * xx - zx * xz
  const yz = zx * xy - zy * xx

  return new Float32Array([
    xx, yx, zx, 0,
    xy, yy, zy, 0,
    xz, yz, zz, 0,
    -(xx * eye[0] + xy * eye[1] + xz * eye[2]),
    -(yx * eye[0] + yy * eye[1] + yz * eye[2]),
    -(zx * eye[0] + zy * eye[1] + zz * eye[2]),
    1,
  ])
}

function projectPoint(mvp, x, y, z, width, height) {
  const cx = mvp[0] * x + mvp[4] * y + mvp[8] * z + mvp[12]
  const cy = mvp[1] * x + mvp[5] * y + mvp[9] * z + mvp[13]
  const cz = mvp[2] * x + mvp[6] * y + mvp[10] * z + mvp[14]
  const cw = mvp[3] * x + mvp[7] * y + mvp[11] * z + mvp[15]
  if (cw <= 1e-4) return null
  return [((cx / cw) * 0.5 + 0.5) * width, (0.5 - (cy / cw) * 0.5) * height, cz / cw]
}

// ── WebGL Shaders ───────────────────────────────────────────────────────────

const SURF_VS = `
attribute vec3 aPos;
attribute vec3 aNorm;
uniform mat4 uMvp;
varying vec3 vPos;
varying vec3 vNorm;
void main() {
  vPos = aPos;
  vNorm = aNorm;
  gl_Position = uMvp * vec4(aPos, 1.0);
}
`

const SURF_FS = `
precision mediump float;
varying vec3 vPos;
varying vec3 vNorm;
uniform vec3 uColor;
uniform float uAlpha;
uniform vec3 uMin;
uniform vec3 uMax;
uniform float uGridStep;
uniform float uShowGrid;
uniform float uShowContours;
void main() {
  if (vPos.x < uMin.x || vPos.x > uMax.x ||
      vPos.y < uMin.y || vPos.y > uMax.y ||
      vPos.z < uMin.z || vPos.z > uMax.z) {
    discard;
  }
  vec3 n = normalize(vNorm);
  if (!gl_FrontFacing) n = -n;
  vec3 l1 = normalize(vec3(0.55, 0.45, 0.78));
  vec3 l2 = normalize(vec3(-0.6, -0.35, 0.4));
  float d1 = max(dot(n, l1), 0.0);
  float d2 = max(dot(n, l2), 0.0);
  float hemi = 0.5 + 0.5 * n.z;
  vec3 base = uColor * (0.38 + 0.48 * d1 + 0.16 * d2 + 0.12 * hemi);
  if (!gl_FrontFacing) base *= 0.86;

  if (uShowGrid > 0.5 && uGridStep > 0.0) {
    float gx = abs(fract(vPos.x / uGridStep + 0.5) - 0.5);
    float gy = abs(fract(vPos.y / uGridStep + 0.5) - 0.5);
    if (gx < 0.025 || gy < 0.025) base = mix(base, vec3(0.06, 0.08, 0.12), 0.22);
  }
  if (uShowContours > 0.5 && uGridStep > 0.0) {
    float gz = abs(fract(vPos.z / uGridStep + 0.5) - 0.5);
    if (gz < 0.03) base = mix(base, vec3(1.0), 0.32);
  }
  gl_FragColor = vec4(base, uAlpha);
}
`

const LINE_VS = `
attribute vec3 aPos;
uniform mat4 uMvp;
void main() {
  gl_Position = uMvp * vec4(aPos, 1.0);
}
`

const LINE_FS = `
precision mediump float;
uniform vec4 uColor;
void main() {
  gl_FragColor = uColor;
}
`

function compileShader(gl, type, src) {
  const s = gl.createShader(type)
  gl.shaderSource(s, src)
  gl.compileShader(s)
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(s)
    gl.deleteShader(s)
    throw new Error(`shader compile failed: ${log}`)
  }
  return s
}

function linkProgram(gl, vsSrc, fsSrc) {
  const vs = compileShader(gl, gl.VERTEX_SHADER, vsSrc)
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, fsSrc)
  const p = gl.createProgram()
  gl.attachShader(p, vs)
  gl.attachShader(p, fs)
  gl.linkProgram(p)
  gl.deleteShader(vs)
  gl.deleteShader(fs)
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
    const log = gl.getProgramInfoLog(p)
    gl.deleteProgram(p)
    throw new Error(`program link failed: ${log}`)
  }
  return p
}

// ── Public createChart3D factory ────────────────────────────────────────────

export function createChart3D(container, options = {}) {
  const glCanvas = document.createElement('canvas')
  const hudCanvas = document.createElement('canvas')
  glCanvas.className = 'chart3d-gl'
  hudCanvas.className = 'chart3d-hud'
  container.append(glCanvas, hudCanvas)

  const gl = glCanvas.getContext('webgl', { antialias: true, alpha: true, preserveDrawingBuffer: true })
  const hud = hudCanvas.getContext('2d')

  let bounds = {
    xMin: options.bounds?.xMin ?? -5,
    xMax: options.bounds?.xMax ?? 5,
    yMin: options.bounds?.yMin ?? -5,
    yMax: options.bounds?.yMax ?? 5,
    zMin: options.bounds?.zMin ?? -5,
    zMax: options.bounds?.zMax ?? 5,
  }
  let yaw = -Math.PI * 0.25
  let pitch = 0.58
  let distance = 18
  let ortho = false
  let showGrid = true
  let showContours = false
  let sliceZ = null // number | null
  let items = []
  let targetPoints = []
  let meshes = [] // [{ posBuf, normBuf, count, color, alpha }]
  let curves3d = [] // [{ posBuf, count, color }]
  let points3d = [] // [{ pt, color, vector }]
  let pending = 0
  let disposed = false

  let surfProg = null
  let lineProg = null
  let boxBuf = null
  let boxCount = 0
  let axisBufs = []

  if (gl) {
    surfProg = linkProgram(gl, SURF_VS, SURF_FS)
    lineProg = linkProgram(gl, LINE_VS, LINE_FS)
    buildBoxBuffers()
  }

  function buildBoxBuffers() {
    if (!gl) return
    if (boxBuf) gl.deleteBuffer(boxBuf)
    for (const a of axisBufs) gl.deleteBuffer(a.buf)
    axisBufs = []

    const { xMin, xMax, yMin, yMax, zMin, zMax } = bounds
    const edges = [
      // bottom square
      xMin, yMin, zMin, xMax, yMin, zMin,
      xMax, yMin, zMin, xMax, yMax, zMin,
      xMax, yMax, zMin, xMin, yMax, zMin,
      xMin, yMax, zMin, xMin, yMin, zMin,
      // top square
      xMin, yMin, zMax, xMax, yMin, zMax,
      xMax, yMin, zMax, xMax, yMax, zMax,
      xMax, yMax, zMax, xMin, yMax, zMax,
      xMin, yMax, zMax, xMin, yMin, zMax,
      // vertical posts
      xMin, yMin, zMin, xMin, yMin, zMax,
      xMax, yMin, zMin, xMax, yMin, zMax,
      xMax, yMax, zMin, xMax, yMax, zMax,
      xMin, yMax, zMin, xMin, yMax, zMax,
    ]
    // Subtle XY floor grid at z = 0 (or zMin if 0 outside)
    const zGrid = zMin <= 0 && zMax >= 0 ? 0 : zMin
    const step = Math.max(1, Math.round((xMax - xMin) / 6))
    for (let x = Math.ceil(xMin / step) * step; x <= xMax; x += step) {
      edges.push(x, yMin, zGrid, x, yMax, zGrid)
    }
    for (let y = Math.ceil(yMin / step) * step; y <= yMax; y += step) {
      edges.push(xMin, y, zGrid, xMax, y, zGrid)
    }

    boxBuf = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, boxBuf)
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(edges), gl.STATIC_DRAW)
    boxCount = edges.length / 3

    // Coloured X (red), Y (green), Z (blue) axes through origin
    const axes = [
      { verts: [xMin, 0, 0, xMax, 0, 0], color: [0.85, 0.28, 0.28, 0.85] },
      { verts: [0, yMin, 0, 0, yMax, 0], color: [0.22, 0.72, 0.42, 0.85] },
      { verts: [0, 0, zMin, 0, 0, zMax], color: [0.28, 0.52, 0.94, 0.85] },
    ]
    for (const ax of axes) {
      const buf = gl.createBuffer()
      gl.bindBuffer(gl.ARRAY_BUFFER, buf)
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(ax.verts), gl.STATIC_DRAW)
      axisBufs.push({ buf, color: ax.color })
    }
  }

  function clearMeshes() {
    if (!gl) return
    for (const m of meshes) {
      gl.deleteBuffer(m.posBuf)
      gl.deleteBuffer(m.normBuf)
    }
    for (const c of curves3d) gl.deleteBuffer(c.posBuf)
    meshes = []
    curves3d = []
    points3d = []
  }

  function rebuildMeshes(dragging = false) {
    clearMeshes()
    const explicitRes = dragging ? 34 : 60
    const cylResT = dragging ? 36 : 64
    const cylResZ = dragging ? 18 : 32
    const paramRes = dragging ? 28 : 48
    const impRes = dragging ? 15 : 24

    items.forEach((item, idx) => {
      if (!item || item.hidden) return
      const fallback = PALETTE[(item.colorIndex ?? idx) % PALETTE.length]
      const color = hexToRgb(item.color, fallback)
      const alpha = typeof item.opacity === 'number' ? item.opacity : 0.88

      if (item.kind === 'explicit3d' && typeof item.fnXY === 'function') {
        const mesh = buildExplicitMesh(item.fnXY, bounds, explicitRes)
        uploadMesh(mesh, color, alpha)
      } else if (item.kind === 'cylindrical' && typeof item.fnTZ === 'function') {
        const b = item.zBounds
          ? {
              ...bounds,
              zMin: Number.isFinite(item.zBounds[0]) ? Math.max(bounds.zMin, item.zBounds[0]) : bounds.zMin,
              zMax: Number.isFinite(item.zBounds[1]) ? Math.min(bounds.zMax, item.zBounds[1]) : bounds.zMax,
            }
          : bounds
        const mesh = buildCylindricalMesh(item.fnTZ, b, item.thetaMin ?? 0, item.thetaMax ?? Math.PI * 2, cylResT, cylResZ)
        uploadMesh(mesh, color, alpha)
      } else if (item.kind === 'parametric3d' && typeof item.fnUV === 'function') {
        const mesh = buildParametricMesh(item.fnUV, item.uMin ?? 0, item.uMax ?? Math.PI * 2, item.vMin ?? 0, item.vMax ?? Math.PI * 2, paramRes, paramRes)
        uploadMesh(mesh, color, alpha)
      } else if (item.kind === 'implicit3d' && typeof item.fnXYZ === 'function') {
        const mesh = buildImplicitMesh(item.fnXYZ, bounds, impRes)
        uploadMesh(mesh, color, alpha)
      } else if (item.kind === 'curve3d' && typeof item.fnT === 'function') {
        const tMin = item.tMin ?? -Math.PI * 2
        const tMax = item.tMax ?? Math.PI * 2
        const steps = 220
        const verts = []
        for (let i = 0; i < steps; i++) {
          const a = item.fnT(tMin + ((tMax - tMin) * i) / steps)
          const b = item.fnT(tMin + ((tMax - tMin) * (i + 1)) / steps)
          if (a.every(Number.isFinite) && b.every(Number.isFinite)) {
            verts.push(a[0], a[1], a[2], b[0], b[1], b[2])
          }
        }
        if (gl && verts.length) {
          const posBuf = gl.createBuffer()
          gl.bindBuffer(gl.ARRAY_BUFFER, posBuf)
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(verts), gl.STATIC_DRAW)
          curves3d.push({ posBuf, count: verts.length / 3, color })
        }
      } else if ((item.kind === 'point3d' || item.kind === 'vector3d') && typeof item.evalPoint === 'function') {
        const pt = item.evalPoint()
        if (pt.every(Number.isFinite)) {
          points3d.push({ pt, color, vector: item.kind === 'vector3d' })
        }
      }
    })

    // Optional horizontal z = c slice plane
    if (typeof sliceZ === 'number' && Number.isFinite(sliceZ)) {
      const { xMin, xMax, yMin, yMax } = bounds
      const pos = new Float32Array([
        xMin, yMin, sliceZ, xMax, yMin, sliceZ, xMax, yMax, sliceZ,
        xMin, yMin, sliceZ, xMax, yMax, sliceZ, xMin, yMax, sliceZ,
      ])
      const norm = new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1])
      uploadMesh({ positions: pos, normals: norm }, [0.5, 0.55, 0.65], 0.28)
    }
  }

  function uploadMesh(mesh, color, alpha) {
    if (!gl || !mesh.positions.length) return
    const posBuf = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, posBuf)
    gl.bufferData(gl.ARRAY_BUFFER, mesh.positions, gl.STATIC_DRAW)
    const normBuf = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, normBuf)
    gl.bufferData(gl.ARRAY_BUFFER, mesh.normals, gl.STATIC_DRAW)
    meshes.push({ posBuf, normBuf, count: mesh.positions.length / 3, color, alpha })
  }

  function currentMvp(width, height) {
    const cx = 0.5 * (bounds.xMin + bounds.xMax)
    const cy = 0.5 * (bounds.yMin + bounds.yMax)
    const cz = 0.5 * (bounds.zMin + bounds.zMax)
    const span = Math.max(bounds.xMax - bounds.xMin, bounds.yMax - bounds.yMin, bounds.zMax - bounds.zMin, 1)
    const d = (distance / 10) * span
    const eye = [
      cx + d * Math.cos(pitch) * Math.cos(yaw),
      cy + d * Math.cos(pitch) * Math.sin(yaw),
      cz + d * Math.sin(pitch),
    ]
    const aspect = width / Math.max(1, height)
    const proj = ortho
      ? mat4Ortho(d * 0.42, aspect, 0.1, d * 6)
      : mat4Perspective((40 * Math.PI) / 180, aspect, 0.1, d * 6)
    const view = mat4LookAt(eye, [cx, cy, cz], [0, 0, 1])
    return mat4Mul(proj, view)
  }

  function draw() {
    if (pending && typeof cancelAnimationFrame === 'function') cancelAnimationFrame(pending)
    pending = 0
    if (disposed) return
    const rect = container.getBoundingClientRect()
    const width = Math.max(1, rect.width)
    const height = Math.max(1, rect.height)
    const dpr = window.devicePixelRatio || 1
    const pw = Math.round(width * dpr)
    const ph = Math.round(height * dpr)
    if (glCanvas.width !== pw || glCanvas.height !== ph) {
      glCanvas.width = pw
      glCanvas.height = ph
      hudCanvas.width = pw
      hudCanvas.height = ph
    }

    const mvp = currentMvp(width, height)
    const style = getComputedStyle(container)
    const dark =
      typeof window.matchMedia === 'function' && window.matchMedia('(prefers-color-scheme: dark)').matches
    const textCol = style.getPropertyValue('--dim').trim() || (dark ? '#98a2b3' : '#5b6474')

    if (gl && surfProg && lineProg) {
      gl.viewport(0, 0, pw, ph)
      gl.clearColor(0, 0, 0, 0)
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
      gl.enable(gl.DEPTH_TEST)
      gl.enable(gl.BLEND)
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA)

      // 1. Wireframe cube & axes
      gl.useProgram(lineProg)
      const lPos = gl.getAttribLocation(lineProg, 'aPos')
      gl.uniformMatrix4fv(gl.getUniformLocation(lineProg, 'uMvp'), false, mvp)
      gl.enableVertexAttribArray(lPos)
      gl.bindBuffer(gl.ARRAY_BUFFER, boxBuf)
      gl.vertexAttribPointer(lPos, 3, gl.FLOAT, false, 0, 0)
      gl.uniform4f(gl.getUniformLocation(lineProg, 'uColor'), 0.55, 0.6, 0.68, 0.35)
      gl.drawArrays(gl.LINES, 0, boxCount)

      for (const ax of axisBufs) {
        gl.bindBuffer(gl.ARRAY_BUFFER, ax.buf)
        gl.vertexAttribPointer(lPos, 3, gl.FLOAT, false, 0, 0)
        gl.uniform4f(gl.getUniformLocation(lineProg, 'uColor'), ax.color[0], ax.color[1], ax.color[2], ax.color[3])
        gl.drawArrays(gl.LINES, 0, 2)
      }

      for (const c of curves3d) {
        gl.bindBuffer(gl.ARRAY_BUFFER, c.posBuf)
        gl.vertexAttribPointer(lPos, 3, gl.FLOAT, false, 0, 0)
        gl.uniform4f(gl.getUniformLocation(lineProg, 'uColor'), c.color[0], c.color[1], c.color[2], 1.0)
        gl.drawArrays(gl.LINES, 0, c.count)
      }

      // 2. Opaque surfaces first, then translucent surfaces
      gl.useProgram(surfProg)
      const sPos = gl.getAttribLocation(surfProg, 'aPos')
      const sNorm = gl.getAttribLocation(surfProg, 'aNorm')
      gl.enableVertexAttribArray(sPos)
      gl.enableVertexAttribArray(sNorm)
      gl.uniformMatrix4fv(gl.getUniformLocation(surfProg, 'uMvp'), false, mvp)
      gl.uniform3f(gl.getUniformLocation(surfProg, 'uMin'), bounds.xMin, bounds.yMin, bounds.zMin)
      gl.uniform3f(gl.getUniformLocation(surfProg, 'uMax'), bounds.xMax, bounds.yMax, bounds.zMax)
      const gridStep = Math.max(0.5, Math.round((bounds.xMax - bounds.xMin) / 8))
      gl.uniform1f(gl.getUniformLocation(surfProg, 'uGridStep'), gridStep)
      gl.uniform1f(gl.getUniformLocation(surfProg, 'uShowGrid'), showGrid ? 1 : 0)
      gl.uniform1f(gl.getUniformLocation(surfProg, 'uShowContours'), showContours ? 1 : 0)

      const sorted = [...meshes].sort((a, b) => b.alpha - a.alpha)
      for (const m of sorted) {
        gl.depthMask(m.alpha >= 0.95)
        gl.uniform3f(gl.getUniformLocation(surfProg, 'uColor'), m.color[0], m.color[1], m.color[2])
        gl.uniform1f(gl.getUniformLocation(surfProg, 'uAlpha'), m.alpha)
        gl.bindBuffer(gl.ARRAY_BUFFER, m.posBuf)
        gl.vertexAttribPointer(sPos, 3, gl.FLOAT, false, 0, 0)
        gl.bindBuffer(gl.ARRAY_BUFFER, m.normBuf)
        gl.vertexAttribPointer(sNorm, 3, gl.FLOAT, false, 0, 0)
        gl.drawArrays(gl.TRIANGLES, 0, m.count)
      }
      gl.depthMask(true)
    }

    // 3. 2D HUD overlay: axis labels, vectors, points, and target challenge points
    if (hud) {
      hud.setTransform(dpr, 0, 0, dpr, 0, 0)
      hud.clearRect(0, 0, width, height)
      hud.font = "600 11px -apple-system, BlinkMacSystemFont, 'Segoe UI', system-ui, sans-serif"
      hud.textAlign = 'center'
      hud.textBaseline = 'middle'

      const labels = [
        [bounds.xMax + 0.4, 0, 0, 'X', '#dc2626'],
        [0, bounds.yMax + 0.4, 0, 'Y', '#16a34a'],
        [0, 0, bounds.zMax + 0.4, 'Z', '#3b82f6'],
        [bounds.xMin, bounds.yMin, bounds.zMin, `${bounds.xMin}`, textCol],
        [bounds.xMax, bounds.yMin, bounds.zMin, `${bounds.xMax}`, textCol],
      ]
      for (const [lx, ly, lz, txt, col] of labels) {
        const p = projectPoint(mvp, lx, ly, lz, width, height)
        if (!p) continue
        hud.fillStyle = col
        hud.fillText(txt, p[0], p[1])
      }

      // 3D points & vectors
      for (const item of points3d) {
        const p = projectPoint(mvp, item.pt[0], item.pt[1], item.pt[2], width, height)
        if (!p) continue
        const css = `rgb(${Math.round(item.color[0] * 255)}, ${Math.round(item.color[1] * 255)}, ${Math.round(item.color[2] * 255)})`
        if (item.vector) {
          const o = projectPoint(mvp, 0, 0, 0, width, height)
          if (o) {
            hud.strokeStyle = css
            hud.lineWidth = 2.5
            hud.beginPath()
            hud.moveTo(o[0], o[1])
            hud.lineTo(p[0], p[1])
            hud.stroke()
          }
        }
        hud.fillStyle = css
        hud.beginPath()
        hud.arc(p[0], p[1], 5, 0, Math.PI * 2)
        hud.fill()
      }

      // Target 3D challenge points
      for (const pt of targetPoints) {
        const p = projectPoint(mvp, pt[0], pt[1], pt[2] ?? 0, width, height)
        if (!p) continue
        hud.beginPath()
        hud.arc(p[0], p[1], 7, 0, Math.PI * 2)
        hud.strokeStyle = '#d97706'
        hud.lineWidth = 2.5
        hud.stroke()
        hud.beginPath()
        hud.arc(p[0], p[1], 2.5, 0, Math.PI * 2)
        hud.fillStyle = '#d97706'
        hud.fill()
      }
    }
  }

  function schedule() {
    if (disposed) return
    if (typeof requestAnimationFrame !== 'function') return draw()
    if (!pending) pending = requestAnimationFrame(draw)
  }

  // Orbit & pinch gestures
  const pointers = new Map()
  let pinchDist = null

  function onDown(e) {
    hudCanvas.setPointerCapture?.(e.pointerId)
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY })
    if (pointers.size === 2) {
      const [a, b] = [...pointers.values()]
      pinchDist = Math.hypot(a.x - b.x, a.y - b.y)
    }
  }

  function onMove(e) {
    const prev = pointers.get(e.pointerId)
    if (!prev) return
    const next = { x: e.clientX, y: e.clientY }
    pointers.set(e.pointerId, next)
    if (pointers.size === 1) {
      yaw -= (next.x - prev.x) * 0.009
      pitch = Math.max(-Math.PI * 0.48, Math.min(Math.PI * 0.48, pitch + (next.y - prev.y) * 0.009))
      schedule()
    } else if (pointers.size === 2) {
      const [a, b] = [...pointers.values()]
      const d = Math.hypot(a.x - b.x, a.y - b.y)
      if (pinchDist && d > 0) {
        distance = Math.max(6, Math.min(45, distance * (pinchDist / d)))
        schedule()
      }
      pinchDist = d
    }
  }

  function onUp(e) {
    pointers.delete(e.pointerId)
    hudCanvas.releasePointerCapture?.(e.pointerId)
    if (pointers.size < 2) pinchDist = null
  }

  function onWheel(e) {
    e.preventDefault()
    distance = Math.max(6, Math.min(45, distance * Math.exp(e.deltaY * 0.0015)))
    schedule()
  }

  hudCanvas.style.touchAction = 'none'
  hudCanvas.addEventListener('pointerdown', onDown)
  hudCanvas.addEventListener('pointermove', onMove)
  hudCanvas.addEventListener('pointerup', onUp)
  hudCanvas.addEventListener('pointercancel', onUp)
  hudCanvas.addEventListener('wheel', onWheel, { passive: false })

  const resize = typeof ResizeObserver === 'function' ? new ResizeObserver(() => schedule()) : null
  resize?.observe(container)

  schedule()

  return {
    setItems(nextItems, nextTargetPoints = [], { dragging = false } = {}) {
      items = nextItems ? [...nextItems] : []
      targetPoints = nextTargetPoints ? [...nextTargetPoints] : []
      rebuildMeshes(dragging)
      schedule()
    },
    setBounds(next) {
      bounds = { ...bounds, ...next }
      buildBoxBuffers()
      rebuildMeshes(false)
      schedule()
    },
    setCamera(preset) {
      if (preset === 'home') {
        yaw = -Math.PI * 0.25
        pitch = 0.58
        distance = 18
      } else if (preset === 'xy') {
        yaw = -Math.PI * 0.5
        pitch = Math.PI * 0.48
      } else if (preset === 'xz') {
        yaw = -Math.PI * 0.5
        pitch = 0.02
      } else if (preset === 'yz') {
        yaw = 0
        pitch = 0.02
      }
      schedule()
    },
    setOrtho(next) {
      ortho = Boolean(next)
      schedule()
    },
    setVisuals({ grid, contours, slice } = {}) {
      if (typeof grid === 'boolean') showGrid = grid
      if (typeof contours === 'boolean') showContours = contours
      if (slice !== undefined) {
        sliceZ = slice
        rebuildMeshes(false)
      }
      schedule()
    },
    reset() {
      yaw = -Math.PI * 0.25
      pitch = 0.58
      distance = 18
      schedule()
    },
    exportPng() {
      draw()
      try {
        const out = document.createElement('canvas')
        out.width = glCanvas.width
        out.height = glCanvas.height
        const c = out.getContext('2d')
        c.fillStyle = getComputedStyle(container).backgroundColor || '#ffffff'
        c.fillRect(0, 0, out.width, out.height)
        c.drawImage(glCanvas, 0, 0)
        c.drawImage(hudCanvas, 0, 0)
        return out.toDataURL('image/png')
      } catch {
        return null
      }
    },
    destroy() {
      disposed = true
      if (pending && typeof cancelAnimationFrame === 'function') cancelAnimationFrame(pending)
      hudCanvas.removeEventListener('pointerdown', onDown)
      hudCanvas.removeEventListener('pointermove', onMove)
      hudCanvas.removeEventListener('pointerup', onUp)
      hudCanvas.removeEventListener('pointercancel', onUp)
      hudCanvas.removeEventListener('wheel', onWheel)
      resize?.disconnect()
      clearMeshes()
      if (gl) {
        if (boxBuf) gl.deleteBuffer(boxBuf)
        for (const a of axisBufs) gl.deleteBuffer(a.buf)
        if (surfProg) gl.deleteProgram(surfProg)
        if (lineProg) gl.deleteProgram(lineProg)
        gl.getExtension('WEBGL_lose_context')?.loseContext()
      }
      glCanvas.remove()
      hudCanvas.remove()
    },
  }
}
