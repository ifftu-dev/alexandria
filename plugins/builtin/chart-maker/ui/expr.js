// Chart Maker expression language & CSP-safe bytecode VM.
//
// Exports:
//   - compile(source, { angle }) / evaluate(source, x, opts):
//       Strict 1D y = f(x) API matching ../expr-vectors.json (including exact
//       error messages and character offsets).
//   - parseStatement(source, { angle, mode, userFns }):
//       Rich 2D & 3D statement parser supporting sliders, named functions &
//       composition, derivatives f'(x), definite integrals int(f(x), a, b),
//       domain restrictions {a <= x <= b}, piecewise {c1: e1, c2: e2},
//       explicit 2D/3D, polar, cylindrical, parametric, implicit 2D/3D,
//       inequalities, planes, points & vectors.
//   - compileSystem(rows, { angle, mode, sliderValues }):
//       Resolves sliders + named functions across all rows in one pass and
//       compiles every plottable item to a fast, zero-eval flat bytecode VM.
//   - evalProgram(prog, env): evaluates a compiled bytecode program over a
//       plain numeric environment without eval / new Function.
//   - formatMathPreview(source): clean Unicode typography preview.

class ExprError extends Error {
  constructor(message, at) {
    super(message)
    this.at = at
  }
}

// ── Shared math primitives ──────────────────────────────────────────────────

const OPERATORS = {
  '+': '+',
  '-': '-',
  '−': '-',
  '–': '-',
  '*': '*',
  '×': '*',
  '·': '*',
  '/': '/',
  '÷': '/',
  '^': '^',
}

const LEGACY_FUNCTIONS = {
  sin: Math.sin,
  cos: Math.cos,
  tan: Math.tan,
  asin: Math.asin,
  acos: Math.acos,
  atan: Math.atan,
  ln: Math.log,
  log: Math.log10,
  exp: Math.exp,
  sqrt: Math.sqrt,
  abs: Math.abs,
}

const RICH_FUNCTIONS_1 = {
  ...LEGACY_FUNCTIONS,
  sinh: Math.sinh,
  cosh: Math.cosh,
  tanh: Math.tanh,
  floor: Math.floor,
  ceil: Math.ceil,
  round: Math.round,
  sign: Math.sign,
  csc: (v) => 1 / Math.sin(v),
  sec: (v) => 1 / Math.cos(v),
  cot: (v) => 1 / Math.tan(v),
}

const RICH_FUNCTIONS_2 = {
  root: (n, v) => root(n, v),
  min: Math.min,
  max: Math.max,
  mod: (a, b) => ((a % b) + b) % b,
  atan2: Math.atan2,
}

const CONSTANTS = { pi: Math.PI, e: Math.E }
const RICH_CONSTANTS = { pi: Math.PI, e: Math.E, tau: Math.PI * 2 }

// Longest first, so "exp" wins over "e" and "asin" over "sin".
const LEGACY_NAMES = [...Object.keys(LEGACY_FUNCTIONS), 'root', ...Object.keys(CONSTANTS), 'x'].sort(
  (a, b) => b.length - a.length,
)

const RICH_FN_NAMES = [
  ...Object.keys(RICH_FUNCTIONS_1),
  ...Object.keys(RICH_FUNCTIONS_2),
  'int',
  'deriv',
  'tangent',
  'vec',
].sort((a, b) => b.length - a.length)

const TRIG = new Set(['sin', 'cos', 'tan', 'csc', 'sec', 'cot'])
const INVERSE_TRIG = new Set(['asin', 'acos', 'atan'])
const DEG = Math.PI / 180

const LANCZOS = [
  0.99999999999980993, 676.5203681218851, -1259.1392167224028, 771.32342877765313,
  -176.61502916214059, 12.507343278686905, -0.13857109526572012, 9.9843695780195716e-6,
  1.5056327351493116e-7,
]

function gamma(z) {
  if (z < 0.5) return Math.PI / (Math.sin(Math.PI * z) * gamma(1 - z))
  z -= 1
  let a = LANCZOS[0]
  const t = z + 7.5
  for (let i = 1; i < 9; i++) a += LANCZOS[i] / (z + i)
  return Math.sqrt(2 * Math.PI) * Math.pow(t, z + 0.5) * Math.exp(-t) * a
}

export function factorial(n) {
  if (Number.isInteger(n)) {
    if (n < 0) return NaN
    if (n > 170) return Infinity
    let p = 1
    for (let i = 2; i <= n; i++) p *= i
    return p
  }
  return gamma(n + 1)
}

export function root(n, v) {
  if (v < 0 && Number.isInteger(n) && n % 2 !== 0) return -Math.pow(-v, 1 / n)
  return Math.pow(v, 1 / n)
}

// ── Strict 1D legacy parser (100% parity with expr-vectors.json) ────────────

function legacyNameAt(source, i) {
  const rest = source.slice(i).toLowerCase()
  return LEGACY_NAMES.find((name) => rest.startsWith(name))
}

function legacyTokenize(source) {
  const tokens = []
  let i = 0
  while (i < source.length) {
    const ch = source[i]
    const at = i
    if (/\s/.test(ch)) {
      i++
    } else if (/[0-9.]/.test(ch)) {
      while (i < source.length && /[0-9.]/.test(source[i])) i++
      const text = source.slice(at, i)
      if (text.split('.').length > 2) throw new ExprError('one decimal point per number', at)
      if (text === '.') throw new ExprError('a digit after the decimal point', at)
      tokens.push({ type: 'num', value: Number(text), text, at })
    } else if (/[a-z]/i.test(ch)) {
      const name = legacyNameAt(source, i)
      if (!name) throw new ExprError(`unknown name ${source.slice(i).match(/^[a-z]+/i)[0]}`, at)
      if (name === 'x') tokens.push({ type: 'x', at })
      else if (name in CONSTANTS) tokens.push({ type: 'const', value: CONSTANTS[name], at })
      else tokens.push({ type: 'fn', name, at })
      i += name.length
    } else if (ch === 'π') {
      tokens.push({ type: 'const', value: Math.PI, at: i++ })
    } else if (ch === '√') {
      tokens.push({ type: 'sqrt', text: ch, at: i++ })
    } else if ('(),!'.includes(ch)) {
      tokens.push({ type: ch, text: ch, at: i++ })
    } else if (OPERATORS[ch]) {
      tokens.push({ type: 'op', value: OPERATORS[ch], text: ch, at: i++ })
    } else {
      throw new ExprError(`unexpected ${ch}`, at)
    }
  }
  return tokens
}

