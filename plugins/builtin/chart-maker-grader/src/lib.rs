//! Alexandria Chart Maker grader: match 2D/3D graphs, sliders, and target points.
//!
//! Compiles to `wasm32-unknown-unknown` and runs inside the host's
//! deterministic Wasmtime sandbox, exactly like the MCQ grader.
//!
//! ABI v1 (frozen):
//!
//! ```text
//! (export "alex_alloc"   (func (param i32) (result i32)))
//! (export "alex_dealloc" (func (param i32 i32)))
//! (export "alex_grade"   (func (param i32 i32) (result i64)))
//! (export "alex_probe"   (func (param i32 i32) (result i64)))  ; optional
//! ```
//!
//! Supports all Chart Maker challenge types:
//! - `match` (default): 2D explicit `y = f(x)`, polar `r = f(θ)`, parametric
//!   `(x(t), y(t))`, implicit `F(x, y) = 0`, inequalities `<, <=, >, >=`.
//! - `match3d`: 3D explicit `z = f(x, y)`, cylindrical `r = f(θ, z)`,
//!   parametric `(x(u,v), y(u,v), z(u,v))`, implicit `F(x, y, z) = 0`.
//! - `sliders`: parameterised `template` evaluated with submitted `sliders`
//!   against `target` (or direct `target_sliders` map).
//! - `points`: verifies the learner's 2D or 3D graph passes through every
//!   point in `target_points`.
//!
//! Determinism: no clock, RNG or imports. Sample points are fixed; maths is
//! pure-Rust `libm`.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod expr;
pub mod grade;
pub mod multi;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use expr::{Angle, Expr};
use grade::{Bounds, Comparison};
use multi::ParsedItem;

/// The grade envelope, and the probe envelope, which adds `seed`.
#[derive(Deserialize)]
struct Envelope {
    version: String,
    content: Fields,
    #[serde(default)]
    submission: SubmissionIn,
    #[serde(default)]
    seed: u64,
}

/// The challenge fields. `grader_private` may carry any of them; its values
/// win over the top-level ones.
#[derive(Deserialize, Default)]
struct Fields {
    target: Option<String>,
    template: Option<String>,
    challenge_type: Option<String>,
    mode: Option<String>,
    mode_lock: Option<String>,
    x_min: Option<f64>,
    x_max: Option<f64>,
    y_min: Option<f64>,
    y_max: Option<f64>,
    z_min: Option<f64>,
    z_max: Option<f64>,
    angle: Option<String>,
    tolerance: Option<f64>,
    target_shift: Option<Shift>,
    target_sliders: Option<BTreeMap<String, f64>>,
    target_points: Option<Vec<Vec<f64>>>,
    grader_private: Option<alloc::boxed::Box<Fields>>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Deserialize, Serialize, Default, Clone, Copy)]
struct Shift {
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    z: f64,
}

#[derive(Deserialize, Default)]
struct SubmissionIn {
    expression: Option<String>,
    #[serde(default)]
    sliders: BTreeMap<String, f64>,
}

#[derive(Serialize)]
struct ScoreRecord {
    version: &'static str,
    score: f64,
    details: Details,
}

/// A comparison fills `samples` and `mismatch` (null on a match); a failure
/// fills `error`, and `field` and `at` for an expression that does not parse.
#[derive(Serialize, Default)]
struct Details {
    matched: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    samples: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mismatch: Option<Option<MismatchOut>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<usize>,
}

#[derive(Serialize)]
struct MismatchOut {
    x: f64,
    expected: Option<f64>,
    got: Option<f64>,
}

/// Why grading stopped: the message, and for an expression that does not
/// parse, which field and where.
struct Failure {
    error: String,
    field: Option<&'static str>,
    at: Option<usize>,
}

impl From<String> for Failure {
    fn from(error: String) -> Self {
        Failure {
            error,
            field: None,
            at: None,
        }
    }
}

