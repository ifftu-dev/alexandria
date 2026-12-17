//! Match-the-graph: compare 2D and 3D expressions, surfaces, inequalities,
//! sliders, and pass-through target points deterministically.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::expr::Expr;
use crate::multi::{domain_ok, CmpOp, ParsedItem};

/// Grid intervals across the range. Each interval also gets one jittered
/// point, so 2 × 200 + 1 = 401 samples in all.
pub const INTERVALS: usize = 200;
/// Values agree when |a − b| ≤ ABS_TOL + REL_TOL × max(|a|, |b|).
pub const REL_TOL: f64 = 1e-6;
pub const ABS_TOL: f64 = 1e-9;
/// Golden-ratio conjugate: fractional parts of its multiples spread evenly
/// over (0, 1) and never land on round numbers, without any randomness.
const JITTER: f64 = 0.618_033_988_749_894_9;

/// The sample points, left to right: the grid points `x_min + i·step`
/// (computed so round ranges give exact grid values) with one fixed,
/// irregularly placed point inside each interval.
pub fn sample_points(x_min: f64, x_max: f64) -> Vec<f64> {
    let n = INTERVALS as f64;
    let grid = |i: usize| (x_min * (n - i as f64) + x_max * i as f64) / n;
    let mut points = Vec::with_capacity(2 * INTERVALS + 1);
    for i in 0..INTERVALS {
        let (a, b) = (grid(i), grid(i + 1));
        let f = (i + 1) as f64 * JITTER;
        points.push(a);
        points.push(a + (f - libm::floor(f)) * (b - a));
    }
    points.push(grid(INTERVALS));
    points
}

fn jittered_axis(min: f64, max: f64, n: usize, phase: f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(n);
    let span = max - min;
    let nf = n as f64;
    for i in 0..n {
        let f = (i as f64 + 1.0) * JITTER + phase;
        let frac = f - libm::floor(f);
        out.push(min + ((i as f64 + 0.15 + 0.7 * frac) / nf) * span);
    }
    out
}

/// Where the two functions first disagree. `None` marks an undefined value.
#[derive(Debug, Clone, PartialEq)]
pub struct Mismatch {
    pub x: f64,
    pub expected: Option<f64>,
    pub got: Option<f64>,
}

/// The outcome of comparing a submission with the target.
#[derive(Debug, Clone, PartialEq)]
pub enum Comparison {
    Match,
    Differ(Mismatch),
    /// The target has no defined value anywhere in the range.
    TargetUndefined,
}

/// Bounds for 2D / 3D comparison.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
    pub z_min: f64,
    pub z_max: f64,
}