function legacyParseTokens(tokens, end) {
  if (tokens.length === 0) throw new ExprError('type a function of x', 0)
  let pos = 0
  const peek = () => tokens[pos]
  const isOp = (...ops) => peek()?.type === 'op' && ops.includes(peek().value)
  const here = () => peek()?.at ?? end

  function sum() {
    let left = product()
    while (isOp('+', '-')) {
      const op = tokens[pos++].value
      left = { type: 'bin', op, left, right: product() }
    }
    return left
  }

  const startsImplicit = () => ['num', 'x', 'const', 'fn', 'sqrt', '('].includes(peek()?.type)

  function product() {
    let left = unary()
    for (;;) {
      if (isOp('*', '/')) {
        const op = tokens[pos++].value
        left = { type: 'bin', op, left, right: unary() }
      } else if (startsImplicit()) {
        const prev = tokens[pos - 1]
        if (prev.type === 'num' && peek().type === 'num') {
          throw new ExprError(`an operator between ${prev.text} and ${peek().text}`, peek().at)
        }
        left = { type: 'bin', op: '*', left, right: power() }
      } else {
        return left
      }
    }
  }

  function unary() {
    if (isOp('-')) {
      pos++
      return { type: 'neg', arg: unary() }
    }
    if (isOp('+')) {
      pos++
      return unary()
    }
    return power()
  }

  function power() {
    const base = postfix()
    if (isOp('^')) {
      pos++
      return { type: 'bin', op: '^', left: base, right: unary() }
    }
    return base
  }

  function postfix() {
    let arg = primary()
    while (peek()?.type === '!') {
      pos++
      arg = { type: 'fact', arg }
    }
    return arg
  }

  function close() {
    if (peek()?.type === ')') return pos++
    if (peek()?.type === ',') throw new ExprError('a comma only goes inside root(n, x)', here())
    throw new ExprError('close the bracket', here())
  }

  function primary() {
    const t = peek()
    switch (t?.type) {
      case 'num':
      case 'const':
        pos++
        return { type: 'num', value: t.value }
      case 'x':
        pos++
        return { type: 'x' }
      case 'sqrt':
        pos++
        return { type: 'call', name: 'sqrt', args: [primary()] }
      case '(': {
        pos++
        const inner = sum()
        close()
        return inner
      }
      case 'fn': {
        pos++
        if (peek()?.type !== '(') throw new ExprError(`an opening bracket after ${t.name}`, here())
        pos++
        const args = [sum()]
        while (peek()?.type === ',') {
          pos++
          args.push(sum())
        }
        close()
        if (t.name === 'root' && args.length !== 2) {
          throw new ExprError('root needs two values: root(n, x)', t.at)
        }
        if (t.name !== 'root' && args.length !== 1) {
          throw new ExprError(`${t.name} takes one value`, t.at)
        }
        return { type: 'call', name: t.name, args }
      }
    }
    throw missingOperand()
  }

  function missingOperand() {
    const prev = tokens[pos - 1]
    if (prev?.type === '(') return new ExprError('a number or x inside the brackets', here())
    if (prev) return new ExprError(`a number or x after ${prev.text}`, here())
    return new ExprError(`a number or x before ${peek().text}`, here())
  }

  const tree = sum()
  if (pos < tokens.length) {
    if (peek().type === ')') throw new ExprError('no bracket to close here', here())
    if (peek().type === ',') throw new ExprError('a comma only goes inside root(n, x)', here())
    throw missingOperand()
  }
  return tree
}

const BINARY = {
  '+': (a, b) => a + b,
  '-': (a, b) => a - b,
  '*': (a, b) => a * b,
  '/': (a, b) => a / b,
  '^': (a, b) => Math.pow(a, b),
}

function legacyBuild(node, deg) {
  switch (node.type) {
    case 'num': {
      const v = node.value
      return () => v
    }
    case 'x':
      return (x) => x
    case 'neg': {
      const a = legacyBuild(node.arg, deg)
      return (x) => -a(x)
    }
    case 'fact': {
      const a = legacyBuild(node.arg, deg)
      return (x) => factorial(a(x))
    }
    case 'bin': {
      const f = BINARY[node.op]
      const l = legacyBuild(node.left, deg)
      const r = legacyBuild(node.right, deg)
      return (x) => f(l(x), r(x))
    }
    case 'call': {
      const args = node.args.map((arg) => legacyBuild(arg, deg))
      if (node.name === 'root') {
        const [n, v] = args
        return (x) => root(n(x), v(x))
      }
      const f = LEGACY_FUNCTIONS[node.name]
      const [a] = args
      if (deg && TRIG.has(node.name)) return (x) => f(a(x) * DEG)
      if (deg && INVERSE_TRIG.has(node.name)) return (x) => f(a(x)) / DEG
      return (x) => f(a(x))
    }
  }
}

export function compile(source, { angle = 'rad' } = {}) {
  try {
    return {
      ok: true,
      fn: legacyBuild(legacyParseTokens(legacyTokenize(source), source.length), angle === 'deg'),
    }
  } catch (e) {
    if (e instanceof ExprError) return { ok: false, error: { message: e.message, at: e.at } }
    throw e
  }
}

export function evaluate(source, x, opts) {
  const compiled = compile(source, opts)
  return compiled.ok ? { ok: true, value: compiled.fn(x) } : compiled
}

// ── Rich Multi-Variable Parser & CSP-Safe Flat Bytecode VM ──────────────────
//
// Opcodes stored in Int32Array: [op, operand, ...]
const OP_CONST = 1
const OP_VAR = 2
const OP_NEG = 3
const OP_ADD = 4
const OP_SUB = 5
const OP_MUL = 6
const OP_DIV = 7
const OP_POW = 8
const OP_FACT = 9
const OP_FN1 = 10
const OP_FN2 = 11

const FN1_LIST = Object.keys(RICH_FUNCTIONS_1)
const FN1_INDEX = Object.fromEntries(FN1_LIST.map((n, i) => [n, i]))
const FN1_IMPL = FN1_LIST.map((n) => RICH_FUNCTIONS_1[n])
const FN1_TRIG_KIND = FN1_LIST.map((n) => (TRIG.has(n) ? 1 : INVERSE_TRIG.has(n) ? 2 : 0))

const FN2_LIST = Object.keys(RICH_FUNCTIONS_2)
const FN2_INDEX = Object.fromEntries(FN2_LIST.map((n, i) => [n, i]))
const FN2_IMPL = FN2_LIST.map((n) => RICH_FUNCTIONS_2[n])

// Fixed variable slot indices for fast Float64Array lookup:
// 0: x, 1: y, 2: z, 3: r, 4: theta, 5: t, 6: u, 7: v, 8+: slider params.
export const BASE_VARS = ['x', 'y', 'z', 'r', 'theta', 't', 'u', 'v']
const BASE_VAR_SET = new Set(BASE_VARS)

const SUPERSCRIPT_MAP = {
  '²': '^2',
  '³': '^3',
  '⁴': '^4',
  '⁵': '^5',
  '⁶': '^6',
  '⁷': '^7',
  '⁸': '^8',
  '⁹': '^9',
}

/** Normalize display Unicode into canonical math ASCII while keeping offsets predictable. */
function normalizeSource(raw) {
  let out = ''
  for (let i = 0; i < raw.length; i++) {
    const ch = raw[i]
    if (ch in SUPERSCRIPT_MAP) out += SUPERSCRIPT_MAP[ch]
    else if (ch === 'θ') out += 'theta'
    else if (ch === 'π') out += 'pi'
    else if (ch === 'τ') out += 'tau'
    else if (ch === '≤') out += '<='
    else if (ch === '≥') out += '>='
    else if (ch === '∫') out += 'int'
    else if (ch === '−' || ch === '–') out += '-'
    else if (ch === '×' || ch === '·') out += '*'
    else if (ch === '÷') out += '/'
    else out += ch
  }
  return out
}