impl From<&str> for Failure {
    fn from(error: &str) -> Self {
        String::from(error).into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChallengeKind {
    Match2D,
    Match3D,
    Sliders,
    Points,
}

struct MergedConfig {
    kind: ChallengeKind,
    is_3d: bool,
    target: Option<String>,
    template: Option<String>,
    target_sliders: Option<BTreeMap<String, f64>>,
    target_points: Option<Vec<Vec<f64>>>,
    bounds: Bounds,
    angle: Angle,
    shift: (f64, f64, f64),
    tolerance: Option<f64>,
}

fn parse_legacy(field: &'static str, source: &str, angle: Angle) -> Result<Expr, Failure> {
    expr::compile(source, angle).map_err(|e| Failure {
        error: format!("{field}: {}", e.message),
        field: Some(field),
        at: Some(e.at),
    })
}

fn parse_rich(
    field: &'static str,
    source: &str,
    angle: Angle,
    is_3d: bool,
) -> Result<ParsedItem, Failure> {
    multi::parse_item(source, angle, is_3d).map_err(|e| Failure {
        error: format!("{field}: {}", e.message),
        field: Some(field),
        at: Some(e.at),
    })
}

fn merge_config(content: Fields) -> Result<MergedConfig, Failure> {
    let private = content.grader_private.map(|p| *p).unwrap_or_default();
    let target = private.target.or(content.target);
    let template = private.template.or(content.template);
    let challenge_type = private.challenge_type.or(content.challenge_type);
    let mode = private.mode.or(content.mode);
    let mode_lock = private.mode_lock.or(content.mode_lock);
    let target_sliders = private.target_sliders.or(content.target_sliders);
    let target_points = private.target_points.or(content.target_points);
    let tolerance = private.tolerance.or(content.tolerance);

    let angle = match private.angle.or(content.angle).as_deref() {
        None | Some("rad") => Angle::Rad,
        Some("deg") => Angle::Deg,
        Some(other) => return Err(format!("unknown angle unit '{other}'").into()),
    };

    let mode_is_3d = mode.as_deref() == Some("3d") || mode_lock.as_deref() == Some("3d");
    let points_are_3d = target_points
        .as_ref()
        .and_then(|pts| pts.first())
        .is_some_and(|p| p.len() == 3);

    let kind = match challenge_type.as_deref() {
        Some("match") => ChallengeKind::Match2D,
        Some("match3d") => ChallengeKind::Match3D,
        Some("sliders") => ChallengeKind::Sliders,
        Some("points") => ChallengeKind::Points,
        Some(other) => return Err(format!("unknown challenge_type '{other}'").into()),
        None => {
            if target_sliders.is_some() {
                ChallengeKind::Sliders
            } else if target_points.as_ref().is_some_and(|p| !p.is_empty()) {
                ChallengeKind::Points
            } else if mode_is_3d {
                ChallengeKind::Match3D
            } else {
                ChallengeKind::Match2D
            }
        }
    };

    let is_3d = kind == ChallengeKind::Match3D || mode_is_3d || points_are_3d;
    let default_span = if is_3d { 5.0 } else { 10.0 };

    let x_min = private.x_min.or(content.x_min).unwrap_or(-default_span);
    let x_max = private.x_max.or(content.x_max).unwrap_or(default_span);
    let y_min = private.y_min.or(content.y_min).unwrap_or(-default_span);
    let y_max = private.y_max.or(content.y_max).unwrap_or(default_span);
    let z_min = private.z_min.or(content.z_min).unwrap_or(-default_span);
    let z_max = private.z_max.or(content.z_max).unwrap_or(default_span);

    if !(x_min.is_finite() && x_max.is_finite() && x_min < x_max) {
        return Err("x_min must be below x_max".into());
    }
    if !(y_min.is_finite() && y_max.is_finite() && y_min < y_max) {
        return Err("y_min must be below y_max".into());
    }
    if !(z_min.is_finite() && z_max.is_finite() && z_min < z_max) {
        return Err("z_min must be below z_max".into());
    }

    let shift = private
        .target_shift
        .or(content.target_shift)
        .unwrap_or_default();
    if !(shift.x.is_finite() && shift.y.is_finite() && shift.z.is_finite()) {
        return Err("target_shift must be finite".into());
    }

    if let Some(t) = tolerance {
        if !t.is_finite() || t <= 0.0 {
            return Err("tolerance must be a positive finite number".into());
        }
    }

    Ok(MergedConfig {
        kind,
        is_3d,
        target,
        template,
        target_sliders,
        target_points,
        bounds: Bounds {
            x_min,
            x_max,
            y_min,
            y_max,
            z_min,
            z_max,
        },
        angle,
        shift: (shift.x, shift.y, shift.z),
        tolerance,
    })
}

fn outcome_to_details(cmp: Comparison, samples: usize) -> Result<Details, Failure> {
    match cmp {
        Comparison::TargetUndefined => Err("the target is undefined across the whole range".into()),
        Comparison::Match => Ok(Details {
            matched: true,
            samples: Some(samples),
            mismatch: Some(None),
            ..Details::default()
        }),
        Comparison::Differ(m) => Ok(Details {
            samples: Some(samples),
            mismatch: Some(Some(MismatchOut {
                x: m.x,
                expected: m.expected,
                got: m.got,
            })),
            ..Details::default()
        }),
    }
}

fn looks_like_legacy_1d(s: &str) -> bool {
    !s.chars()
        .any(|c| matches!(c, '=' | '<' | '>' | '{' | '}' | ':' | 'θ'))
        && !s.contains("theta")
        && !s.contains("deriv")
        && !s.contains("int(")
}

fn grade_inner(bytes: &[u8]) -> Result<Details, Failure> {
    let input: Envelope = serde_json::from_slice(bytes).map_err(|e| {
        format!(
            "invalid grade input at line {} column {}",
            e.line(),
            e.column()
        )
    })?;
    if input.version != "1" {
        return Err(format!("unsupported input version '{}'", input.version).into());
    }
    let cfg = merge_config(input.content)?;

    match cfg.kind {
        ChallengeKind::Points => {
            let points = cfg
                .target_points
                .filter(|p| !p.is_empty())
                .ok_or("invalid content: missing target_points")?;
            let expression = input
                .submission
                .expression
                .ok_or("invalid submission: missing expression")?;
            let got = parse_rich("expression", &expression, cfg.angle, cfg.is_3d)?;
            let tol = cfg.tolerance.unwrap_or(1e-3);
            let (cmp, samples) =
                grade::compare_target_points(&got, &input.submission.sliders, &points, tol);
            outcome_to_details(cmp, samples)
        }

        ChallengeKind::Sliders => {
            // If a target expression is given, evaluate template (or submission expression)
            // with submitted sliders and compare graphs (allows equivalent parameter combos!).
            if let Some(target_src) = cfg.target.as_deref().filter(|s| !s.trim().is_empty()) {
                let tmpl_src = cfg
                    .template
                    .as_deref()
                    .or(input.submission.expression.as_deref())
                    .ok_or("invalid submission: missing template or expression")?;
                let target_item = parse_rich("target", target_src, cfg.angle, cfg.is_3d)?;
                let got_item = parse_rich("expression", tmpl_src, cfg.angle, cfg.is_3d)?;
                let (cmp, samples) = grade::compare_items(
                    &target_item,
                    &got_item,
                    &input.submission.sliders,
                    cfg.bounds,
                    cfg.shift,
                    Some(cfg.tolerance.unwrap_or(1e-2)),
                );
                return outcome_to_details(cmp, samples);
            }
            let target_map = cfg
                .target_sliders
                .ok_or("invalid content: missing target or target_sliders")?;
            let tol = cfg.tolerance.unwrap_or(1e-2);
            let (cmp, samples) =
                grade::compare_slider_map(&target_map, &input.submission.sliders, tol);
            outcome_to_details(cmp, samples)
        }

        ChallengeKind::Match3D => {
            let target_src = cfg.target.ok_or("invalid content: missing target")?;
            let expression = input
                .submission
                .expression
                .ok_or("invalid submission: missing expression")?;
            let target_item = parse_rich("target", &target_src, cfg.angle, true)?;
            let got_item = parse_rich("expression", &expression, cfg.angle, true)?;
            let (cmp, samples) = grade::compare_items(
                &target_item,
                &got_item,
                &input.submission.sliders,
                cfg.bounds,
                cfg.shift,
                cfg.tolerance,
            );
            outcome_to_details(cmp, samples)
        }

        ChallengeKind::Match2D => {
            let target_src = cfg.target.ok_or("invalid content: missing target")?;
            let expression = input
                .submission
                .expression
                .ok_or("invalid submission: missing expression")?;

            // Fast, byte-exact legacy 1D path when target and submission are standard y = f(x)
            if input.submission.sliders.is_empty()
                && cfg.tolerance.is_none()
                && looks_like_legacy_1d(&target_src)
                && looks_like_legacy_1d(&expression)
            {
                if let Ok(target_1d) = expr::compile(&target_src, cfg.angle) {
                    let got_1d = parse_legacy("expression", &expression, cfg.angle)?;
                    let samples = grade::sample_points(cfg.bounds.x_min, cfg.bounds.x_max).len();
                    let cmp = grade::compare(
                        &target_1d,
                        (cfg.shift.0, cfg.shift.1),
                        &got_1d,
                        cfg.bounds.x_min,
                        cfg.bounds.x_max,
                    );
                    return outcome_to_details(cmp, samples);
                }
                // Check if target itself has a legacy parse error (and is not a valid rich expr)
                if multi::parse_item(&target_src, cfg.angle, false).is_err() {
                    let _ = parse_legacy("target", &target_src, cfg.angle)?;
                }
            }

            let target_item = parse_rich("target", &target_src, cfg.angle, false)?;
            let got_item = parse_rich("expression", &expression, cfg.angle, false)?;
            let (cmp, samples) = grade::compare_items(
                &target_item,
                &got_item,
                &input.submission.sliders,
                cfg.bounds,
                cfg.shift,
                cfg.tolerance,
            );
            outcome_to_details(cmp, samples)
        }
    }
}

/// Grade one JSON input envelope and return the JSON output envelope.
pub fn grade_json(bytes: &[u8]) -> Vec<u8> {
    let details = grade_inner(bytes).unwrap_or_else(|f| Details {
        error: Some(f.error),
        field: f.field,
        at: f.at,
        ..Details::default()
    });
    let record = ScoreRecord {
        version: "1",
        score: if details.matched { 1.0 } else { 0.0 },
        details,
    };
    serde_json::to_vec(&record).unwrap_or_else(|_| {
        br#"{"version":"1","score":0.0,"details":{"error":"serialize"}}"#.to_vec()
    })
}

unsafe fn read_input(ptr: i32, len: i32) -> Vec<u8> {
    if ptr <= 0 || len <= 0 {
        return Vec::new();
    }
    core::slice::from_raw_parts(ptr as *const u8, len as usize).to_vec()
}

/// Pack an output buffer as `(ptr << 32) | len` and leak it for the host.
fn pack_output(bytes: Vec<u8>) -> i64 {
    let len = bytes.len() as i64;
    let ptr = bytes.as_ptr() as i64;
    core::mem::forget(bytes);
    ((ptr & 0xFFFF_FFFF) << 32) | (len & 0xFFFF_FFFF)
}

/// Host-callable allocator: a buffer the host may write `len` bytes into.
#[no_mangle]
pub extern "C" fn alex_alloc(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let mut buf: Vec<u8> = Vec::with_capacity(len as usize);
    let ptr = buf.as_mut_ptr();
    core::mem::forget(buf);
    ptr as i32
}

/// Frees a buffer from `alex_alloc`.
///
/// # Safety
/// `ptr`/`len` must come from a prior `alex_alloc(len)` call.
#[no_mangle]
pub unsafe extern "C" fn alex_dealloc(ptr: i32, len: i32) {
    if ptr <= 0 || len <= 0 {
        return;
    }
    let _ = Vec::from_raw_parts(ptr as *mut u8, len as usize, len as usize);
}

/// Reads `len` bytes at `ptr`, grades, and returns `(out_ptr << 32) | out_len`.
#[no_mangle]
pub extern "C" fn alex_grade(ptr: i32, len: i32) -> i64 {
    // SAFETY: the host wrote `len` bytes at `ptr` via `alex_alloc`.
    let input = unsafe { read_input(ptr, len) };
    pack_output(grade_json(&input))
}

/// Horizontal and vertical moves a probe picks from; `seed % 30` chooses
/// the first one tried.
const SHIFT_X: [f64; 6] = [1.0, -1.0, 2.0, -2.0, 3.0, -3.0];
const SHIFT_Y: [f64; 5] = [1.0, -1.0, 2.0, -2.0, 0.0];
const SHIFT_Z: [f64; 3] = [1.0, -1.0, 2.0];
const PROBE_TIME_BOX_MS: u64 = 60_000;

#[derive(Serialize)]
struct ProbeRecord {
    version: &'static str,
    question: Option<Question>,
    expectation: Option<Expectation>,
    time_box_ms: u64,
    pass_score: f64,
}

/// What the learner sees: the move, their own expression to start from,
/// and the chart settings. Never the target.
#[derive(Serialize)]
struct Question {
    probe: &'static str,
    prompt: String,
    shift: Shift,
    expression: String,
    x_min: f64,
    x_max: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    y_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    z_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    z_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<&'static str>,
    angle: &'static str,
}

/// Private to the host; merged over the question for grading.
#[derive(Serialize)]
struct Expectation {
    target: String,
    target_shift: Shift,
    #[serde(skip_serializing_if = "Option::is_none")]
    challenge_type: Option<&'static str>,
}

fn units(n: f64, positive: &str, negative: &str) -> String {
    let k = libm::fabs(n) as u64;
    let unit = if k == 1 { "unit" } else { "units" };
    let way = if n > 0.0 { positive } else { negative };
    format!("{k} {unit} {way}")
}

fn shift_prompt(dx: f64, dy: f64) -> String {
    let horizontal = units(dx, "right", "left");
    if dy == 0.0 {
        format!("Move your graph {horizontal}.")
    } else {
        format!(
            "Move your graph {horizontal} and {}.",
            units(dy, "up", "down")
        )
    }
}

fn shift_prompt_3d(dx: f64, dy: f64, dz: f64) -> String {
    let mut parts = Vec::new();
    if dx != 0.0 {
        parts.push(units(dx, "along +x", "along -x"));
    }
    if dy != 0.0 {
        parts.push(units(dy, "along +y", "along -y"));
    }
    if dz != 0.0 {
        parts.push(units(dz, "up (+z)", "down (-z)"));
    }
    format!("Move your 3D surface {}.", parts.join(", "))
}

/// A probe asking the learner to move their graph (2D or 3D). `None` declines.
fn shift_probe(bytes: &[u8]) -> Option<ProbeRecord> {
    let input: Envelope = serde_json::from_slice(bytes).ok()?;
    if input.version != "1" {
        return None;
    }
    let cfg = merge_config(input.content).ok()?;
    let target_src = cfg.target?;
    let expression = input.submission.expression.unwrap_or_default();
    let angle = match cfg.angle {
        Angle::Rad => "rad",
        Angle::Deg => "deg",
    };

    if cfg.kind == ChallengeKind::Match3D {
        let target_item = multi::parse_item(&target_src, cfg.angle, true).ok()?;
        let learner = multi::parse_item(&expression, cfg.angle, true).ok();
        let baseline = learner.as_ref().unwrap_or(&target_item);
        let count = SHIFT_X.len() * SHIFT_Y.len() * SHIFT_Z.len();
        let start = (input.seed % count as u64) as usize;
        let (dx, dy, dz) = (0..count)
            .map(|i| {
                let k = (start + i) % count;
                let ix = k % SHIFT_X.len();
                let iy = (k / SHIFT_X.len()) % SHIFT_Y.len();
                let iz = k / (SHIFT_X.len() * SHIFT_Y.len());
                (SHIFT_X[ix], SHIFT_Y[iy], SHIFT_Z[iz])
            })
            .find(|&(dx, dy, dz)| {
                let moved = (cfg.shift.0 + dx, cfg.shift.1 + dy, cfg.shift.2 + dz);
                let (cmp, _) = grade::compare_items(
                    &target_item,
                    baseline,
                    &input.submission.sliders,
                    cfg.bounds,
                    moved,
                    cfg.tolerance,
                );
                cmp != Comparison::Match
            })?;
        return Some(ProbeRecord {
            version: "1",
            question: Some(Question {
                probe: "shift3d",
                prompt: shift_prompt_3d(dx, dy, dz),
                shift: Shift {
                    x: dx,
                    y: dy,
                    z: dz,
                },
                expression,
                x_min: cfg.bounds.x_min,
                x_max: cfg.bounds.x_max,
                y_min: Some(cfg.bounds.y_min),
                y_max: Some(cfg.bounds.y_max),
                z_min: Some(cfg.bounds.z_min),
                z_max: Some(cfg.bounds.z_max),
                mode: Some("3d"),
                angle,
            }),
            expectation: Some(Expectation {
                target: target_src,
                target_shift: Shift {
                    x: cfg.shift.0 + dx,
                    y: cfg.shift.1 + dy,
                    z: cfg.shift.2 + dz,
                },
                challenge_type: Some("match3d"),
            }),
            time_box_ms: PROBE_TIME_BOX_MS,
            pass_score: 1.0,
        });
    }

    if cfg.kind != ChallengeKind::Match2D {
        return None;
    }

    let target_1d = expr::compile(&target_src, cfg.angle).ok()?;
    let learner = expr::compile(&expression, cfg.angle).ok();
    let baseline = learner.as_ref().unwrap_or(&target_1d);
    let count = SHIFT_X.len() * SHIFT_Y.len();
    let start = (input.seed % count as u64) as usize;
    let (dx, dy) = (0..count)
        .map(|i| {
            let k = (start + i) % count;
            (SHIFT_X[k % SHIFT_X.len()], SHIFT_Y[k / SHIFT_X.len()])
        })
        .find(|&(dx, dy)| {
            let moved = (cfg.shift.0 + dx, cfg.shift.1 + dy);
            grade::compare(
                &target_1d,
                moved,
                baseline,
                cfg.bounds.x_min,
                cfg.bounds.x_max,
            ) != Comparison::Match
        })?;
    Some(ProbeRecord {
        version: "1",
        question: Some(Question {
            probe: "shift",
            prompt: shift_prompt(dx, dy),
            shift: Shift {
                x: dx,
                y: dy,
                z: 0.0,
            },
            expression,
            x_min: cfg.bounds.x_min,
            x_max: cfg.bounds.x_max,
            y_min: None,
            y_max: None,
            z_min: None,
            z_max: None,
            mode: None,
            angle,
        }),
        expectation: Some(Expectation {
            target: target_src,
            target_shift: Shift {
                x: cfg.shift.0 + dx,
                y: cfg.shift.1 + dy,
                z: 0.0,
            },
            challenge_type: None,
        }),
        time_box_ms: PROBE_TIME_BOX_MS,
        pass_score: 1.0,
    })
}

/// Build the probe for one JSON probe envelope (`{"version":"1","content",
/// "submission","seed"}`) and return the JSON probe record.
pub fn probe_json(bytes: &[u8]) -> Vec<u8> {
    let record = shift_probe(bytes).unwrap_or(ProbeRecord {
        version: "1",
        question: None,
        expectation: None,
        time_box_ms: 0,
        pass_score: 1.0,
    });
    serde_json::to_vec(&record).unwrap_or_default()
}

/// Optional probe entry point; same calling convention as `alex_grade`.
#[no_mangle]
pub extern "C" fn alex_probe(ptr: i32, len: i32) -> i64 {
    // SAFETY: the host wrote `len` bytes at `ptr` via `alex_alloc`.
    let input = unsafe { read_input(ptr, len) };
    pack_output(probe_json(&input))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn grade(content: Value, submission: Value) -> Value {
        let input = serde_json::to_vec(&json!({
            "version": "1",
            "content": content,
            "submission": submission,
        }))
        .unwrap();
        serde_json::from_slice(&grade_json(&input)).unwrap()
    }

    fn matches(target: &str, expression: &str) -> bool {
        let out = grade(
            json!({ "target": target }),
            json!({ "expression": expression }),
        );
        assert!(out["details"].get("error").is_none(), "{out}");
        out["score"].as_f64().unwrap() == 1.0
    }

    #[test]
    fn equivalent_forms_match() {
        assert!(matches("2sin(x)", "sin(x)+sin(x)"));
        assert!(matches("x^2+2x+1", "(x+1)^2"));
        assert!(matches("tan(x)", "sin(x)/cos(x)"));
        assert!(matches("ln(x^2)", "2ln(abs(x))"));
        assert!(matches("√(x^2-1)", "sqrt((x-1)(x+1))"));
        assert!(matches("1/x", "x^-1"));
    }

    #[test]
    fn a_small_offset_does_not_match() {
        assert!(!matches("x^2", "x^2+0.1"));
        assert!(!matches("πx", "3.14x"));
    }

    #[test]
    fn domain_differences_fail() {
        assert!(!matches("sqrt(x)", "sqrt(abs(x))"));
        assert!(!matches("sqrt(abs(x))", "sqrt(x)"));
        assert!(!matches("ln(x)", "ln(abs(x))"));
    }

    #[test]
    fn a_mismatch_reports_the_first_differing_point() {
        let out = grade(
            json!({ "target": "x^2" }),
            json!({ "expression": "x^2+0.1" }),
        );
        assert_eq!(out["score"], 0.0);
        assert_eq!(out["details"]["matched"], false);
        assert_eq!(out["details"]["samples"], 401);
        assert_eq!(out["details"]["mismatch"]["x"], -10.0);
        assert_eq!(out["details"]["mismatch"]["expected"], 100.0);
        assert_eq!(out["details"]["mismatch"]["got"], 100.1);

        let domain = grade(
            json!({ "target": "sqrt(x)" }),
            json!({ "expression": "sqrt(abs(x))" }),
        );
        assert_eq!(domain["details"]["mismatch"]["x"], -10.0);
        assert_eq!(domain["details"]["mismatch"]["expected"], Value::Null);
        assert!(domain["details"]["mismatch"]["got"].as_f64().unwrap() > 3.16);
    }

    #[test]
    fn a_match_reports_the_samples() {
        let out = grade(json!({ "target": "x" }), json!({ "expression": "x" }));
        assert_eq!(
            out,
            json!({
                "version": "1",
                "score": 1.0,
                "details": { "matched": true, "samples": 401, "mismatch": null },
            })
        );
    }

    #[test]
    fn the_range_limits_where_functions_are_compared() {
        let content = |a: f64, b: f64| json!({ "target": "abs(x)", "x_min": a, "x_max": b });
        let sub = json!({ "expression": "x" });
        assert_eq!(grade(content(0.0, 5.0), sub.clone())["score"], 1.0);
        assert_eq!(grade(content(-1.0, 5.0), sub)["score"], 0.0);
    }

    #[test]
    fn degrees_apply_to_both_functions() {
        let content = json!({ "target": "sin(x)", "angle": "deg", "x_min": -360, "x_max": 360 });
        assert_eq!(
            grade(content.clone(), json!({ "expression": "cos(90-x)" }))["score"],
            1.0
        );
        assert_eq!(
            grade(content, json!({ "expression": "sin(180-x)" }))["score"],
            1.0
        );
        assert_eq!(
            grade(
                json!({ "target": "sin(x)" }),
                json!({ "expression": "cos(90-x)" })
            )["score"],
            0.0
        );
    }

    #[test]
    fn the_target_may_sit_in_grader_private() {
        let content = json!({ "x_min": 0, "grader_private": { "target": "sqrt(x)" } });
        assert_eq!(
            grade(content.clone(), json!({ "expression": "x^0.5" }))["score"],
            1.0
        );
        assert_eq!(grade(content, json!({ "expression": "x" }))["score"], 0.0);
    }

    #[test]
    fn a_target_shift_moves_the_expected_graph() {
        let content = json!({ "target": "x^2", "target_shift": { "x": 2, "y": -1 } });
        assert_eq!(
            grade(content.clone(), json!({ "expression": "(x-2)^2-1" }))["score"],
            1.0
        );
        assert_eq!(grade(content, json!({ "expression": "x^2" }))["score"], 0.0);
    }

    #[test]
    fn an_expression_that_does_not_parse_names_the_field_and_position() {
        let out = grade(json!({ "target": "x" }), json!({ "expression": "sin(x" }));
        assert_eq!(out["score"], 0.0);
        assert_eq!(out["details"]["error"], "expression: close the bracket");
        assert_eq!(out["details"]["field"], "expression");
        assert_eq!(out["details"]["at"], 5);

        let bad_target = grade(json!({ "target": "2+" }), json!({ "expression": "x" }));
        assert_eq!(bad_target["details"]["field"], "target");
    }

    #[test]
    fn bad_input_scores_zero_with_an_error() {
        let error = |content: Value, submission: Value| {
            let out = grade(content, submission);
            assert_eq!(out["score"], 0.0);
            out["details"]["error"].as_str().unwrap().to_owned()
        };
        let x = json!({ "expression": "x" });
        assert!(error(json!({}), x.clone()).starts_with("invalid content"));
        assert!(error(json!({ "target": "x" }), json!({})).starts_with("invalid submission"));
        assert_eq!(
            error(json!({ "target": "x", "x_min": 3, "x_max": 3 }), x.clone()),
            "x_min must be below x_max"
        );
        assert_eq!(
            error(json!({ "target": "x", "angle": "grad" }), x.clone()),
            "unknown angle unit 'grad'"
        );
        assert_eq!(
            error(json!({ "target": "sqrt(-1-x^2)" }), x.clone()),
            "the target is undefined across the whole range"
        );

        let v2 = serde_json::to_vec(&json!({ "version": "2", "content": {}, "submission": {} }));
        let out: Value = serde_json::from_slice(&grade_json(&v2.unwrap())).unwrap();
        assert_eq!(out["details"]["error"], "unsupported input version '2'");
        let junk: Value = serde_json::from_slice(&grade_json(b"not json")).unwrap();
        assert_eq!(junk["score"], 0.0);
    }

    #[test]
    fn grading_is_byte_identical_across_runs() {
        let input = serde_json::to_vec(&json!({
            "version": "1",
            "content": { "target": "x!", "x_min": -3, "x_max": 4 },
            "submission": { "expression": "x(x-1)!" },
        }))
        .unwrap();
        let first = grade_json(&input);
        for _ in 0..50 {
            assert_eq!(grade_json(&input), first);
        }
    }

    fn probe(content: Value, submission: Value, seed: u64) -> Value {
        let input = serde_json::to_vec(&json!({
            "version": "1",
            "content": content,
            "submission": submission,
            "seed": seed,
        }))
        .unwrap();
        serde_json::from_slice(&probe_json(&input)).unwrap()
    }

    fn grade_probe(p: &Value, expression: &str) -> f64 {
        let mut content = p["question"].as_object().unwrap().clone();
        content.extend(p["expectation"].as_object().unwrap().clone());
        grade(Value::Object(content), json!({ "expression": expression }))["score"]
            .as_f64()
            .unwrap()
    }

    #[test]
    fn a_probe_asks_to_move_the_graph_and_grades_the_moved_function() {
        let content = json!({ "target": "x^2", "x_min": -5, "x_max": 5 });
        let p = probe(content, json!({ "expression": "x·x" }), 0);
        assert_eq!(p["version"], "1");
        assert_eq!(p["question"]["probe"], "shift");
        assert_eq!(
            p["question"]["prompt"],
            "Move your graph 1 unit right and 1 unit up."
        );
        assert_eq!(p["question"]["shift"], json!({ "x": 1.0, "y": 1.0 }));
        assert_eq!(p["question"]["expression"], "x·x");
        assert_eq!(p["question"]["x_min"], -5.0);
        assert!(p["question"].get("target").is_none());
        assert_eq!(
            p["expectation"],
            json!({ "target": "x^2", "target_shift": { "x": 1.0, "y": 1.0 } })
        );
        assert_eq!(p["time_box_ms"], 60_000);
        assert_eq!(p["pass_score"], 1.0);

        assert_eq!(grade_probe(&p, "(x-1)^2+1"), 1.0);
        assert_eq!(grade_probe(&p, "x^2"), 0.0);
    }

    #[test]
    fn the_seed_picks_the_move() {
        let content = json!({ "target": "sin(x)" });
        let sub = json!({ "expression": "sin(x)" });
        let p = probe(content.clone(), sub.clone(), 7);
        assert_eq!(
            p["question"]["prompt"],
            "Move your graph 1 unit left and 1 unit down."
        );
        assert_eq!(grade_probe(&p, "sin(x+1)-1"), 1.0);
        assert_eq!(probe(content.clone(), sub.clone(), 7), p);
        assert_ne!(probe(content, sub, 8)["question"], p["question"]);
    }

    #[test]
    fn a_probe_skips_moves_that_leave_the_graph_unchanged() {
        let p = probe(json!({ "target": "x" }), json!({ "expression": "x" }), 0);
        assert_ne!(p["question"]["shift"], json!({ "x": 1.0, "y": 1.0 }));
        assert_eq!(grade_probe(&p, "x"), 0.0);
    }

    #[test]
    fn a_probe_declines_without_a_usable_target() {
        let declined = json!({
            "version": "1",
            "question": null,
            "expectation": null,
            "time_box_ms": 0,
            "pass_score": 1.0,
        });
        assert_eq!(probe(json!({ "target": "2+" }), json!({}), 0), declined);
        assert_eq!(probe(json!({}), json!({}), 0), declined);
        let junk: Value = serde_json::from_slice(&probe_json(b"[]")).unwrap();
        assert_eq!(junk, declined);
    }

    // ── Phase 1 + 2 extended grading tests ───────────────────────────────

    #[test]
    fn grades_polar_parametric_implicit_and_inequalities() {
        // Polar
        assert_eq!(
            grade(
                json!({ "target": "r = 2 + cos(θ)" }),
                json!({ "expression": "r = cos(theta) + 2" })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(
                json!({ "target": "r = 2 + cos(θ)" }),
                json!({ "expression": "r = 2 + sin(θ)" })
            )["score"],
            0.0
        );

        // Parametric 2D (including reversed direction)
        assert_eq!(
            grade(
                json!({ "target": "(cos(t), sin(t))" }),
                json!({ "expression": "(cos(t), sin(t))" })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(
                json!({ "target": "(cos(t), sin(t))" }),
                json!({ "expression": "(2*cos(t), sin(t))" })
            )["score"],
            0.0
        );

        // Implicit 2D (invariant to scalar multiples & sign flips!)
        assert_eq!(
            grade(
                json!({ "target": "x^2 + y^2 = 9", "x_min": -5, "x_max": 5, "y_min": -5, "y_max": 5 }),
                json!({ "expression": "2*x^2 + 2*y^2 - 18 = 0" })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(
                json!({ "target": "x^2 + y^2 = 9", "x_min": -5, "x_max": 5, "y_min": -5, "y_max": 5 }),
                json!({ "expression": "x^2 + y^2 = 16" })
            )["score"],
            0.0
        );

        // Inequality 2D
        assert_eq!(
            grade(
                json!({ "target": "y <= x^2", "x_min": -5, "x_max": 5, "y_min": -5, "y_max": 5 }),
                json!({ "expression": "y - x^2 <= 0" })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(
                json!({ "target": "y <= x^2", "x_min": -5, "x_max": 5, "y_min": -5, "y_max": 5 }),
                json!({ "expression": "y < x^2" })
            )["score"],
            0.0
        );
    }

    #[test]
    fn grades_3d_explicit_cylindrical_parametric_and_implicit() {
        // Explicit 3D saddle: z = x^2/4 - y^2/9
        let saddle = json!({
            "challenge_type": "match3d",
            "target": "z = x^2/4 - y^2/9",
            "x_min": -4, "x_max": 4, "y_min": -4, "y_max": 4
        });
        assert_eq!(
            grade(
                saddle.clone(),
                json!({ "expression": "z = 0.25*x^2 - y^2/9" })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(saddle, json!({ "expression": "z = x^2/4 + y^2/9" }))["score"],
            0.0
        );

        // Cylindrical 3D with domain restriction: r = 2 {0 <= θ <= 2π}
        let cyl = json!({
            "challenge_type": "match3d",
            "target": "r = 2 {0 <= θ <= 2π}"
        });
        assert_eq!(
            grade(
                cyl.clone(),
                json!({ "expression": "r = 1 + 1 {0 <= theta <= 2*pi}" })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(cyl, json!({ "expression": "r = 2 {0 <= θ <= π}" }))["score"],
            0.0
        );

        // Implicit 3D sphere (invariant to scalar multiple)
        let sphere = json!({
            "challenge_type": "match3d",
            "target": "x^2 + y^2 + z^2 = 9"
        });
        assert_eq!(
            grade(
                sphere.clone(),
                json!({ "expression": "2*(x^2 + y^2 + z^2) = 18" })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(sphere, json!({ "expression": "x^2 + y^2 + z^2 = 4" }))["score"],
            0.0
        );

        // Parametric 3D
        let torus = json!({
            "challenge_type": "match3d",
            "target": "((2 + cos(v))*cos(u), (2 + cos(v))*sin(u), sin(v))"
        });
        assert_eq!(
            grade(
                torus.clone(),
                json!({ "expression": "(cos(u)*(2 + cos(v)), sin(u)*(2 + cos(v)), sin(v))" })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(torus, json!({ "expression": "(cos(u), sin(u), v)" }))["score"],
            0.0
        );
    }

    #[test]
    fn grades_slider_and_target_point_challenges() {
        // Sliders via template vs target (including equivalent phase/sign combos!)
        let sl = json!({
            "challenge_type": "sliders",
            "template": "a*sin(x + b)",
            "target": "2*sin(x)"
        });
        assert_eq!(
            grade(sl.clone(), json!({ "sliders": { "a": 2.0, "b": 0.0 } }))["score"],
            1.0
        );
        assert_eq!(
            grade(
                sl.clone(),
                json!({ "sliders": { "a": -2.0, "b": core::f64::consts::PI } })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(sl, json!({ "sliders": { "a": 1.0, "b": 0.0 } }))["score"],
            0.0
        );

        // Direct target_sliders map
        let sl_map = json!({
            "challenge_type": "sliders",
            "target_sliders": { "a": 3.0, "b": -1.5 }
        });
        assert_eq!(
            grade(
                sl_map.clone(),
                json!({ "sliders": { "a": 3.0, "b": -1.5 } })
            )["score"],
            1.0
        );
        assert_eq!(
            grade(sl_map, json!({ "sliders": { "a": 3.0, "b": 0.0 } }))["score"],
            0.0
        );

        // 2D target points
        let pts2 = json!({
            "challenge_type": "points",
            "target_points": [[0, 1], [1, 3], [2, 5]]
        });
        assert_eq!(
            grade(pts2.clone(), json!({ "expression": "2*x + 1" }))["score"],
            1.0
        );
        assert_eq!(grade(pts2, json!({ "expression": "x + 1" }))["score"], 0.0);

        // 3D target points
        let pts3 = json!({
            "challenge_type": "points",
            "target_points": [[0, 0, 0], [1, 2, 5], [2, 1, 5]]
        });
        assert_eq!(
            grade(pts3.clone(), json!({ "expression": "z = x^2 + y^2" }))["score"],
            1.0
        );
        assert_eq!(
            grade(pts3, json!({ "expression": "z = x + y" }))["score"],
            0.0
        );
    }

    #[test]
    fn probes_3d_surfaces_with_3d_shifts() {
        let content = json!({ "challenge_type": "match3d", "target": "z = x^2 + y^2" });
        let p = probe(content, json!({ "expression": "z = x^2 + y^2" }), 0);
        assert_eq!(p["question"]["probe"], "shift3d");
        let s = &p["question"]["shift"];
        let dx = s["x"].as_f64().unwrap();
        let dy = s["y"].as_f64().unwrap();
        let dz = s["z"].as_f64().unwrap();
        let moved_expr = format!("z = (x - ({dx}))^2 + (y - ({dy}))^2 + ({dz})");
        assert_eq!(grade_probe(&p, &moved_expr), 1.0);
        assert_eq!(grade_probe(&p, "z = x^2 + y^2"), 0.0);
    }
}