fn defined(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

fn agree(a: f64, b: f64) -> bool {
    let scale = libm::fmax(libm::fabs(a), libm::fabs(b));
    libm::fabs(a - b) <= ABS_TOL + REL_TOL * scale
}

fn agree_tol(a: f64, b: f64, tol: f64) -> bool {
    let scale = libm::fmax(libm::fabs(a), libm::fabs(b));
    libm::fabs(a - b) <= tol + libm::fmax(REL_TOL, tol) * scale
}

/// Compare `got` with the target moved by `(shift_x, shift_y)`, i.e. with
/// `target(x − shift_x) + shift_y`. They match when both are undefined at
/// the same sample points and agree within tolerance at all the others.
pub fn compare(target: &Expr, shift: (f64, f64), got: &Expr, x_min: f64, x_max: f64) -> Comparison {
    let mut target_defined = false;
    let mut first = None;
    for x in sample_points(x_min, x_max) {
        let expected = defined(target.eval(x - shift.0) + shift.1);
        let value = defined(got.eval(x));
        target_defined |= expected.is_some();
        let ok = match (expected, value) {
            (Some(a), Some(b)) => agree(a, b),
            (None, None) => true,
            _ => false,
        };
        if !ok && first.is_none() {
            first = Some(Mismatch {
                x,
                expected,
                got: value,
            });
        }
    }
    match first {
        _ if !target_defined => Comparison::TargetUndefined,
        Some(m) => Comparison::Differ(m),
        None => Comparison::Match,
    }
}

/// Evaluate any 2D item as an implicit signed residual F(x, y) = 0.
fn eval_implicit_2d(item: &ParsedItem, env: &mut BTreeMap<String, f64>, x: f64, y: f64) -> f64 {
    env.insert("x".into(), x);
    env.insert("y".into(), y);
    match item {
        ParsedItem::Implicit2D { diff, domain } => {
            if !domain_ok(domain, diff.deg, env) {
                return f64::NAN;
            }
            diff.eval(env)
        }
        ParsedItem::Explicit2D { expr, domain } => {
            if !domain_ok(domain, expr.deg, env) {
                return f64::NAN;
            }
            y - expr.eval(env)
        }
        ParsedItem::Polar {
            expr,
            domain,
            theta_min,
            theta_max,
        } => {
            let r = libm::hypot(x, y);
            let mut theta = libm::atan2(y, x);
            if theta < *theta_min {
                theta += 2.0 * core::f64::consts::PI;
            }
            if theta < *theta_min || theta > *theta_max {
                return f64::NAN;
            }
            env.insert("theta".into(), theta);
            if !domain_ok(domain, expr.deg, env) {
                return f64::NAN;
            }
            r - expr.eval(env)
        }
        _ => f64::NAN,
    }
}

/// Evaluate any 3D item as an implicit signed residual F(x, y, z) = 0.
fn eval_implicit_3d(
    item: &ParsedItem,
    env: &mut BTreeMap<String, f64>,
    x: f64,
    y: f64,
    z: f64,
) -> f64 {
    env.insert("x".into(), x);
    env.insert("y".into(), y);
    env.insert("z".into(), z);
    match item {
        ParsedItem::Implicit3D { diff, domain } => {
            if !domain_ok(domain, diff.deg, env) {
                return f64::NAN;
            }
            diff.eval(env)
        }
        ParsedItem::Explicit3D { expr, domain } => {
            if !domain_ok(domain, expr.deg, env) {
                return f64::NAN;
            }
            z - expr.eval(env)
        }
        ParsedItem::Cylindrical {
            expr,
            domain,
            theta_min,
            theta_max,
            z_bounds,
        } => {
            if let Some((zlo, zhi)) = z_bounds {
                if (zlo.is_finite() && z < *zlo) || (zhi.is_finite() && z > *zhi) {
                    return f64::NAN;
                }
            }
            let r = libm::hypot(x, y);
            let mut theta = libm::atan2(y, x);
            if theta < *theta_min {
                theta += 2.0 * core::f64::consts::PI;
            }
            if theta < *theta_min || theta > *theta_max {
                return f64::NAN;
            }
            env.insert("theta".into(), theta);
            if !domain_ok(domain, expr.deg, env) {
                return f64::NAN;
            }
            r - expr.eval(env)
        }
        _ => f64::NAN,
    }
}

fn check_zero_2d<F>(mut f: F, x: f64, y: f64, tol: f64) -> bool
where
    F: FnMut(f64, f64) -> f64,
{
    let v = f(x, y);
    if !v.is_finite() {
        return false;
    }
    let h = 1e-4;
    let gx = (f(x + h, y) - f(x - h, y)) / (2.0 * h);
    let gy = (f(x, y + h) - f(x, y - h)) / (2.0 * h);
    let gnorm = if gx.is_finite() && gy.is_finite() {
        libm::hypot(gx, gy)
    } else {
        1.0
    };
    libm::fabs(v) <= tol * (gnorm + 1.0)
}

fn check_zero_3d<F>(mut f: F, x: f64, y: f64, z: f64, tol: f64) -> bool
where
    F: FnMut(f64, f64, f64) -> f64,
{
    let v = f(x, y, z);
    if !v.is_finite() {
        return false;
    }
    let h = 1e-4;
    let gx = (f(x + h, y, z) - f(x - h, y, z)) / (2.0 * h);
    let gy = (f(x, y + h, z) - f(x, y - h, z)) / (2.0 * h);
    let gz = (f(x, y, z + h) - f(x, y, z - h)) / (2.0 * h);
    let gnorm = if gx.is_finite() && gy.is_finite() && gz.is_finite() {
        libm::sqrt(gx * gx + gy * gy + gz * gz)
    } else {
        1.0
    };
    libm::fabs(v) <= tol * (gnorm + 1.0)
}

fn bisect_2d<F>(
    mut f: F,
    mut x0: f64,
    mut y0: f64,
    mut v0: f64,
    mut x1: f64,
    mut y1: f64,
) -> (f64, f64)
where
    F: FnMut(f64, f64) -> f64,
{
    for _ in 0..16 {
        let xm = 0.5 * (x0 + x1);
        let ym = 0.5 * (y0 + y1);
        let vm = f(xm, ym);
        if !vm.is_finite() {
            break;
        }
        if (v0 <= 0.0 && vm <= 0.0) || (v0 >= 0.0 && vm >= 0.0) {
            x0 = xm;
            y0 = ym;
            v0 = vm;
        } else {
            x1 = xm;
            y1 = ym;
        }
    }
    (0.5 * (x0 + x1), 0.5 * (y0 + y1))
}

fn bisect_3d<F>(
    mut f: F,
    mut a: (f64, f64, f64),
    mut va: f64,
    mut b: (f64, f64, f64),
) -> (f64, f64, f64)
where
    F: FnMut(f64, f64, f64) -> f64,
{
    for _ in 0..14 {
        let m = (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1), 0.5 * (a.2 + b.2));
        let vm = f(m.0, m.1, m.2);
        if !vm.is_finite() {
            break;
        }
        if (va <= 0.0 && vm <= 0.0) || (va >= 0.0 && vm >= 0.0) {
            a = m;
            va = vm;
        } else {
            b = m;
        }
    }
    (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1), 0.5 * (a.2 + b.2))
}