/** Tokenize rich multi-variable expressions without ambiguity between sliders and functions. */
function richTokenize(source, userFnNames = new Set()) {
  const tokens = []
  let i = 0
  const n = source.length
  const nextNonSpace = (idx) => {
    while (idx < n && /\s/.test(source[idx])) idx++
    return idx
  }

  while (i < n) {
    const ch = source[i]
    const at = i
    if (/\s/.test(ch)) {
      i++
      continue
    }
    if (/[0-9.]/.test(ch)) {
      while (i < n && /[0-9.]/.test(source[i])) i++
      const text = source.slice(at, i)
      if (text.split('.').length > 2) throw new ExprError('one decimal point per number', at)
      if (text === '.') throw new ExprError('a digit after the decimal point', at)
      tokens.push({ type: 'num', value: Number(text), text, at })
      continue
    }
    if (ch === '<' || ch === '>' || ch === '=') {
      if (source[i + 1] === '=') {
        tokens.push({ type: 'cmp', value: ch + '=', text: ch + '=', at })
        i += 2
      } else {
        tokens.push({ type: 'cmp', value: ch, text: ch, at })
        i += 1
      }
      continue
    }
    if (ch === '√') {
      tokens.push({ type: 'sqrt', text: ch, at: i++ })
      continue
    }
    if ('(),!{}:'.includes(ch)) {
      tokens.push({ type: ch, text: ch, at: i++ })
      continue
    }
    if (OPERATORS[ch]) {
      tokens.push({ type: 'op', value: OPERATORS[ch], text: ch, at: i++ })
      continue
    }
    if (ch === "'") {
      tokens.push({ type: 'prime', text: "'", at: i++ })
      continue
    }
    if (/[a-z]/i.test(ch)) {
      const rest = source.slice(i).toLowerCase()
      // 1. Named user function followed by optional prime and '(' e.g. f(x), f'(x)
      const chLow = ch.toLowerCase()
      if (userFnNames.has(chLow)) {
        let j = i + 1
        let prime = false
        if (source[j] === "'") {
          prime = true
          j++
        }
        if (source[nextNonSpace(j)] === '(') {
          tokens.push({ type: 'userfn', name: chLow, prime, text: source.slice(i, j), at })
          i = j
          continue
        }
      }
      // 2. Built-in multi-letter function ONLY when followed by '(' (resolves asin(x) vs a*sin(x))
      let matchedFn = null
      for (const fnName of RICH_FN_NAMES) {
        if (rest.startsWith(fnName) && source[nextNonSpace(i + fnName.length)] === '(') {
          matchedFn = fnName
          break
        }
      }
      if (matchedFn) {
        tokens.push({ type: 'fn', name: matchedFn, text: matchedFn, at })
        i += matchedFn.length
        continue
      }
      // 3. Multi-letter reserved names: theta, pi, tau (only if not followed by another letter except single-letter implicit product)
      if (rest.startsWith('theta')) {
        tokens.push({ type: 'var', name: 'theta', text: 'theta', at })
        i += 5
        continue
      }
      if (rest.startsWith('pi')) {
        tokens.push({ type: 'const', value: Math.PI, text: 'pi', at })
        i += 2
        continue
      }
      if (rest.startsWith('tau')) {
        tokens.push({ type: 'const', value: Math.PI * 2, text: 'tau', at })
        i += 3
        continue
      }
      // 4. Single-letter constant `e` or variable/parameter (`x, y, z, r, t, u, v, a, b, c, ...`)
      if (chLow === 'e') {
        tokens.push({ type: 'const', value: Math.E, text: ch, at })
      } else {
        tokens.push({ type: 'var', name: chLow, text: ch, at })
      }
      i += 1
      continue
    }
    throw new ExprError(`unexpected ${ch}`, at)
  }
  return tokens
}

/** Parse a rich expression (no top-level comparison/comma) into an AST. */
function richParseExpr(tokens, end, userFns = {}) {
  if (tokens.length === 0) throw new ExprError('type a math expression', 0)
  let pos = 0
  const peek = () => tokens[pos]
  const isOp = (...ops) => peek()?.type === 'op' && ops.includes(peek().value)
  const here = () => peek()?.at ?? end

  function sum() {
    let left = product()
    while (isOp('+', '-')) {
      const op = tokens[pos++].value
      left = { type: 'bin', op, left, right: product() }
    }
    return left
  }

  const startsImplicit = () =>
    ['num', 'var', 'const', 'fn', 'userfn', 'sqrt', '('].includes(peek()?.type)

  function product() {
    let left = unary()
    for (;;) {
      if (isOp('*', '/')) {
        const op = tokens[pos++].value
        left = { type: 'bin', op, left, right: unary() }
      } else if (startsImplicit()) {
        const prev = tokens[pos - 1]
        if (prev?.type === 'num' && peek().type === 'num') {
          throw new ExprError(`an operator between ${prev.text} and ${peek().text}`, peek().at)
        }
        left = { type: 'bin', op: '*', left, right: power() }
      } else {
        return left
      }
    }
  }

  function unary() {
    if (isOp('-')) {
      pos++
      return { type: 'neg', arg: unary() }
    }
    if (isOp('+')) {
      pos++
      return unary()
    }
    return power()
  }

  function power() {
    const base = postfix()
    if (isOp('^')) {
      pos++
      return { type: 'bin', op: '^', left: base, right: unary() }
    }
    return base
  }

  function postfix() {
    let arg = primary()
    while (peek()?.type === '!') {
      pos++
      arg = { type: 'fact', arg }
    }
    return arg
  }

  function parseArgList(fnName, fnAt) {
    if (peek()?.type !== '(') throw new ExprError(`an opening bracket after ${fnName}`, here())
    pos++
    const args = []
    if (peek()?.type !== ')') {
      args.push(sum())
      while (peek()?.type === ',') {
        pos++
        args.push(sum())
      }
    }
    if (peek()?.type !== ')') throw new ExprError('close the bracket', here())
    pos++
    if (args.length === 0) throw new ExprError(`a value inside ${fnName}(...)`, fnAt)
    return args
  }

  function parsePiecewise() {
    pos++ // consume '{'
    const branches = []
    while (peek() && peek().type !== '}') {
      // Branch: condition : value   OR   fallback value (last branch without ':')
      const startPos = pos
      // Scan ahead for ':' before ',' or '}' at depth 0
      let depth = 0
      let colonIdx = -1
      for (let k = pos; k < tokens.length; k++) {
        const tk = tokens[k].type
        if (tk === '(' || tk === '{') depth++
        else if (tk === ')' || tk === '}') {
          if (depth === 0) break
          depth--
        } else if (tk === ',' && depth === 0) break
        else if (tk === ':' && depth === 0) {
          colonIdx = k
          break
        }
      }
      if (colonIdx !== -1) {
        const condSlice = tokens.slice(startPos, colonIdx)
        const cond = parseCondition(condSlice, tokens[colonIdx].at, userFns)
        pos = colonIdx + 1
        const expr = sum()
        branches.push({ cond, expr })
      } else {
        const expr = sum()
        branches.push({ cond: null, expr })
      }
      if (peek()?.type === ',') pos++
    }
    if (peek()?.type !== '}') throw new ExprError('close the curly brace', here())
    pos++
    if (branches.length === 0) throw new ExprError('add a condition inside { ... }', here())
    return { type: 'piecewise', branches }
  }

  function primary() {
    const t = peek()
    switch (t?.type) {
      case 'num':
      case 'const':
        pos++
        return { type: 'num', value: t.value }
      case 'var':
        pos++
        return { type: 'var', name: t.name }
      case 'sqrt':
        pos++
        return { type: 'call1', name: 'sqrt', arg: primary() }
      case '{':
        return parsePiecewise()
      case '(': {
        pos++
        const inner = sum()
        if (peek()?.type !== ')') throw new ExprError('close the bracket', here())
        pos++
        return inner
      }
      case 'userfn': {
        pos++
        const args = parseArgList(t.name, t.at)
        const def = userFns[t.name]
        if (!def) throw new ExprError(`unknown function ${t.name}`, t.at)
        if (args.length !== def.params.length) {
          throw new ExprError(`${t.name} takes ${def.params.length} value(s)`, t.at)
        }
        return { type: 'usercall', name: t.name, prime: t.prime, args }
      }
      case 'fn': {
        pos++
        const args = parseArgList(t.name, t.at)
        if (t.name === 'int') {
          if (args.length !== 3) throw new ExprError('int takes 3 values: int(expr, a, b)', t.at)
          return { type: 'integral', body: args[0], lo: args[1], hi: args[2] }
        }
        if (t.name === 'deriv') {
          if (args.length !== 1 && args.length !== 2) {
            throw new ExprError('deriv takes deriv(expr) or deriv(expr, x)', t.at)
          }
          const v = args[1]?.type === 'var' ? args[1].name : 'x'
          return { type: 'deriv', body: args[0], varName: v }
        }
        if (t.name in RICH_FUNCTIONS_2) {
          if (args.length !== 2) throw new ExprError(`${t.name} takes two values`, t.at)
          return { type: 'call2', name: t.name, left: args[0], right: args[1] }
        }
        if (t.name in RICH_FUNCTIONS_1) {
          if (args.length !== 1) throw new ExprError(`${t.name} takes one value`, t.at)
          return { type: 'call1', name: t.name, arg: args[0] }
        }
        throw new ExprError(`unknown function ${t.name}`, t.at)
      }
    }
    const prev = tokens[pos - 1]
    if (prev?.type === '(') throw new ExprError('a value inside the brackets', here())
    if (prev) throw new ExprError(`a value after ${prev.text}`, here())
    throw new ExprError(`a value before ${peek()?.text ?? 'end'}`, here())
  }

  const tree = sum()
  if (pos < tokens.length) {
    if (peek().type === ')') throw new ExprError('no bracket to close here', here())
    throw new ExprError(`unexpected ${peek().text}`, peek().at)
  }
  return tree
}

