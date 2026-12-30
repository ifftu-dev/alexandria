// The 3D stage: renders a model made of named parts and turns pointer input
// into part picks and drags. Knows nothing about lessons or challenges.
import { THREE, OrbitControls, RoomEnvironment } from './vendor/engine.js'

// [colour, how far the surface colour moves toward it, glow]
const TINT = {
  selected: [0x2f7df6, 0.72, 0.38],
  correct: [0x1fb85a, 0.72, 0.4],
  wrong: [0xf04438, 0.78, 0.5],
  hint: [0xf5a30b, 0.7, 0.55],
}
const tintColour = new THREE.Color()
const GHOST_OPACITY = 0.08
const ease = (t) => 1 - (1 - t) ** 3

/** `pad` is the height in CSS pixels that overlays cover at the top and at the bottom of the stage. */
export function createViewer(stage, { pad = 0 } = {}) {
  const renderer = new THREE.WebGLRenderer({
    antialias: true,
    alpha: true,
    powerPreference: 'high-performance',
  })
  const coarse = window.matchMedia('(pointer: coarse)').matches
  // Sharpness is traded for speed on devices that cannot keep up; see loop().
  let ratio = Math.min(window.devicePixelRatio || 1, 2)
  renderer.setPixelRatio(ratio)
  renderer.toneMapping = THREE.NeutralToneMapping
  renderer.shadowMap.enabled = true
  renderer.shadowMap.type = THREE.VSMShadowMap
  // Shadows only change when parts move, so orbiting does not re-render them.
  renderer.shadowMap.autoUpdate = false
  stage.append(renderer.domElement)
  const tag = document.createElement('div')
  tag.className = 'tag'
  tag.hidden = true
  stage.append(tag)

  const scene = new THREE.Scene()
  const pmrem = new THREE.PMREMGenerator(renderer)
  scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.03).texture
  scene.environmentIntensity = 0.7
  const camera = new THREE.PerspectiveCamera(30, 1, 0.05, 60)
  camera.position.set(0, 0.3, 4.2)
  scene.add(camera)
  // A studio set-up: a warm key that casts the shadows, a cool rim from
  // behind, and a weak fill that follows the camera so no side goes black.
  const key = new THREE.DirectionalLight(0xfff1e0, 2.4)
  key.position.set(2.2, 3.4, 2.6)
  key.castShadow = true
  key.shadow.mapSize.setScalar(coarse ? 1024 : 2048)
  Object.assign(key.shadow.camera, {
    left: -1.6,
    right: 1.6,
    top: 1.6,
    bottom: -1.6,
    near: 0.5,
    far: 12,
  })
  key.shadow.bias = -0.0004
  key.shadow.normalBias = 0.012
  key.shadow.radius = 9
  key.shadow.blurSamples = 16
  const rim = new THREE.DirectionalLight(0xbcd4ff, 1.1)
  rim.position.set(-2.5, 1.5, -3)
  const fill = new THREE.DirectionalLight(0xffffff, 0.45)
  fill.position.set(-0.6, 0.2, 1)
  camera.add(fill)
  scene.add(key, rim)
  const floor = new THREE.Mesh(
    new THREE.CircleGeometry(4, 48),
    new THREE.ShadowMaterial({ opacity: 0.16 }),
  )
  floor.rotation.x = -Math.PI / 2
  floor.receiveShadow = true
  scene.add(floor)

  const controls = new OrbitControls(camera, renderer.domElement)
  controls.enableDamping = true
  controls.dampingFactor = 0.1
  controls.minDistance = 0.4
  controls.maxDistance = 12
  controls.autoRotateSpeed = 1.6
  // A zoom is applied in full as its touch or wheel event arrives, so by the
  // next frame `controls.update()` has nothing left to report.
  controls.addEventListener('change', () => (dirty = true))

  const pivot = new THREE.Group()
  scene.add(pivot)
  const raycaster = new THREE.Raycaster()
  const handlers = { pick() {}, place() {}, grab() {} }
  /** id → { part, mark, hidden, ghost, hover, offset, loose } */
  const entries = new Map()
  const owners = new WeakMap()
  const tweens = []
  let model = null,
    mixer = null,
    action = null,
    dirty = true,
    stale = true,
    tagged = null,
    exploded = 0,
    clock = performance.now()

  const meshes = (entry, visit) => {
    for (const object of entry.part.objects)
      object.traverse((node) => {
        if (node.isMesh || node.isPoints || node.isLine) visit(node)
      })
  }
  /** Give the mesh its own materials so one part can be tinted alone. */
  function prime(mesh) {
    if (mesh.userData.base) return
    const own = (m) => {
      const copy = m.clone()
      copy.userData.base = {
        emissive: copy.emissive?.getHex(),
        intensity: copy.emissiveIntensity,
        color: copy.color?.getHex(),
        opacity: copy.opacity,
        transparent: copy.transparent,
        depthWrite: copy.depthWrite,
      }
      return copy
    }
    mesh.material = Array.isArray(mesh.material)
      ? mesh.material.map(own)
      : own(mesh.material)
    mesh.receiveShadow = true
    mesh.userData.base = true
  }
  function paint(entry, now = performance.now()) {
    const tint = TINT[entry.mark]
    const pulse =
      entry.mark === 'hint' ? 0.55 + 0.45 * Math.sin(now / 160) : 1
    meshes(entry, (mesh) => {
      prime(mesh)
      mesh.layers.set(entry.hidden ? 1 : 0)
      mesh.castShadow =
        !entry.ghost && ![].concat(mesh.material)[0].userData.base.transparent
      for (const m of [].concat(mesh.material)) {
        const base = m.userData.base
        if (m.color && base.color !== undefined) {
          m.color.setHex(base.color)
          if (tint) m.color.lerp(tintColour.setHex(tint[0]), tint[1] * pulse)
        }
        if (m.emissive) {
          if (tint) {
            m.emissive.setHex(tint[0])
            m.emissiveIntensity = tint[2] * pulse
          } else if (entry.hover) {
            m.emissive.setHex(0xffffff)
            m.emissiveIntensity = 0.14
          } else {
            m.emissive.setHex(base.emissive)
            m.emissiveIntensity = base.intensity
          }
        }
        m.transparent = entry.ghost || base.transparent
        m.opacity = entry.ghost ? GHOST_OPACITY : base.opacity
        m.depthWrite = entry.ghost ? false : base.depthWrite
      }
    })
    dirty = true
  }
  const each = (ids, visit) => {
    for (const id of ids ?? entries.keys()) {
      const entry = entries.get(id)
      if (entry) visit(entry)
    }
  }

  const box = new THREE.Box3()
  function bounds(ids) {
    box.makeEmpty()
    each(ids, (entry) => {
      if (entry.hidden && !ids) return
      for (const object of entry.part.objects) box.expandByObject(object)
    })
    return box
  }
  function centre(entry) {
    const b = new THREE.Box3()
    for (const object of entry.part.objects) b.expandByObject(object)
    return b.getCenter(new THREE.Vector3())
  }

  /** Move a part by a world-space offset from where the model placed it. */
  function shift(entry, offset) {
    entry.offset.copy(offset)
    for (const object of entry.part.objects) {
      const applied = (object.userData.applied ??= new THREE.Vector3())
      object.position.sub(applied)
      applied
        .copy(offset)
        .applyMatrix3(
          new THREE.Matrix3().setFromMatrix4(
            object.parent.matrixWorld.clone().invert(),
          ),
        )
      object.position.add(applied)
    }
    dirty = stale = true
  }
  /** Run a change that repositions the model's own objects, keeping part offsets. */
  function mutate(change) {
    for (const entry of entries.values())
      for (const object of entry.part.objects) {
        const applied = object.userData.applied
        if (!applied) continue
        object.position.sub(applied)
        applied.set(0, 0, 0)
      }
    // The model may recolour its own surfaces: hand it the untinted colours
    // and take whatever it leaves as the new base.
    const surfaces = (visit) => {
      for (const entry of entries.values())
        meshes(entry, (mesh) => {
          prime(mesh)
          for (const m of [].concat(mesh.material)) if (m.color) visit(m)
        })
    }
    surfaces((m) => m.color.setHex(m.userData.base.color))
    change()
    surfaces((m) => (m.userData.base.color = m.color.getHex()))
    pivot.updateMatrixWorld(true)
    for (const entry of entries.values()) {
      if (entry.offset.lengthSq()) shift(entry, entry.offset)
      paint(entry)
    }
    stale = true
  }

  function tween(duration, step, done) {
    tweens.push({ start: performance.now(), duration, step, done })
  }
  function glide(entry, to, duration, done) {
    const from = entry.offset.clone()
    tween(
      duration,
      (t) => shift(entry, from.clone().lerp(to, ease(t))),
      done,
    )
  }

  /** Glide the camera, keeping its angle, until the parts fill the stage. */
  function frame(ids, instant) {
    const box = bounds(ids)
    if (box.isEmpty()) return
    const middle = box.getCenter(new THREE.Vector3())
    // The camera's axes once it looks at the parts from where it stands now.
    const back = camera.position.clone().sub(controls.target).normalize()
    const right = new THREE.Vector3().crossVectors(camera.up, back).normalize()
    const up = new THREE.Vector3().crossVectors(back, right)
    let wide = 0.1,
      tall = 0.1,
      deep = 0
    const corner = new THREE.Vector3()
    for (let i = 0; i < 8; i++) {
      corner
        .set(
          i & 1 ? box.max.x : box.min.x,
          i & 2 ? box.max.y : box.min.y,
          i & 4 ? box.max.z : box.min.z,
        )
        .sub(middle)
      wide = Math.max(wide, Math.abs(corner.dot(right)))
      tall = Math.max(tall, Math.abs(corner.dot(up)))
      deep = Math.max(deep, corner.dot(back))
    }
    const slope = Math.tan(THREE.MathUtils.degToRad(camera.fov / 2))
    const clear = Math.max(0.5, 1 - (2 * pad) / (stage.clientHeight || 1))
    const distance =
      Math.max(tall / (slope * clear), wide / (slope * camera.aspect)) * 1.1 +
      deep
    const to = middle.clone().addScaledVector(back, distance)
    const from = camera.position.clone(),
      target = controls.target.clone()
    const step = (t) => {
      camera.position.lerpVectors(from, to, ease(t))
      controls.target.lerpVectors(target, middle, ease(t))
    }
    if (instant) step(1)
    else tween(450, step)
    dirty = true
  }

  function load(next) {
    pivot.clear()
    entries.clear()
    tweens.length = 0
    mixer = action = null
    model = next
    exploded = 0
    pivot.scale.setScalar(1)
    pivot.position.set(0, 0, 0)
    pivot.add(model.root)
    pivot.updateMatrixWorld(true)
    const all = new THREE.Box3().setFromObject(model.root)
    const sphere = all.getBoundingSphere(new THREE.Sphere())
    const scale = 1 / (sphere.radius || 1)
    pivot.scale.setScalar(scale)
    pivot.position.copy(sphere.center).multiplyScalar(-scale)
    pivot.updateMatrixWorld(true)
    floor.position.y = (all.min.y - sphere.center.y) * scale - 0.02
    stale = true
    for (const part of model.parts) {
      const entry = {
        part,
        mark: null,
        hidden: false,
        ghost: false,
        hover: false,
        loose: false,
        offset: new THREE.Vector3(),
      }
      entries.set(part.id, entry)
      for (const object of part.objects) owners.set(object, part.id)
      paint(entry)
    }
    if (model.animations?.length) mixer = new THREE.AnimationMixer(model.root)
    camera.position.set(0.9, 0.45, 4)
    controls.target.set(0, 0, 0)
    frame(null, true)
  }

  /** Where a part's centre is on the stage in CSS pixels, or null when it is out of sight. */
  function locate(id) {
    const entry = entries.get(id)
    if (!entry) return null
    const at = centre(entry).project(camera)
    if (at.z > 1) return null
    return {
      x: ((at.x + 1) / 2) * stage.clientWidth,
      y: ((1 - at.y) / 2) * stage.clientHeight,
    }
  }

  function partAt(event) {
    const rect = renderer.domElement.getBoundingClientRect()
    raycaster.setFromCamera(
      new THREE.Vector2(
        ((event.clientX - rect.left) / rect.width) * 2 - 1,
        -((event.clientY - rect.top) / rect.height) * 2 + 1,
      ),
      camera,
    )
    const pickable = []
    for (const entry of entries.values())
      if (!entry.hidden && !entry.ghost) pickable.push(...entry.part.objects)
    // A see-through part (a glass lung) lets a tap reach whatever is inside
    // it; tapping where it holds nothing picks the see-through part itself.
    let shell = null
    for (const hit of raycaster.intersectObjects(pickable, true)) {
      let id = null,
        seen = true
      for (let node = hit.object; node; node = node.parent) {
        // three.js raycasts invisible objects too. Only a `reach` proxy, an
        // unseen shape that makes a small part easier to tap, should count.
        if (!node.visible && !(node === hit.object && node.userData.reach))
          seen = false
        id ??= owners.get(node)
      }
      if (!id || !seen) continue
      const glassy = [].concat(hit.object.material)[0].userData.base?.transparent
      if (!glassy) {
        if (shell && !shell.box.containsPoint(hit.point)) break
        return { id, point: hit.point }
      }
      shell ??= {
        id,
        point: hit.point,
        box: new THREE.Box3().setFromObject(hit.object),
      }
    }
    return shell && { id: shell.id, point: shell.point }
  }

  // A press that barely moves is a pick. A press on a loose part drags it.
  let press = null,
    drag = null,
    hovered = null
  const touches = new Set()
  const canvas = renderer.domElement
  canvas.style.touchAction = 'none'
  canvas.addEventListener('pointerdown', (event) => {
    if (event.pointerType === 'touch') touches.add(event.pointerId)
    // A second finger makes it a pinch: neither finger picks a part.
    press =
      touches.size > 1
        ? null
        : { x: event.clientX, y: event.clientY, time: performance.now() }
    // Finding the part under a finger tests every surface of the model, so
    // only do it when there is something to drag.
    if (!press || ![...entries.values()].some((entry) => entry.loose)) return
    const hit = partAt(event)
    const entry = hit && entries.get(hit.id)
    if (!entry?.loose) return
    controls.enabled = false
    canvas.setPointerCapture(event.pointerId)
    drag = {
      entry,
      plane: new THREE.Plane().setFromNormalAndCoplanarPoint(
        camera.getWorldDirection(new THREE.Vector3()),
        hit.point,
      ),
      from: hit.point.clone(),
      offset: entry.offset.clone(),
    }
    handlers.grab(hit.id)
  })
  canvas.addEventListener('pointermove', (event) => {
    if (drag) {
      partAt(event)
      const at = raycaster.ray.intersectPlane(drag.plane, new THREE.Vector3())
      if (at) shift(drag.entry, drag.offset.clone().add(at).sub(drag.from))
      return
    }
    if (event.pointerType !== 'mouse' || event.buttons) return
    const id = partAt(event)?.id ?? null
    if (id === hovered) return
    for (const [key, on] of [
      [hovered, false],
      [id, true],
    ]) {
      const entry = entries.get(key)
      if (entry) {
        entry.hover = on
        paint(entry)
      }
    }
    hovered = id
    canvas.style.cursor = id ? 'pointer' : ''
  })
  const release = (event) => {
    touches.delete(event.pointerId)
    controls.enabled = true
    if (drag) {
      const { entry } = drag
      drag = null
      if (entry.offset.length() < entry.snap) {
        entry.loose = false
        glide(entry, new THREE.Vector3(), 220)
        handlers.place(entry.part.id)
      }
      press = null
      return
    }
    if (!press || event.type === 'pointercancel') return
    const still =
      Math.hypot(event.clientX - press.x, event.clientY - press.y) < 7 &&
      performance.now() - press.time < 600
    press = null
    if (still) handlers.pick(partAt(event)?.id ?? null)
  }
  canvas.addEventListener('pointerup', release)
  canvas.addEventListener('pointercancel', release)
  canvas.addEventListener('pointerleave', () => {
    const entry = entries.get(hovered)
    if (entry) {
      entry.hover = false
      paint(entry)
    }
    hovered = null
  })

  // WebKit on a Mac reports a trackpad pinch only as gesture events. On an
  // iPhone the same events accompany touches, which the controls handle.
  let pinch = 1
  for (const type of ['gesturestart', 'gesturechange', 'gestureend'])
    canvas.addEventListener(type, (event) => {
      event.preventDefault()
      if (touches.size || !controls.enabled) return
      if (type === 'gesturechange' && event.scale > 0)
        controls.dollyIn(pinch / event.scale)
      pinch = type === 'gesturechange' ? event.scale : 1
    })

  function resize() {
    const { clientWidth: w, clientHeight: h } = stage
    if (!w || !h) return
    renderer.setSize(w, h, false)
    camera.aspect = w / h
    camera.updateProjectionMatrix()
    dirty = true
  }
  new ResizeObserver(resize).observe(stage)
  resize()

  let running = true,
    odd = false,
    drew = false,
    streak = 0,
    spent = 0
  function loop(now) {
    if (!running) return
    requestAnimationFrame(loop)
    const delta = Math.min(0.1, (now - clock) / 1000)
    clock = now
    if (document.hidden) return
    odd = !odd
    // The wait after a drawn frame shows how long it took. Twenty of them
    // averaging under 30 a second: draw fewer pixels from now on.
    if (drew) {
      spent += delta
      if (++streak === 20) {
        if (spent / streak > 1 / 30 && ratio > 1) {
          ratio = Math.max(1, ratio - 0.5)
          renderer.setPixelRatio(ratio)
          resize()
        }
        streak = spent = 0
      }
    }
    drew = false
    for (let i = tweens.length - 1; i >= 0; i--) {
      const t = Math.min(1, (now - tweens[i].start) / tweens[i].duration)
      tweens[i].step(t)
      dirty = true
      if (t === 1) tweens.splice(i, 1)[0].done?.()
    }
    if (action && !action.paused) {
      mixer.update(delta)
      dirty = true
    }
    // Self-motion (breathing, a heartbeat) is too small to change the ground
    // shadow, and on a phone it is drawn every other frame to spare the battery.
    if ((odd || !coarse) && model?.tick?.(now / 1000)) dirty = true
    for (const entry of entries.values())
      if (entry.mark === 'hint') paint(entry, now)
    if (controls.update()) dirty = true
    if (!dirty) return
    dirty = false
    drew = true
    renderer.shadowMap.needsUpdate = stale
    stale = false
    renderer.render(scene, camera)
    const at = tagged && !entries.get(tagged)?.hidden && locate(tagged)
    if (at)
      tag.style.transform = `translate(-50%, -130%) translate(${at.x}px, ${at.y}px)`
    tag.hidden = !at
  }
  requestAnimationFrame(loop)

  return {
    load,
    mutate,
    frame,
    on: handlers,
    has: (id) => entries.has(id),
    part: (id) => entries.get(id)?.part,
    get parts() {
      return model?.parts ?? []
    },
    get model() {
      return model
    },
    /** Tint parts: 'selected' | 'correct' | 'wrong' | 'hint' | null. */
    mark(ids, state) {
      each(ids, (entry) => {
        entry.mark = state
        paint(entry)
      })
    },
    marked: (state) =>
      [...entries.values()].filter((e) => e.mark === state).map((e) => e.part.id),
    flash(ids, state, then) {
      const before = new Map()
      each(ids, (entry) => {
        before.set(entry, entry.mark)
        entry.mark = state
        paint(entry)
      })
      tween(
        650,
        () => {},
        () => {
          for (const [entry, mark] of before) {
            if (entry.mark === state) entry.mark = mark
            paint(entry)
          }
          then?.()
        },
      )
    },
    /** Replace which parts are hidden or see-through. Ghosts cannot be picked. */
    show({ hide = [], ghost = [] } = {}) {
      stale = true
      const hidden = new Set(hide),
        ghosts = new Set(ghost)
      for (const [id, entry] of entries) {
        entry.hidden = hidden.has(id)
        entry.ghost = ghosts.has(id)
        paint(entry)
      }
    },
    setHidden(ids, hidden) {
      stale = true
      each(ids, (entry) => {
        entry.hidden = hidden
        paint(entry)
      })
    },
    setGhost(ids, ghost) {
      stale = true
      each(ids, (entry) => {
        entry.ghost = ghost
        paint(entry)
      })
    },
    visibility: () => ({
      hide: [...entries].filter(([, e]) => e.hidden).map(([id]) => id),
      ghost: [...entries].filter(([, e]) => e.ghost).map(([id]) => id),
    }),
    /** Push every part away from the middle; 0 puts the model back together. */
    explode(amount) {
      exploded = amount
      const middle = bounds([...entries.keys()]).getCenter(new THREE.Vector3())
      for (const entry of entries.values()) {
        if (entry.loose) continue
        const out = centre(entry).sub(entry.offset).sub(middle)
        shift(entry, out.multiplyScalar(amount * 1.4))
      }
    },
    get exploded() {
      return exploded
    },
    /** Pull parts out of the model, onto a ring around where they belong, to be dragged back. */
    scatter(ids) {
      const right = new THREE.Vector3().setFromMatrixColumn(camera.matrixWorld, 0)
      const up = new THREE.Vector3().setFromMatrixColumn(camera.matrixWorld, 1)
      const list = ids.map((id) => entries.get(id)).filter(Boolean)
      const home = bounds(ids).getBoundingSphere(new THREE.Sphere())
      const ring = Math.max(home.radius, 0.12) * 1.9
      list.forEach((entry, i) => {
        const angle = (i / list.length) * Math.PI * 2 + 0.6
        const to = home.center
          .clone()
          .addScaledVector(right, Math.cos(angle) * ring)
          .addScaledVector(up, Math.sin(angle) * ring * 0.8)
          .sub(centre(entry).sub(entry.offset))
        entry.loose = true
        entry.snap = Math.max(0.05, home.radius * 0.3)
        glide(entry, to, 700)
      })
      tween(720, () => {}, () => frame(ids))
    },
    gather() {
      for (const entry of entries.values()) {
        entry.loose = false
        if (entry.offset.lengthSq()) glide(entry, new THREE.Vector3(), 350)
      }
      exploded = 0
    },
    /** Send loose parts home as if the learner had placed them. */
    home(ids) {
      each(ids, (entry) => {
        if (!entry.loose) return
        entry.loose = false
        glide(entry, new THREE.Vector3(), 420)
        handlers.place(entry.part.id)
      })
    },
    /** Put every part back at once and drop any running animation of them. */
    settle() {
      tweens.length = 0
      exploded = 0
      for (const entry of entries.values()) {
        entry.loose = false
        if (entry.offset.lengthSq()) shift(entry, new THREE.Vector3())
      }
    },
    tag(id, text) {
      tagged = id
      tag.textContent = text ?? ''
      tag.hidden = !id
      dirty = true
    },
    spin(on) {
      controls.autoRotate = on
      dirty = true
    },
    get spinning() {
      return controls.autoRotate
    },
    /** The opening camera angle, framing `ids` or everything that is not hidden. */
    reset(ids) {
      camera.position.set(0.9, 0.45, 4)
      controls.target.set(0, 0, 0)
      frame(ids?.length ? ids : null)
    },
    locate,
    get clips() {
      return (model?.animations ?? []).map((clip, i) => clip.name || 'Clip ' + (i + 1))
    },
    play(index, speed = 1) {
      action?.stop()
      action = null
      if (index !== null && mixer) {
        action = mixer.clipAction(model.animations[index])
        action.timeScale = speed
        action.play()
      }
      dirty = true
    },
    invalidate() {
      dirty = true
    },
    dispose() {
      running = false
      controls.dispose()
      renderer.dispose()
    },
  }
}