/// Compare two 2D implicit curves symmetrically via bisected zero-crossings (invariant to scalar multiples).
fn compare_implicit_2d(
    target: &ParsedItem,
    got: &ParsedItem,
    sliders: &BTreeMap<String, f64>,
    bounds: Bounds,
    shift: (f64, f64),
    tol: f64,
) -> (Comparison, usize) {
    let n = 22usize;
    let xs = jittered_axis(bounds.x_min, bounds.x_max, n, 0.0);
    let ys = jittered_axis(bounds.y_min, bounds.y_max, n, 0.37);
    let mut env_t = BTreeMap::new();
    let mut env_g = sliders.clone();

    let mut vt = alloc::vec![f64::NAN; n * n];
    let mut vg = alloc::vec![f64::NAN; n * n];
    for (j, &y) in ys.iter().enumerate() {
        for (i, &x) in xs.iter().enumerate() {
            let idx = j * n + i;
            vt[idx] = eval_implicit_2d(target, &mut env_t, x - shift.0, y - shift.1);
            vg[idx] = eval_implicit_2d(got, &mut env_g, x, y);
        }
    }

    let mut target_crossings = 0usize;
    let mut got_crossings = 0usize;
    for j in 0..n {
        for i in 0..n {
            let idx = j * n + i;
            // Check right and up edges
            for (ni, nj) in [(i + 1, j), (i, j + 1)] {
                if ni >= n || nj >= n {
                    continue;
                }
                let nidx = nj * n + ni;
                let (a, b) = (vt[idx], vt[nidx]);
                if a.is_finite() && b.is_finite() && a * b <= 0.0 && (a != 0.0 || b != 0.0) {
                    target_crossings += 1;
                    let (rx, ry) = bisect_2d(
                        |x, y| eval_implicit_2d(target, &mut env_t, x - shift.0, y - shift.1),
                        xs[i],
                        ys[j],
                        a,
                        xs[ni],
                        ys[nj],
                    );
                    if !check_zero_2d(|x, y| eval_implicit_2d(got, &mut env_g, x, y), rx, ry, tol) {
                        return (
                            Comparison::Differ(Mismatch {
                                x: rx,
                                expected: Some(0.0),
                                got: defined(eval_implicit_2d(got, &mut env_g, rx, ry)),
                            }),
                            n * n,
                        );
                    }
                }
                let (ga, gb) = (vg[idx], vg[nidx]);
                if ga.is_finite() && gb.is_finite() && ga * gb <= 0.0 && (ga != 0.0 || gb != 0.0) {
                    got_crossings += 1;
                    let (rx, ry) = bisect_2d(
                        |x, y| eval_implicit_2d(got, &mut env_g, x, y),
                        xs[i],
                        ys[j],
                        ga,
                        xs[ni],
                        ys[nj],
                    );
                    if !check_zero_2d(
                        |x, y| eval_implicit_2d(target, &mut env_t, x - shift.0, y - shift.1),
                        rx,
                        ry,
                        tol,
                    ) {
                        return (
                            Comparison::Differ(Mismatch {
                                x: rx,
                                expected: defined(eval_implicit_2d(
                                    target,
                                    &mut env_t,
                                    rx - shift.0,
                                    ry - shift.1,
                                )),
                                got: Some(0.0),
                            }),
                            n * n,
                        );
                    }
                }
            }
        }
    }

    if target_crossings == 0 {
        return (Comparison::TargetUndefined, n * n);
    }
    if got_crossings == 0 {
        return (
            Comparison::Differ(Mismatch {
                x: 0.5 * (bounds.x_min + bounds.x_max),
                expected: Some(0.0),
                got: None,
            }),
            n * n,
        );
    }
    (Comparison::Match, n * n)
}