/** Parse a condition like `x < 0` or `0 <= theta <= 2*pi` into comparison clauses. */
function parseCondition(tokens, end, userFns = {}) {
  const parts = []
  const ops = []
  let depth = 0
  let start = 0
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i]
    if (t.type === '(' || t.type === '{') depth++
    else if (t.type === ')' || t.type === '}') depth--
    else if (t.type === 'cmp' && depth === 0) {
      parts.push(richParseExpr(tokens.slice(start, i), t.at, userFns))
      ops.push(t.value)
      start = i + 1
    }
  }
  parts.push(richParseExpr(tokens.slice(start), end, userFns))
  if (ops.length === 0) throw new ExprError('expected a comparison like 0 <= x <= 5', end)
  const clauses = []
  for (let i = 0; i < ops.length; i++) {
    clauses.push({ op: ops[i], left: parts[i], right: parts[i + 1] })
  }
  return clauses
}

/** Substitute parameter ASTs into a user function body (for composition f(g(x)) and f'(x)). */
function substituteAst(node, map) {
  switch (node.type) {
    case 'num':
      return node
    case 'var':
      return map[node.name] ? map[node.name] : node
    case 'neg':
      return { type: 'neg', arg: substituteAst(node.arg, map) }
    case 'fact':
      return { type: 'fact', arg: substituteAst(node.arg, map) }
    case 'bin':
      return {
        type: 'bin',
        op: node.op,
        left: substituteAst(node.left, map),
        right: substituteAst(node.right, map),
      }
    case 'call1':
      return { type: 'call1', name: node.name, arg: substituteAst(node.arg, map) }
    case 'call2':
      return {
        type: 'call2',
        name: node.name,
        left: substituteAst(node.left, map),
        right: substituteAst(node.right, map),
      }
    case 'deriv':
      return { type: 'deriv', body: substituteAst(node.body, map), varName: node.varName }
    case 'integral':
      return {
        type: 'integral',
        body: substituteAst(node.body, map),
        lo: substituteAst(node.lo, map),
        hi: substituteAst(node.hi, map),
      }
    case 'piecewise':
      return {
        type: 'piecewise',
        branches: node.branches.map((b) => ({
          cond: b.cond
            ? b.cond.map((c) => ({
                op: c.op,
                left: substituteAst(c.left, map),
                right: substituteAst(c.right, map),
              }))
            : null,
          expr: substituteAst(b.expr, map),
        })),
      }
    case 'usercall':
      return {
        type: 'usercall',
        name: node.name,
        prime: node.prime,
        args: node.args.map((a) => substituteAst(a, map)),
      }
  }
  return node
}

/** Expand user function calls inline so the bytecode VM stays flat and ultra-fast. */
function inlineUserCalls(node, userFns, depth = 0) {
  if (depth > 8) throw new ExprError('recursive function call too deep', 0)
  if (!node) return node
  switch (node.type) {
    case 'num':
    case 'var':
      return node
    case 'neg':
      return { type: 'neg', arg: inlineUserCalls(node.arg, userFns, depth) }
    case 'fact':
      return { type: 'fact', arg: inlineUserCalls(node.arg, userFns, depth) }
    case 'bin':
      return {
        type: 'bin',
        op: node.op,
        left: inlineUserCalls(node.left, userFns, depth),
        right: inlineUserCalls(node.right, userFns, depth),
      }
    case 'call1':
      return { type: 'call1', name: node.name, arg: inlineUserCalls(node.arg, userFns, depth) }
    case 'call2':
      return {
        type: 'call2',
        name: node.name,
        left: inlineUserCalls(node.left, userFns, depth),
        right: inlineUserCalls(node.right, userFns, depth),
      }
    case 'deriv':
      return {
        type: 'deriv',
        body: inlineUserCalls(node.body, userFns, depth),
        varName: node.varName,
      }
    case 'integral':
      return {
        type: 'integral',
        body: inlineUserCalls(node.body, userFns, depth),
        lo: inlineUserCalls(node.lo, userFns, depth),
        hi: inlineUserCalls(node.hi, userFns, depth),
      }
    case 'piecewise':
      return {
        type: 'piecewise',
        branches: node.branches.map((b) => ({
          cond: b.cond
            ? b.cond.map((c) => ({
                op: c.op,
                left: inlineUserCalls(c.left, userFns, depth),
                right: inlineUserCalls(c.right, userFns, depth),
              }))
            : null,
          expr: inlineUserCalls(b.expr, userFns, depth),
        })),
      }
    case 'usercall': {
      const def = userFns[node.name]
      if (!def) throw new ExprError(`unknown function ${node.name}`, 0)
      const inlinedArgs = node.args.map((a) => inlineUserCalls(a, userFns, depth + 1))
      const map = {}
      def.params.forEach((p, idx) => {
        map[p] = inlinedArgs[idx]
      })
      if (node.prime && def.params.length === 1) {
        // f'(arg) = numeric derivative of f wrt its parameter, evaluated at arg
        return {
          type: 'derivAt',
          body: inlineUserCalls(def.body, userFns, depth + 1),
          varName: def.params[0],
          at: inlinedArgs[0],
        }
      }
      return inlineUserCalls(substituteAst(def.body, map), userFns, depth + 1)
    }
  }
  return node
}

/** Collect all referenced variable names in an AST. */
function collectVars(node, out = new Set()) {
  if (!node) return out
  switch (node.type) {
    case 'var':
      out.add(node.name)
      break
    case 'neg':
    case 'fact':
    case 'call1':
      collectVars(node.arg, out)
      break
    case 'bin':
    case 'call2':
      collectVars(node.left, out)
      collectVars(node.right, out)
      break
    case 'deriv':
      collectVars(node.body, out)
      break
    case 'derivAt':
      collectVars(node.body, out)
      collectVars(node.at, out)
      break
    case 'integral':
      collectVars(node.body, out)
      collectVars(node.lo, out)
      collectVars(node.hi, out)
      break
    case 'piecewise':
      for (const b of node.branches) {
        if (b.cond) {
          for (const c of b.cond) {
            collectVars(c.left, out)
            collectVars(c.right, out)
          }
        }
        collectVars(b.expr, out)
      }
      break
    case 'usercall':
      for (const a of node.args) collectVars(a, out)
      break
  }
  return out
}

// 12-point Gauss-Legendre quadrature nodes & weights on [-1, 1]
const GL_X = [
  -0.9815606342467192, -0.9041172563704749, -0.7699026741943047, -0.5873179542866175,
  -0.3678314989981802, -0.1252334085114689, 0.1252334085114689, 0.3678314989981802,
  0.5873179542866175, 0.7699026741943047, 0.9041172563704749, 0.9815606342467192,
]
const GL_W = [
  0.04717533638651183, 0.10693932599531843, 0.16007832854334622, 0.20316742672306592,
  0.2334925365383548, 0.24914704581340277, 0.24914704581340277, 0.2334925365383548,
  0.20316742672306592, 0.16007832854334622, 0.10693932599531843, 0.04717533638651183,
]