/// Compare two 3D implicit surfaces symmetrically via bisected edge zero-crossings.
fn compare_implicit_3d(
    target: &ParsedItem,
    got: &ParsedItem,
    sliders: &BTreeMap<String, f64>,
    bounds: Bounds,
    shift: (f64, f64, f64),
    tol: f64,
) -> (Comparison, usize) {
    let n = 11usize;
    let xs = jittered_axis(bounds.x_min, bounds.x_max, n, 0.0);
    let ys = jittered_axis(bounds.y_min, bounds.y_max, n, 0.29);
    let zs = jittered_axis(bounds.z_min, bounds.z_max, n, 0.61);
    let mut env_t = BTreeMap::new();
    let mut env_g = sliders.clone();

    let total = n * n * n;
    let mut vt = alloc::vec![f64::NAN; total];
    let mut vg = alloc::vec![f64::NAN; total];
    for (k, &z) in zs.iter().enumerate() {
        for (j, &y) in ys.iter().enumerate() {
            for (i, &x) in xs.iter().enumerate() {
                let idx = (k * n + j) * n + i;
                vt[idx] =
                    eval_implicit_3d(target, &mut env_t, x - shift.0, y - shift.1, z - shift.2);
                vg[idx] = eval_implicit_3d(got, &mut env_g, x, y, z);
            }
        }
    }

    let mut target_crossings = 0usize;
    let mut got_crossings = 0usize;
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let idx = (k * n + j) * n + i;
                let p0 = (xs[i], ys[j], zs[k]);
                for (ni, nj, nk) in [(i + 1, j, k), (i, j + 1, k), (i, j, k + 1)] {
                    if ni >= n || nj >= n || nk >= n {
                        continue;
                    }
                    let nidx = (nk * n + nj) * n + ni;
                    let p1 = (xs[ni], ys[nj], zs[nk]);
                    let (a, b) = (vt[idx], vt[nidx]);
                    if a.is_finite() && b.is_finite() && a * b <= 0.0 && (a != 0.0 || b != 0.0) {
                        target_crossings += 1;
                        if target_crossings <= 180 {
                            let (rx, ry, rz) = bisect_3d(
                                |x, y, z| {
                                    eval_implicit_3d(
                                        target,
                                        &mut env_t,
                                        x - shift.0,
                                        y - shift.1,
                                        z - shift.2,
                                    )
                                },
                                p0,
                                a,
                                p1,
                            );
                            if !check_zero_3d(
                                |x, y, z| eval_implicit_3d(got, &mut env_g, x, y, z),
                                rx,
                                ry,
                                rz,
                                tol,
                            ) {
                                return (
                                    Comparison::Differ(Mismatch {
                                        x: rx,
                                        expected: Some(0.0),
                                        got: defined(eval_implicit_3d(got, &mut env_g, rx, ry, rz)),
                                    }),
                                    total,
                                );
                            }
                        }
                    }
                    let (ga, gb) = (vg[idx], vg[nidx]);
                    if ga.is_finite()
                        && gb.is_finite()
                        && ga * gb <= 0.0
                        && (ga != 0.0 || gb != 0.0)
                    {
                        got_crossings += 1;
                        if got_crossings <= 180 {
                            let (rx, ry, rz) = bisect_3d(
                                |x, y, z| eval_implicit_3d(got, &mut env_g, x, y, z),
                                p0,
                                ga,
                                p1,
                            );
                            if !check_zero_3d(
                                |x, y, z| {
                                    eval_implicit_3d(
                                        target,
                                        &mut env_t,
                                        x - shift.0,
                                        y - shift.1,
                                        z - shift.2,
                                    )
                                },
                                rx,
                                ry,
                                rz,
                                tol,
                            ) {
                                return (
                                    Comparison::Differ(Mismatch {
                                        x: rx,
                                        expected: defined(eval_implicit_3d(
                                            target,
                                            &mut env_t,
                                            rx - shift.0,
                                            ry - shift.1,
                                            rz - shift.2,
                                        )),
                                        got: Some(0.0),
                                    }),
                                    total,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    if target_crossings == 0 {
        return (Comparison::TargetUndefined, total);
    }
    if got_crossings == 0 {
        return (
            Comparison::Differ(Mismatch {
                x: 0.5 * (bounds.x_min + bounds.x_max),
                expected: Some(0.0),
                got: None,
            }),
            total,
        );
    }
    (Comparison::Match, total)
}

fn sat_ineq(val: f64, op: CmpOp) -> Option<bool> {
    if !val.is_finite() {
        return None;
    }
    Some(match op {
        CmpOp::Lt => val < -1e-9,
        CmpOp::Le => val <= 1e-9,
        CmpOp::Gt => val > 1e-9,
        CmpOp::Ge => val >= -1e-9,
        CmpOp::Eq => libm::fabs(val) <= 1e-9,
    })
}

/// Compare any two parsed 2D or 3D items deterministically.
pub fn compare_items(
    target: &ParsedItem,
    got: &ParsedItem,
    sliders: &BTreeMap<String, f64>,
    bounds: Bounds,
    shift: (f64, f64, f64),
    tol_override: Option<f64>,
) -> (Comparison, usize) {
    let tol = tol_override.unwrap_or(1e-3);

    match (target, got) {
        (
            ParsedItem::Explicit2D {
                expr: te,
                domain: td,
            },
            ParsedItem::Explicit2D {
                expr: ge,
                domain: gd,
            },
        ) => {
            let pts = sample_points(bounds.x_min, bounds.x_max);
            let mut env_t = BTreeMap::new();
            let mut env_g = sliders.clone();
            let mut target_defined = false;
            let mut first = None;
            for &x in &pts {
                env_t.insert("x".into(), x - shift.0);
                let exp = if domain_ok(td, te.deg, &env_t) {
                    defined(te.eval(&env_t) + shift.1)
                } else {
                    None
                };
                env_g.insert("x".into(), x);
                let val = if domain_ok(gd, ge.deg, &env_g) {
                    defined(ge.eval(&env_g))
                } else {
                    None
                };
                target_defined |= exp.is_some();
                let ok = match (exp, val) {
                    (Some(a), Some(b)) => match tol_override {
                        Some(t) => agree_tol(a, b, t),
                        None => agree(a, b),
                    },
                    (None, None) => true,
                    _ => false,
                };
                if !ok && first.is_none() {
                    first = Some(Mismatch {
                        x,
                        expected: exp,
                        got: val,
                    });
                }
            }
            let cmp = match first {
                _ if !target_defined => Comparison::TargetUndefined,
                Some(m) => Comparison::Differ(m),
                None => Comparison::Match,
            };
            (cmp, pts.len())
        }

        (
            ParsedItem::Polar {
                expr: te,
                domain: td,
                theta_min: tmin,
                theta_max: tmax,
            },
            ParsedItem::Polar {
                expr: ge,
                domain: gd,
                theta_min: gmin,
                theta_max: gmax,
            },
        ) => {
            if !agree_tol(*tmin, *gmin, 1e-3) || !agree_tol(*tmax, *gmax, 1e-3) {
                return (
                    Comparison::Differ(Mismatch {
                        x: *tmin,
                        expected: Some(*tmax),
                        got: Some(*gmax),
                    }),
                    201,
                );
            }
            let n = 201usize;
            let ts = jittered_axis(*tmin, *tmax, n, 0.13);
            let mut env_t = BTreeMap::new();
            let mut env_g = sliders.clone();
            let mut target_def = false;
            for &theta in &ts {
                env_t.insert("theta".into(), theta);
                let exp = if domain_ok(td, te.deg, &env_t) {
                    defined(te.eval(&env_t))
                } else {
                    None
                };
                env_g.insert("theta".into(), theta);
                let val = if domain_ok(gd, ge.deg, &env_g) {
                    defined(ge.eval(&env_g))
                } else {
                    None
                };
                target_def |= exp.is_some();
                let ok = match (exp, val) {
                    (Some(a), Some(b)) => agree_tol(a, b, tol),
                    (None, None) => true,
                    _ => false,
                };
                if !ok {
                    return (
                        Comparison::Differ(Mismatch {
                            x: theta,
                            expected: exp,
                            got: val,
                        }),
                        n,
                    );
                }
            }
            if !target_def {
                return (Comparison::TargetUndefined, n);
            }
            (Comparison::Match, n)
        }

        (
            ParsedItem::Parametric2D {
                x_expr: tx,
                y_expr: ty,
                domain: td,
                t_min,
                t_max,
            },
            ParsedItem::Parametric2D {
                x_expr: gx,
                y_expr: gy,
                domain: gd,
                t_min: g_min,
                t_max: g_max,
            },
        ) => {
            let n = 161usize;
            let ts = jittered_axis(*t_min, *t_max, n, 0.19);
            let mut env_t = BTreeMap::new();
            let mut env_g = sliders.clone();
            let mut fwd_ok = true;
            let mut rev_ok = true;
            let mut target_def = false;
            let mut first_diff = None;
            for &t in &ts {
                env_t.insert("t".into(), t);
                let td_ok = domain_ok(td, tx.deg, &env_t);
                let ex = if td_ok {
                    defined(tx.eval(&env_t) + shift.0)
                } else {
                    None
                };
                let ey = if td_ok {
                    defined(ty.eval(&env_t) + shift.1)
                } else {
                    None
                };
                if ex.is_some() && ey.is_some() {
                    target_def = true;
                }
                let frac = (t - *t_min) / (*t_max - *t_min);
                let gt_fwd = *g_min + frac * (*g_max - *g_min);
                env_g.insert("t".into(), gt_fwd);
                let gd_ok = domain_ok(gd, gx.deg, &env_g);
                let fx = if gd_ok {
                    defined(gx.eval(&env_g))
                } else {
                    None
                };
                let fy = if gd_ok {
                    defined(gy.eval(&env_g))
                } else {
                    None
                };
                let ok_f = match (ex, ey, fx, fy) {
                    (Some(a), Some(b), Some(c), Some(d)) => {
                        agree_tol(a, c, tol) && agree_tol(b, d, tol)
                    }
                    (None, _, None, _) | (_, None, _, None) => true,
                    _ => false,
                };
                if !ok_f {
                    fwd_ok = false;
                    if first_diff.is_none() {
                        first_diff = Some(Mismatch {
                            x: t,
                            expected: ex,
                            got: fx,
                        });
                    }
                }
                let gt_rev = *g_max - frac * (*g_max - *g_min);
                env_g.insert("t".into(), gt_rev);
                let rx = defined(gx.eval(&env_g));
                let ry = defined(gy.eval(&env_g));
                let ok_r = match (ex, ey, rx, ry) {
                    (Some(a), Some(b), Some(c), Some(d)) => {
                        agree_tol(a, c, tol) && agree_tol(b, d, tol)
                    }
                    (None, _, None, _) | (_, None, _, None) => true,
                    _ => false,
                };
                if !ok_r {
                    rev_ok = false;
                }
            }
            if !target_def {
                return (Comparison::TargetUndefined, n);
            }
            if fwd_ok || rev_ok {
                (Comparison::Match, n)
            } else {
                (
                    Comparison::Differ(first_diff.unwrap_or(Mismatch {
                        x: *t_min,
                        expected: None,
                        got: None,
                    })),
                    n,
                )
            }
        }

        (
            ParsedItem::Inequality2D {
                diff: td,
                op: top,
                domain: tdom,
            },
            ParsedItem::Inequality2D {
                diff: gd,
                op: gop,
                domain: gdom,
            },
        ) => {
            // Strict vs inclusive boundary check
            let t_strict = matches!(top, CmpOp::Lt | CmpOp::Gt);
            let g_strict = matches!(gop, CmpOp::Lt | CmpOp::Gt);
            if t_strict != g_strict {
                return (
                    Comparison::Differ(Mismatch {
                        x: 0.0,
                        expected: Some(if t_strict { 0.0 } else { 1.0 }),
                        got: Some(if g_strict { 0.0 } else { 1.0 }),
                    }),
                    484,
                );
            }
            let n = 22usize;
            let xs = jittered_axis(bounds.x_min, bounds.x_max, n, 0.07);
            let ys = jittered_axis(bounds.y_min, bounds.y_max, n, 0.43);
            let mut env_t = BTreeMap::new();
            let mut env_g = sliders.clone();
            let mut valid = 0usize;
            let mut disagree = 0usize;
            let mut first = None;
            for &y in &ys {
                for &x in &xs {
                    env_t.insert("x".into(), x - shift.0);
                    env_t.insert("y".into(), y - shift.1);
                    let tv = if domain_ok(tdom, td.deg, &env_t) {
                        sat_ineq(td.eval(&env_t), *top)
                    } else {
                        None
                    };
                    env_g.insert("x".into(), x);
                    env_g.insert("y".into(), y);
                    let gv = if domain_ok(gdom, gd.deg, &env_g) {
                        sat_ineq(gd.eval(&env_g), *gop)
                    } else {
                        None
                    };
                    if tv.is_some() {
                        valid += 1;
                    }
                    if tv != gv {
                        disagree += 1;
                        if first.is_none() {
                            first = Some(Mismatch {
                                x,
                                expected: tv.map(|b| if b { 1.0 } else { 0.0 }),
                                got: gv.map(|b| if b { 1.0 } else { 0.0 }),
                            });
                        }
                    }
                }
            }
            if valid == 0 {
                return (Comparison::TargetUndefined, n * n);
            }
            if disagree * 100 <= valid * 2 {
                (Comparison::Match, n * n)
            } else {
                (
                    Comparison::Differ(first.unwrap_or(Mismatch {
                        x: 0.0,
                        expected: None,
                        got: None,
                    })),
                    n * n,
                )
            }
        }

        // Implicit 2D (or cross-form explicit/polar vs implicit)
        (ParsedItem::Implicit2D { .. }, ParsedItem::Implicit2D { .. })
        | (ParsedItem::Implicit2D { .. }, ParsedItem::Explicit2D { .. })
        | (ParsedItem::Explicit2D { .. }, ParsedItem::Implicit2D { .. })
        | (ParsedItem::Implicit2D { .. }, ParsedItem::Polar { .. })
        | (ParsedItem::Polar { .. }, ParsedItem::Implicit2D { .. }) => {
            compare_implicit_2d(target, got, sliders, bounds, (shift.0, shift.1), tol)
        }

        // 3D Explicit z = f(x, y)
        (
            ParsedItem::Explicit3D {
                expr: te,
                domain: td,
            },
            ParsedItem::Explicit3D {
                expr: ge,
                domain: gd,
            },
        ) => {
            let n = 20usize;
            let xs = jittered_axis(bounds.x_min, bounds.x_max, n, 0.11);
            let ys = jittered_axis(bounds.y_min, bounds.y_max, n, 0.53);
            let mut env_t = BTreeMap::new();
            let mut env_g = sliders.clone();
            let mut target_def = false;
            let mut first = None;
            for &y in &ys {
                for &x in &xs {
                    env_t.insert("x".into(), x - shift.0);
                    env_t.insert("y".into(), y - shift.1);
                    let exp = if domain_ok(td, te.deg, &env_t) {
                        defined(te.eval(&env_t) + shift.2)
                    } else {
                        None
                    };
                    env_g.insert("x".into(), x);
                    env_g.insert("y".into(), y);
                    let val = if domain_ok(gd, ge.deg, &env_g) {
                        defined(ge.eval(&env_g))
                    } else {
                        None
                    };
                    target_def |= exp.is_some();
                    let ok = match (exp, val) {
                        (Some(a), Some(b)) => agree_tol(a, b, tol_override.unwrap_or(1e-4)),
                        (None, None) => true,
                        _ => false,
                    };
                    if !ok && first.is_none() {
                        first = Some(Mismatch {
                            x,
                            expected: exp,
                            got: val,
                        });
                    }
                }
            }
            let cmp = match first {
                _ if !target_def => Comparison::TargetUndefined,
                Some(m) => Comparison::Differ(m),
                None => Comparison::Match,
            };
            (cmp, n * n)
        }

        // 3D Cylindrical r = f(theta, z)
        (
            ParsedItem::Cylindrical {
                expr: te,
                domain: td,
                theta_min: tmin,
                theta_max: tmax,
                z_bounds: tzb,
            },
            ParsedItem::Cylindrical {
                expr: ge,
                domain: gd,
                theta_min: gmin,
                theta_max: gmax,
                z_bounds: gzb,
            },
        ) => {
            if !agree_tol(*tmin, *gmin, 1e-3) || !agree_tol(*tmax, *gmax, 1e-3) {
                return (
                    Comparison::Differ(Mismatch {
                        x: *tmin,
                        expected: Some(*tmax),
                        got: Some(*gmax),
                    }),
                    384,
                );
            }
            let zlo = tzb
                .and_then(|(a, _)| a.is_finite().then_some(a))
                .map(|a| libm::fmax(bounds.z_min, a))
                .unwrap_or(bounds.z_min);
            let zhi = tzb
                .and_then(|(_, b)| b.is_finite().then_some(b))
                .map(|b| libm::fmin(bounds.z_max, b))
                .unwrap_or(bounds.z_max);
            let gzlo = gzb
                .and_then(|(a, _)| a.is_finite().then_some(a))
                .map(|a| libm::fmax(bounds.z_min, a))
                .unwrap_or(bounds.z_min);
            let gzhi = gzb
                .and_then(|(_, b)| b.is_finite().then_some(b))
                .map(|b| libm::fmin(bounds.z_max, b))
                .unwrap_or(bounds.z_max);
            if !agree_tol(zlo, gzlo, 1e-3) || !agree_tol(zhi, gzhi, 1e-3) {
                return (
                    Comparison::Differ(Mismatch {
                        x: zlo,
                        expected: Some(zhi),
                        got: Some(gzhi),
                    }),
                    384,
                );
            }
            let nt = 24usize;
            let nz = 16usize;
            let ts = jittered_axis(*tmin, *tmax, nt, 0.17);
            let zs = jittered_axis(zlo, zhi, nz, 0.41);
            let mut env_t = BTreeMap::new();
            let mut env_g = sliders.clone();
            let mut target_def = false;
            for &z in &zs {
                for &theta in &ts {
                    env_t.insert("theta".into(), theta);
                    env_t.insert("z".into(), z);
                    let exp = if domain_ok(td, te.deg, &env_t) {
                        defined(te.eval(&env_t))
                    } else {
                        None
                    };
                    env_g.insert("theta".into(), theta);
                    env_g.insert("z".into(), z);
                    let val = if domain_ok(gd, ge.deg, &env_g) {
                        defined(ge.eval(&env_g))
                    } else {
                        None
                    };
                    target_def |= exp.is_some();
                    let ok = match (exp, val) {
                        (Some(a), Some(b)) => agree_tol(a, b, tol),
                        (None, None) => true,
                        _ => false,
                    };
                    if !ok {
                        return (
                            Comparison::Differ(Mismatch {
                                x: theta,
                                expected: exp,
                                got: val,
                            }),
                            nt * nz,
                        );
                    }
                }
            }
            if !target_def {
                return (Comparison::TargetUndefined, nt * nz);
            }
            (Comparison::Match, nt * nz)
        }

        // 3D Parametric (x(u,v), y(u,v), z(u,v))
        (
            ParsedItem::Parametric3D {
                x_expr: tx,
                y_expr: ty,
                z_expr: tz,
                domain: td,
                u_min,
                u_max,
                v_min,
                v_max,
            },
            ParsedItem::Parametric3D {
                x_expr: gx,
                y_expr: gy,
                z_expr: gz,
                domain: gd,
                u_min: gu_min,
                u_max: gu_max,
                v_min: gv_min,
                v_max: gv_max,
            },
        ) => {
            let n = 14usize;
            let us = jittered_axis(*u_min, *u_max, n, 0.23);
            let vs = jittered_axis(*v_min, *v_max, n, 0.71);
            let mut env_t = BTreeMap::new();
            let mut env_g = sliders.clone();
            let mut target_def = false;
            for &v in &vs {
                for &u in &us {
                    env_t.insert("u".into(), u);
                    env_t.insert("v".into(), v);
                    let td_ok = domain_ok(td, tx.deg, &env_t);
                    let et = if td_ok {
                        (
                            defined(tx.eval(&env_t) + shift.0),
                            defined(ty.eval(&env_t) + shift.1),
                            defined(tz.eval(&env_t) + shift.2),
                        )
                    } else {
                        (None, None, None)
                    };
                    if et.0.is_some() && et.1.is_some() && et.2.is_some() {
                        target_def = true;
                    }
                    let fu = (u - *u_min) / (*u_max - *u_min);
                    let fv = (v - *v_min) / (*v_max - *v_min);
                    env_g.insert("u".into(), *gu_min + fu * (*gu_max - *gu_min));
                    env_g.insert("v".into(), *gv_min + fv * (*gv_max - *gv_min));
                    let gd_ok = domain_ok(gd, gx.deg, &env_g);
                    let gt = if gd_ok {
                        (
                            defined(gx.eval(&env_g)),
                            defined(gy.eval(&env_g)),
                            defined(gz.eval(&env_g)),
                        )
                    } else {
                        (None, None, None)
                    };
                    let ok = match (et, gt) {
                        ((Some(a), Some(b), Some(c)), (Some(d), Some(e), Some(f))) => {
                            agree_tol(a, d, tol) && agree_tol(b, e, tol) && agree_tol(c, f, tol)
                        }
                        ((None, _, _), (None, _, _)) => true,
                        _ => false,
                    };
                    if !ok {
                        return (
                            Comparison::Differ(Mismatch {
                                x: u,
                                expected: et.2,
                                got: gt.2,
                            }),
                            n * n,
                        );
                    }
                }
            }
            if !target_def {
                return (Comparison::TargetUndefined, n * n);
            }
            (Comparison::Match, n * n)
        }

        // Implicit 3D (and cross-form Explicit3D / Cylindrical vs Implicit3D)
        (
            ParsedItem::Implicit3D { .. }
            | ParsedItem::Explicit3D { .. }
            | ParsedItem::Cylindrical { .. },
            ParsedItem::Implicit3D { .. }
            | ParsedItem::Explicit3D { .. }
            | ParsedItem::Cylindrical { .. },
        ) => compare_implicit_3d(target, got, sliders, bounds, shift, tol),

        _ => (
            Comparison::Differ(Mismatch {
                x: 0.0,
                expected: None,
                got: None,
            }),
            0,
        ),
    }
}

/// Verify that `got` passes through every point in `points` (2D `[x, y]` or 3D `[x, y, z]`).
pub fn compare_target_points(
    got: &ParsedItem,
    sliders: &BTreeMap<String, f64>,
    points: &[Vec<f64>],
    tol: f64,
) -> (Comparison, usize) {
    if points.is_empty() {
        return (Comparison::TargetUndefined, 0);
    }
    let mut env = sliders.clone();
    for pt in points {
        match pt.as_slice() {
            [x, y] => {
                let ok = match got {
                    ParsedItem::Explicit2D { expr, domain } => {
                        env.insert("x".into(), *x);
                        if !domain_ok(domain, expr.deg, &env) {
                            false
                        } else {
                            let val = expr.eval(&env);
                            val.is_finite() && agree_tol(*y, val, tol)
                        }
                    }
                    ParsedItem::Implicit2D { .. } => check_zero_2d(
                        |px, py| eval_implicit_2d(got, &mut env, px, py),
                        *x,
                        *y,
                        tol,
                    ),
                    ParsedItem::Polar {
                        expr,
                        domain,
                        theta_min,
                        theta_max,
                    } => {
                        let r = libm::hypot(*x, *y);
                        let base = libm::atan2(*y, *x);
                        let mut hit = false;
                        for &(th_shift, r_sign) in &[
                            (0.0, 1.0),
                            (2.0 * core::f64::consts::PI, 1.0),
                            (core::f64::consts::PI, -1.0),
                            (-core::f64::consts::PI, -1.0),
                        ] {
                            let th = base + th_shift;
                            if th < *theta_min - 1e-6 || th > *theta_max + 1e-6 {
                                continue;
                            }
                            env.insert("theta".into(), th);
                            if domain_ok(domain, expr.deg, &env) {
                                let rv = expr.eval(&env);
                                if rv.is_finite() && agree_tol(r * r_sign, rv, tol) {
                                    hit = true;
                                    break;
                                }
                            }
                        }
                        hit
                    }
                    ParsedItem::Inequality2D { diff, op, domain } => {
                        env.insert("x".into(), *x);
                        env.insert("y".into(), *y);
                        domain_ok(domain, diff.deg, &env)
                            && sat_ineq(diff.eval(&env), *op) == Some(true)
                    }
                    _ => false,
                };
                if !ok {
                    let actual = match got {
                        ParsedItem::Explicit2D { expr, .. } => {
                            env.insert("x".into(), *x);
                            defined(expr.eval(&env))
                        }
                        _ => None,
                    };
                    return (
                        Comparison::Differ(Mismatch {
                            x: *x,
                            expected: Some(*y),
                            got: actual,
                        }),
                        points.len(),
                    );
                }
            }
            [x, y, z] => {
                let ok = match got {
                    ParsedItem::Explicit3D { expr, domain } => {
                        env.insert("x".into(), *x);
                        env.insert("y".into(), *y);
                        if !domain_ok(domain, expr.deg, &env) {
                            false
                        } else {
                            let val = expr.eval(&env);
                            val.is_finite() && agree_tol(*z, val, tol)
                        }
                    }
                    ParsedItem::Implicit3D { .. } | ParsedItem::Cylindrical { .. } => {
                        check_zero_3d(
                            |px, py, pz| eval_implicit_3d(got, &mut env, px, py, pz),
                            *x,
                            *y,
                            *z,
                            tol,
                        )
                    }
                    _ => false,
                };
                if !ok {
                    let actual = match got {
                        ParsedItem::Explicit3D { expr, .. } => {
                            env.insert("x".into(), *x);
                            env.insert("y".into(), *y);
                            defined(expr.eval(&env))
                        }
                        _ => None,
                    };
                    return (
                        Comparison::Differ(Mismatch {
                            x: *x,
                            expected: Some(*z),
                            got: actual,
                        }),
                        points.len(),
                    );
                }
            }
            _ => {
                return (
                    Comparison::Differ(Mismatch {
                        x: 0.0,
                        expected: None,
                        got: None,
                    }),
                    points.len(),
                );
            }
        }
    }
    (Comparison::Match, points.len())
}

/// Compare submitted slider values directly against expected target slider values.
pub fn compare_slider_map(
    target: &BTreeMap<String, f64>,
    got: &BTreeMap<String, f64>,
    tol: f64,
) -> (Comparison, usize) {
    if target.is_empty() {
        return (Comparison::TargetUndefined, 0);
    }
    for (idx, (k, &expected)) in target.iter().enumerate() {
        let actual = got.get(k).copied().filter(|v| v.is_finite());
        let ok = match actual {
            Some(v) => agree_tol(expected, v, tol),
            None => false,
        };
        if !ok {
            return (
                Comparison::Differ(Mismatch {
                    x: idx as f64,
                    expected: Some(expected),
                    got: actual,
                }),
                target.len(),
            );
        }
    }
    (Comparison::Match, target.len())
}