function compileAstToEval(node, deg, varSlots) {
  // Fast flat bytecode for pure arithmetic/function subtrees; recursive closure only for piecewise/deriv/integral
  if (isBytecodePure(node)) {
    const prog = compileBytecode(node, deg, varSlots)
    return (regs) => evalBytecode(prog, regs)
  }
  switch (node.type) {
    case 'neg': {
      const a = compileAstToEval(node.arg, deg, varSlots)
      return (regs) => -a(regs)
    }
    case 'fact': {
      const a = compileAstToEval(node.arg, deg, varSlots)
      return (regs) => factorial(a(regs))
    }
    case 'bin': {
      const f = BINARY[node.op]
      const l = compileAstToEval(node.left, deg, varSlots)
      const r = compileAstToEval(node.right, deg, varSlots)
      return (regs) => f(l(regs), r(regs))
    }
    case 'call1': {
      const a = compileAstToEval(node.arg, deg, varSlots)
      const f = RICH_FUNCTIONS_1[node.name]
      if (deg && TRIG.has(node.name)) return (regs) => f(a(regs) * DEG)
      if (deg && INVERSE_TRIG.has(node.name)) return (regs) => f(a(regs)) / DEG
      return (regs) => f(a(regs))
    }
    case 'call2': {
      const l = compileAstToEval(node.left, deg, varSlots)
      const r = compileAstToEval(node.right, deg, varSlots)
      const f = RICH_FUNCTIONS_2[node.name]
      return (regs) => f(l(regs), r(regs))
    }
    case 'deriv': {
      const bodyFn = compileAstToEval(node.body, deg, varSlots)
      const slot = varSlots.get(node.varName) ?? 0
      const h = 1e-5
      return (regs) => {
        const orig = regs[slot]
        regs[slot] = orig + h
        const fp = bodyFn(regs)
        regs[slot] = orig - h
        const fm = bodyFn(regs)
        regs[slot] = orig
        return (fp - fm) / (2 * h)
      }
    }
    case 'derivAt': {
      const bodyFn = compileAstToEval(node.body, deg, varSlots)
      const atFn = compileAstToEval(node.at, deg, varSlots)
      const slot = varSlots.get(node.varName) ?? 0
      const h = 1e-5
      return (regs) => {
        const x0 = atFn(regs)
        const orig = regs[slot]
        regs[slot] = x0 + h
        const fp = bodyFn(regs)
        regs[slot] = x0 - h
        const fm = bodyFn(regs)
        regs[slot] = orig
        return (fp - fm) / (2 * h)
      }
    }
    case 'integral': {
      const bodyFn = compileAstToEval(node.body, deg, varSlots)
      const loFn = compileAstToEval(node.lo, deg, varSlots)
      const hiFn = compileAstToEval(node.hi, deg, varSlots)
      const slot = varSlots.get('x') ?? 0
      return (regs) => {
        const a = loFn(regs)
        const b = hiFn(regs)
        if (!Number.isFinite(a) || !Number.isFinite(b)) return NaN
        const orig = regs[slot]
        const sub = 8
        const h = (b - a) / sub
        let total = 0
        for (let s = 0; s < sub; s++) {
          const sa = a + s * h
          const sb = sa + h
          const mid = 0.5 * (sa + sb)
          const half = 0.5 * (sb - sa)
          let sum = 0
          for (let k = 0; k < 12; k++) {
            regs[slot] = mid + half * GL_X[k]
            sum += GL_W[k] * bodyFn(regs)
          }
          total += half * sum
        }
        regs[slot] = orig
        return total
      }
    }
    case 'piecewise': {
      const compiledBranches = node.branches.map((b) => ({
        cond: b.cond ? compileCondition(b.cond, deg, varSlots) : null,
        fn: compileAstToEval(b.expr, deg, varSlots),
      }))
      return (regs) => {
        for (const b of compiledBranches) {
          if (!b.cond || b.cond(regs)) return b.fn(regs)
        }
        return NaN
      }
    }
  }
  return () => NaN
}

function isBytecodePure(node) {
  switch (node.type) {
    case 'num':
    case 'var':
      return true
    case 'neg':
    case 'fact':
    case 'call1':
      return isBytecodePure(node.arg)
    case 'bin':
    case 'call2':
      return isBytecodePure(node.left) && isBytecodePure(node.right)
    default:
      return false
  }
}

export function compileBytecode(node, deg, varSlots) {
  const ops = []
  const consts = []
  let maxDepth = 0
  let depth = 0
  const bump = (d) => {
    depth += d
    if (depth > maxDepth) maxDepth = depth
  }

  function emit(n) {
    switch (n.type) {
      case 'num':
        ops.push(OP_CONST, consts.length)
        consts.push(n.value)
        bump(1)
        return
      case 'var':
        ops.push(OP_VAR, varSlots.get(n.name) ?? 0)
        bump(1)
        return
      case 'neg':
        emit(n.arg)
        ops.push(OP_NEG, 0)
        return
      case 'fact':
        emit(n.arg)
        ops.push(OP_FACT, 0)
        return
      case 'bin':
        emit(n.left)
        emit(n.right)
        ops.push(
          n.op === '+'
            ? OP_ADD
            : n.op === '-'
              ? OP_SUB
              : n.op === '*'
                ? OP_MUL
                : n.op === '/'
                  ? OP_DIV
                  : OP_POW,
          0,
        )
        bump(-1)
        return
      case 'call1':
        emit(n.arg)
        ops.push(OP_FN1, FN1_INDEX[n.name])
        return
      case 'call2':
        emit(n.left)
        emit(n.right)
        ops.push(OP_FN2, FN2_INDEX[n.name])
        bump(-1)
        return
    }
  }

  emit(node)
  return {
    ops: Int32Array.from(ops),
    consts: Float64Array.from(consts),
    stack: new Float64Array(Math.max(8, maxDepth + 2)),
    deg: Boolean(deg),
  }
}

export function evalBytecode(prog, regs) {
  const { ops, consts, stack, deg } = prog
  let sp = 0
  const len = ops.length
  for (let pc = 0; pc < len; pc += 2) {
    const op = ops[pc]
    const arg = ops[pc + 1]
    switch (op) {
      case OP_CONST:
        stack[sp++] = consts[arg]
        break
      case OP_VAR:
        stack[sp++] = regs[arg]
        break
      case OP_NEG:
        stack[sp - 1] = -stack[sp - 1]
        break
      case OP_ADD:
        sp--
        stack[sp - 1] += stack[sp]
        break
      case OP_SUB:
        sp--
        stack[sp - 1] -= stack[sp]
        break
      case OP_MUL:
        sp--
        stack[sp - 1] *= stack[sp]
        break
      case OP_DIV:
        sp--
        stack[sp - 1] /= stack[sp]
        break
      case OP_POW:
        sp--
        stack[sp - 1] = Math.pow(stack[sp - 1], stack[sp])
        break
      case OP_FACT:
        stack[sp - 1] = factorial(stack[sp - 1])
        break
      case OP_FN1: {
        const tk = FN1_TRIG_KIND[arg]
        const fn = FN1_IMPL[arg]
        if (deg && tk === 1) stack[sp - 1] = fn(stack[sp - 1] * DEG)
        else if (deg && tk === 2) stack[sp - 1] = fn(stack[sp - 1]) / DEG
        else stack[sp - 1] = fn(stack[sp - 1])
        break
      }
      case OP_FN2:
        sp--
        stack[sp - 1] = FN2_IMPL[arg](stack[sp - 1], stack[sp])
        break
    }
  }
  return sp > 0 ? stack[sp - 1] : NaN
}

function compileCondition(clauses, deg, varSlots) {
  const compiled = clauses.map((c) => ({
    op: c.op,
    left: compileAstToEval(c.left, deg, varSlots),
    right: compileAstToEval(c.right, deg, varSlots),
  }))
  return (regs) => {
    for (const c of compiled) {
      const a = c.left(regs)
      const b = c.right(regs)
      if (!Number.isFinite(a) || !Number.isFinite(b)) return false
      if (c.op === '<' && !(a < b)) return false
      if (c.op === '<=' && !(a <= b)) return false
      if (c.op === '>' && !(a > b)) return false
      if (c.op === '>=' && !(a >= b)) return false
      if (c.op === '=' && !(Math.abs(a - b) <= 1e-9)) return false
    }
    return true
  }
}

/** Extract trailing domain restriction `{ 0 <= x <= 2*pi }` from a statement. */
function splitDomain(norm) {
  const trimmed = norm.trim()
  if (!trimmed.endsWith('}')) return { body: trimmed, domainText: null }
  // Find matching opening '{' for the trailing '}'
  let depth = 0
  let openIdx = -1
  for (let i = trimmed.length - 1; i >= 0; i--) {
    if (trimmed[i] === '}') depth++
    else if (trimmed[i] === '{') {
      depth--
      if (depth === 0) {
        openIdx = i
        break
      }
    }
  }
  if (openIdx <= 0) return { body: trimmed, domainText: null }
  const inside = trimmed.slice(openIdx + 1, -1)
  // If inside has ':', it's a piecewise expression, not a trailing domain restriction.
  if (inside.includes(':')) return { body: trimmed, domainText: null }
  const before = trimmed.slice(0, openIdx).trim()
  if (!before || /[+\-*/^(,=<>]$/.test(before)) return { body: trimmed, domainText: null }
  return { body: before, domainText: inside.trim() }
}

/** Split top-level comma-separated tuple `(e1, e2)` or `(e1, e2, e3)`. */
function splitTopTuple(tokens) {
  if (tokens.length < 4 || tokens[0].type !== '(' || tokens.at(-1).type !== ')') return null
  let depth = 0
  const parts = []
  let start = 1
  for (let i = 1; i < tokens.length - 1; i++) {
    const t = tokens[i].type
    if (t === '(' || t === '{') depth++
    else if (t === ')' || t === '}') {
      depth--
      if (depth < 0) return null
    } else if (t === ',' && depth === 0) {
      parts.push(tokens.slice(start, i))
      start = i + 1
    }
  }
  if (depth !== 0 || parts.length === 0) return null
  parts.push(tokens.slice(start, tokens.length - 1))
  return parts
}

/** Find top-level comparison operator (=, <, <=, >, >=). */
function findTopComparison(tokens) {
  let depth = 0
  let found = null
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i]
    if (t.type === '(' || t.type === '{') depth++
    else if (t.type === ')' || t.type === '}') depth--
    else if (t.type === 'cmp' && depth === 0) {
      if (found) return { multiple: true }
      found = { index: i, op: t.value, at: t.at }
    }
  }
  return found
}

/**
 * Compile a full list of expression rows (resolving sliders, named functions,
 * domain restrictions, 2D & 3D kinds, and auto-detected free slider params).
 */
export function compileSystem(rows, { angle = 'rad', mode = 'scientific', sliderValues = {} } = {}) {
  const deg = angle === 'deg'
  const is3d = mode === '3d'

  // Pass 1: discover named function definitions (`f(x) = ...`, `g(x, y) = ...`)
  // and slider definitions (`a = 1.94`)
  const userFnNames = new Set()
  const userFns = {}
  const explicitSliders = new Map() // name -> { value, rowIndex, min, max }

  const normalized = rows.map((row) => {
    const raw = typeof row === 'string' ? row : row.expr ?? ''
    return normalizeSource(raw)
  })

  // Quick pre-scan for user function names so tokenization recognizes f(x) and f'(x)
  for (const norm of normalized) {
    const m = norm.trim().match(/^([a-z])\s*\(\s*([a-z](?:\s*,\s*[a-z])*)\s*\)\s*=(?!=)/i)
    if (m) {
      const fnName = m[1].toLowerCase()
      if (!BASE_VAR_SET.has(fnName) && fnName !== 'e') userFnNames.add(fnName)
    }
  }

  // Parse definitions in order
  const parsedRows = normalized.map((norm, index) => {
    const trimmed = norm.trim()
    if (!trimmed) return { index, empty: true, kind: 'empty', ok: true }
    try {
      // Check named function definition: f(x) = expr  or  h(x,y) = expr
      const fnMatch = trimmed.match(/^([a-z])\s*\(\s*([a-z](?:\s*,\s*[a-z])*)\s*\)\s*=(?!=)(.*)$/i)
      if (fnMatch) {
        const fnName = fnMatch[1].toLowerCase()
        if (!BASE_VAR_SET.has(fnName) && fnName !== 'e') {
          const params = fnMatch[2].split(',').map((s) => s.trim().toLowerCase())
          const rhsRaw = fnMatch[3].trim()
          const { body: rhsBody, domainText } = splitDomain(rhsRaw)
          const rhsTokens = richTokenize(rhsBody, userFnNames)
          const bodyAst = richParseExpr(rhsTokens, rhsBody.length, userFns)
          const domainClauses = domainText
            ? parseCondition(richTokenize(domainText, userFnNames), domainText.length, userFns)
            : null
          userFns[fnName] = { params, body: bodyAst }
          return {
            index,
            ok: true,
            kind: params.length === 1 && !is3d ? 'explicit' : params.length === 2 && is3d ? 'explicit3d' : 'funcDef',
            fnName,
            params,
            ast: bodyAst,
            domainClauses,
            plotFunction: (params.length === 1 && !is3d) || (params.length === 2 && is3d),
          }
        }
      }

      // Check slider definition: a = 1.94  or  a = 1.94 [-5, 5]
      const sliderMatch = trimmed.match(
        /^([a-z])\s*=(?!=)\s*([-+]?(?:\d+\.?\d*|\.\d+))(?:\s*\[\s*([-+]?(?:\d+\.?\d*|\.\d+))\s*,\s*([-+]?(?:\d+\.?\d*|\.\d+))\s*\])?$/i,
      )
      if (sliderMatch) {
        const name = sliderMatch[1].toLowerCase()
        if (!BASE_VAR_SET.has(name) && name !== 'e') {
          const val = Number(sliderMatch[2])
          const min = sliderMatch[3] != null ? Number(sliderMatch[3]) : -10
          const max = sliderMatch[4] != null ? Number(sliderMatch[4]) : 10
          explicitSliders.set(name, { value: val, min, max, rowIndex: index })
          return { index, ok: true, kind: 'slider', name, value: val, min, max }
        }
      }

      // Check tangent(f, a) helper
      const tanMatch = trimmed.match(/^tangent\s*\(\s*([a-z])\s*,\s*(.+)\)$/i)
      if (tanMatch) {
        const fnName = tanMatch[1].toLowerCase()
        const def = userFns[fnName]
        if (!def || def.params.length !== 1) throw new ExprError(`define ${fnName}(x) first`, 0)
        const atTokens = richTokenize(tanMatch[2], userFnNames)
        const atAst = richParseExpr(atTokens, tanMatch[2].length, userFns)
        // y = f(a) + f'(a)*(x - a)
        const fAt = { type: 'usercall', name: fnName, prime: false, args: [atAst] }
        const fpAt = { type: 'usercall', name: fnName, prime: true, args: [atAst] }
        const ast = {
          type: 'bin',
          op: '+',
          left: fAt,
          right: {
            type: 'bin',
            op: '*',
            left: fpAt,
            right: { type: 'bin', op: '-', left: { type: 'var', name: 'x' }, right: atAst },
          },
        }
        return { index, ok: true, kind: 'explicit', ast, domainClauses: null }
      }

      // Split optional trailing domain `{ 0 <= θ <= 2π }`
      const { body, domainText } = splitDomain(trimmed)
      const domainClauses = domainText
        ? parseCondition(richTokenize(domainText, userFnNames), domainText.length, userFns)
        : null
      const tokens = richTokenize(body, userFnNames)

      // Check vector `vec(x, y, z)` or `vec(x, y)`
      if (tokens[0]?.type === 'fn' && tokens[0].name === 'vec') {
        const inner = splitTopTuple(tokens.slice(1))
        if (!inner || (inner.length !== 2 && inner.length !== 3)) {
          throw new ExprError('vec takes 2 or 3 components: vec(x, y, z)', 0)
        }
        const comps = inner.map((part) => richParseExpr(part, body.length, userFns))
        return {
          index,
          ok: true,
          kind: comps.length === 3 ? 'vector3d' : 'vector2d',
          comps,
          domainClauses,
        }
      }

      // Check top-level tuple: `(e1, e2)` or `(e1, e2, e3)` -> point, parametric curve, or parametric surface
      const tupleParts = splitTopTuple(tokens)
      if (tupleParts && (tupleParts.length === 2 || tupleParts.length === 3)) {
        const comps = tupleParts.map((part) => richParseExpr(part, body.length, userFns))
        const vars = new Set()
        for (const c of comps) collectVars(inlineUserCalls(c, userFns), vars)
        if (comps.length === 2) {
          const isParam = vars.has('t')
          return {
            index,
            ok: true,
            kind: isParam ? 'parametric2d' : 'point2d',
            comps,
            domainClauses,
          }
        }
        const isSurf = vars.has('u') && vars.has('v')
        const isCurve = vars.has('t') || vars.has('u')
        return {
          index,
          ok: true,
          kind: isSurf ? 'parametric3d' : isCurve ? 'curve3d' : 'point3d',
          comps,
          domainClauses,
        }
      }

      // Check top-level comparison (=, <, <=, >, >=)
      const cmp = findTopComparison(tokens)
      if (cmp?.multiple) {
        // Chained inequality like 0 <= x <= 2 -> inequality2d
        const clauses = parseCondition(tokens, body.length, userFns)
        return { index, ok: true, kind: 'inequality_chain', clauses, domainClauses }
      }
      if (cmp) {
        const lhsTokens = tokens.slice(0, cmp.index)
        const rhsTokens = tokens.slice(cmp.index + 1)
        const lhs = richParseExpr(lhsTokens, cmp.at, userFns)
        const rhs = richParseExpr(rhsTokens, body.length, userFns)
        const lhsInlined = inlineUserCalls(lhs, userFns)
        const rhsInlined = inlineUserCalls(rhs, userFns)
        const lhsVars = collectVars(lhsInlined)
        const rhsVars = collectVars(rhsInlined)

        if (cmp.op !== '=') {
          // Inequality (2D)
          // Normalize to F(x, y) op 0 where F = lhs - rhs
          const diff = { type: 'bin', op: '-', left: lhs, right: rhs }
          return {
            index,
            ok: true,
            kind: 'inequality2d',
            cmpOp: cmp.op,
            ast: diff,
            lhs,
            rhs,
            domainClauses,
          }
        }

        // Equation `lhs = rhs`: classify cleanly!
        if (lhs.type === 'var' && lhs.name === 'z' && !rhsVars.has('z')) {
          return { index, ok: true, kind: 'explicit3d', ast: rhs, domainClauses }
        }
        if (lhs.type === 'var' && lhs.name === 'y' && !rhsVars.has('y') && !rhsVars.has('z')) {
          return { index, ok: true, kind: 'explicit', ast: rhs, domainClauses }
        }
        if (lhs.type === 'var' && lhs.name === 'r' && !rhsVars.has('r')) {
          return {
            index,
            ok: true,
            kind: is3d || rhsVars.has('z') ? 'cylindrical' : 'polar',
            ast: rhs,
            domainClauses,
          }
        }
        // Check general implicit 3D vs implicit 2D
        const allVars = new Set([...lhsVars, ...rhsVars])
        const diff = { type: 'bin', op: '-', left: lhs, right: rhs }
        if (is3d || allVars.has('z')) {
          return { index, ok: true, kind: 'implicit3d', ast: diff, domainClauses }
        }
        return { index, ok: true, kind: 'implicit2d', ast: diff, domainClauses }
      }

      // Bare expression (no `=`)
      const ast = richParseExpr(tokens, body.length, userFns)
      const inlined = inlineUserCalls(ast, userFns)
      if (ast.type === 'integral') {
        return { index, ok: true, kind: 'integral', ast, domainClauses }
      }
      const vars = collectVars(inlined)
      if (is3d || vars.has('y')) {
        return { index, ok: true, kind: 'explicit3d', ast, domainClauses }
      }
      return { index, ok: true, kind: 'explicit', ast, domainClauses }
    } catch (e) {
      if (e instanceof ExprError) {
        return { index, ok: false, kind: 'error', error: { message: e.message, at: e.at } }
      }
      return { index, ok: false, kind: 'error', error: { message: String(e?.message ?? e), at: 0 } }
    }
  })

  // Pass 2: collect all free slider parameter names across all valid rows
  const paramNames = new Set(explicitSliders.keys())
  for (const r of parsedRows) {
    if (!r.ok || r.empty || r.kind === 'slider') continue
    const refs = new Set()
    if (r.ast) collectVars(inlineUserCalls(r.ast, userFns), refs)
    if (r.comps) {
      for (const c of r.comps) collectVars(inlineUserCalls(c, userFns), refs)
    }
    if (r.domainClauses) {
      for (const cl of r.domainClauses) {
        collectVars(inlineUserCalls(cl.left, userFns), refs)
        collectVars(inlineUserCalls(cl.right, userFns), refs)
      }
    }
    if (r.clauses) {
      for (const cl of r.clauses) {
        collectVars(inlineUserCalls(cl.left, userFns), refs)
        collectVars(inlineUserCalls(cl.right, userFns), refs)
      }
    }
    for (const v of refs) {
      if (!BASE_VAR_SET.has(v)) paramNames.add(v)
    }
  }

  const orderedParams = [...paramNames].sort()
  const varSlots = new Map()
  BASE_VARS.forEach((v, idx) => varSlots.set(v, idx))
  orderedParams.forEach((p, idx) => varSlots.set(p, BASE_VARS.length + idx))

  // Build live register bank (`Float64Array`) with current slider values
  const regs = new Float64Array(BASE_VARS.length + orderedParams.length)
  const sliders = orderedParams.map((name) => {
    const exp = explicitSliders.get(name)
    const value =
      typeof sliderValues[name] === 'number' && Number.isFinite(sliderValues[name])
        ? sliderValues[name]
        : exp?.value ?? 1
    regs[varSlots.get(name)] = value
    return {
      name,
      value,
      min: exp?.min ?? -10,
      max: exp?.max ?? 10,
      step: 0.05,
      explicitRow: exp?.rowIndex ?? null,
    }
  })

  // Helper to extract simple numeric domain bounds like `{ 0 <= theta <= 2*pi }`
  function extractBounds(clauses, varName) {
    if (!clauses) return null
    let min = -Infinity
    let max = Infinity
    for (const c of clauses) {
      const l = inlineUserCalls(c.left, userFns)
      const r = inlineUserCalls(c.right, userFns)
      if (l.type === 'var' && l.name === varName && !collectVars(r).has(varName)) {
        const val = compileAstToEval(r, deg, varSlots)(regs)
        if (c.op === '<=' || c.op === '<') max = Math.min(max, val)
        if (c.op === '>=' || c.op === '>') min = Math.max(min, val)
      } else if (r.type === 'var' && r.name === varName && !collectVars(l).has(varName)) {
        const val = compileAstToEval(l, deg, varSlots)(regs)
        if (c.op === '<=' || c.op === '<') min = Math.max(min, val)
        if (c.op === '>=' || c.op === '>') max = Math.min(max, val)
      }
    }
    return Number.isFinite(min) || Number.isFinite(max) ? [min, max] : null
  }

  // Pass 3: compile every row to fast evaluators sharing `regs`
  const compiledRows = parsedRows.map((r) => {
    if (!r.ok || r.empty || r.kind === 'slider' || r.kind === 'funcDef') return r
    try {
      const domainFn = r.domainClauses
        ? compileCondition(
            r.domainClauses.map((c) => ({
              op: c.op,
              left: inlineUserCalls(c.left, userFns),
              right: inlineUserCalls(c.right, userFns),
            })),
            deg,
            varSlots,
          )
        : null

      if (r.kind === 'explicit') {
        const body = inlineUserCalls(r.ast, userFns)
        const ev = compileAstToEval(body, deg, varSlots)
        const fn = (x) => {
          regs[0] = x
          if (domainFn && !domainFn(regs)) return NaN
          return ev(regs)
        }
        return { ...r, fn, evalRegs: ev, domainFn, bounds: extractBounds(r.domainClauses, 'x') }
      }
      if (r.kind === 'integral') {
        const body = inlineUserCalls(r.ast.body, userFns)
        const loEv = compileAstToEval(inlineUserCalls(r.ast.lo, userFns), deg, varSlots)
        const hiEv = compileAstToEval(inlineUserCalls(r.ast.hi, userFns), deg, varSlots)
        const bodyEv = compileAstToEval(body, deg, varSlots)
        const totalEv = compileAstToEval(inlineUserCalls(r.ast, userFns), deg, varSlots)
        const fn = (x) => {
          regs[0] = x
          return bodyEv(regs)
        }
        const getRange = () => [loEv(regs), hiEv(regs)]
        const getValue = () => totalEv(regs)
        return { ...r, fn, getRange, getValue }
      }
      if (r.kind === 'polar') {
        const ev = compileAstToEval(inlineUserCalls(r.ast, userFns), deg, varSlots)
        const bounds = extractBounds(r.domainClauses, 'theta')
        const fn = (theta) => {
          regs[4] = theta
          if (domainFn && !domainFn(regs)) return NaN
          return ev(regs)
        }
        return {
          ...r,
          fn,
          thetaMin: bounds && Number.isFinite(bounds[0]) ? bounds[0] : 0,
          thetaMax: bounds && Number.isFinite(bounds[1]) ? bounds[1] : Math.PI * 2,
        }
      }
      if (r.kind === 'parametric2d') {
        const fx = compileAstToEval(inlineUserCalls(r.comps[0], userFns), deg, varSlots)
        const fy = compileAstToEval(inlineUserCalls(r.comps[1], userFns), deg, varSlots)
        const bounds = extractBounds(r.domainClauses, 't')
        return {
          ...r,
          fn: (t) => {
            regs[5] = t
            if (domainFn && !domainFn(regs)) return [NaN, NaN]
            return [fx(regs), fy(regs)]
          },
          tMin: bounds && Number.isFinite(bounds[0]) ? bounds[0] : 0,
          tMax: bounds && Number.isFinite(bounds[1]) ? bounds[1] : Math.PI * 2,
        }
      }
      if (r.kind === 'point2d' || r.kind === 'vector2d') {
        const fx = compileAstToEval(inlineUserCalls(r.comps[0], userFns), deg, varSlots)
        const fy = compileAstToEval(inlineUserCalls(r.comps[1], userFns), deg, varSlots)
        return { ...r, evalPoint: () => [fx(regs), fy(regs)] }
      }
      if (r.kind === 'implicit2d' || r.kind === 'inequality2d') {
        const ev = compileAstToEval(inlineUserCalls(r.ast, userFns), deg, varSlots)
        const fnXY = (x, y) => {
          regs[0] = x
          regs[1] = y
          if (domainFn && !domainFn(regs)) return NaN
          return ev(regs)
        }
        return { ...r, fnXY }
      }
      if (r.kind === 'inequality_chain') {
        const testFn = compileCondition(
          r.clauses.map((c) => ({
            op: c.op,
            left: inlineUserCalls(c.left, userFns),
            right: inlineUserCalls(c.right, userFns),
          })),
          deg,
          varSlots,
        )
        return {
          ...r,
          testXY: (x, y) => {
            regs[0] = x
            regs[1] = y
            return testFn(regs)
          },
        }
      }
      if (r.kind === 'explicit3d') {
        const ev = compileAstToEval(inlineUserCalls(r.ast, userFns), deg, varSlots)
        const fnXY = (x, y) => {
          regs[0] = x
          regs[1] = y
          if (domainFn && !domainFn(regs)) return NaN
          return ev(regs)
        }
        return { ...r, fnXY }
      }
      if (r.kind === 'cylindrical') {
        const ev = compileAstToEval(inlineUserCalls(r.ast, userFns), deg, varSlots)
        const bounds = extractBounds(r.domainClauses, 'theta')
        const zBounds = extractBounds(r.domainClauses, 'z')
        const fnTZ = (theta, z) => {
          regs[4] = theta
          regs[2] = z
          if (domainFn && !domainFn(regs)) return NaN
          return ev(regs)
        }
        return {
          ...r,
          fnTZ,
          thetaMin: bounds && Number.isFinite(bounds[0]) ? bounds[0] : 0,
          thetaMax: bounds && Number.isFinite(bounds[1]) ? bounds[1] : Math.PI * 2,
          zBounds,
        }
      }
      if (r.kind === 'implicit3d') {
        const ev = compileAstToEval(inlineUserCalls(r.ast, userFns), deg, varSlots)
        const fnXYZ = (x, y, z) => {
          regs[0] = x
          regs[1] = y
          regs[2] = z
          if (domainFn && !domainFn(regs)) return NaN
          return ev(regs)
        }
        return { ...r, fnXYZ }
      }
      if (r.kind === 'parametric3d') {
        const fx = compileAstToEval(inlineUserCalls(r.comps[0], userFns), deg, varSlots)
        const fy = compileAstToEval(inlineUserCalls(r.comps[1], userFns), deg, varSlots)
        const fz = compileAstToEval(inlineUserCalls(r.comps[2], userFns), deg, varSlots)
        const uBounds = extractBounds(r.domainClauses, 'u')
        const vBounds = extractBounds(r.domainClauses, 'v')
        return {
          ...r,
          fnUV: (u, v) => {
            regs[6] = u
            regs[7] = v
            if (domainFn && !domainFn(regs)) return [NaN, NaN, NaN]
            return [fx(regs), fy(regs), fz(regs)]
          },
          uMin: uBounds && Number.isFinite(uBounds[0]) ? uBounds[0] : 0,
          uMax: uBounds && Number.isFinite(uBounds[1]) ? uBounds[1] : Math.PI * 2,
          vMin: vBounds && Number.isFinite(vBounds[0]) ? vBounds[0] : 0,
          vMax: vBounds && Number.isFinite(vBounds[1]) ? vBounds[1] : Math.PI * 2,
        }
      }
      if (r.kind === 'curve3d') {
        const fx = compileAstToEval(inlineUserCalls(r.comps[0], userFns), deg, varSlots)
        const fy = compileAstToEval(inlineUserCalls(r.comps[1], userFns), deg, varSlots)
        const fz = compileAstToEval(inlineUserCalls(r.comps[2], userFns), deg, varSlots)
        const bounds = extractBounds(r.domainClauses, 't') ?? extractBounds(r.domainClauses, 'u')
        return {
          ...r,
          fnT: (t) => {
            regs[5] = t
            regs[6] = t
            if (domainFn && !domainFn(regs)) return [NaN, NaN, NaN]
            return [fx(regs), fy(regs), fz(regs)]
          },
          tMin: bounds && Number.isFinite(bounds[0]) ? bounds[0] : -Math.PI * 2,
          tMax: bounds && Number.isFinite(bounds[1]) ? bounds[1] : Math.PI * 2,
        }
      }
      if (r.kind === 'point3d' || r.kind === 'vector3d') {
        const fx = compileAstToEval(inlineUserCalls(r.comps[0], userFns), deg, varSlots)
        const fy = compileAstToEval(inlineUserCalls(r.comps[1], userFns), deg, varSlots)
        const fz = compileAstToEval(inlineUserCalls(r.comps[2], userFns), deg, varSlots)
        return { ...r, evalPoint: () => [fx(regs), fy(regs), fz(regs)] }
      }
      return r
    } catch (e) {
      return {
        index: r.index,
        ok: false,
        kind: 'error',
        error: { message: e instanceof ExprError ? e.message : String(e?.message ?? e), at: e?.at ?? 0 },
      }
    }
  })

  return {
    rows: compiledRows,
    sliders,
    regs,
    varSlots,
    setSlider(name, value) {
      const slot = varSlots.get(name)
      if (slot != null) regs[slot] = value
    },
  }
}

/** Clean Unicode math typography preview for an expression string. */
export function formatMathPreview(source) {
  if (!source || !source.trim()) return ''
  return source
    .replace(/\btheta\b/gi, 'θ')
    .replace(/\bpi\b/gi, 'π')
    .replace(/\btau\b/gi, 'τ')
    .replace(/\bsqrt\s*\(/gi, '√(')
    .replace(/\bint\s*\(/gi, '∫(')
    .replace(/<=/g, '≤')
    .replace(/>=/g, '≥')
    .replace(/\*/g, '·')
    .replace(/-/g, '−')
    .replace(/\^2\b/g, '²')
    .replace(/\^3\b/g, '³')
    .replace(/\^4\b/g, '⁴')
}
