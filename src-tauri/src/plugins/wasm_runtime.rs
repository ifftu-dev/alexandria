//! Deterministic Wasmtime grader runtime.
//!
//! Phase 2 of the community plugin system. Runs `grader.wasm` modules in a
//! pure-compute sandbox with no I/O, no clock, and no source of nondeterminism
//! beyond the bytes the host hands in. The same `(content, submission, grader)`
//! triple must produce a byte-identical `ScoreRecord` on any node, on any
//! supported platform, today or in 2046 — that's the root of trust for
//! credential-bearing assessments.
//!
//! ABI v1 (frozen):
//!     ```
//!     (export "alex_alloc"  (func (param i32) (result i32)))
//!     (export "alex_dealloc" (func (param i32 i32)))
//!     (export "alex_grade"  (func (param i32 i32) (result i64)))
//!     ```
//!
//! The grader receives a UTF-8 JSON envelope:
//!     `{"version":"1","content":<...>,"submission":<...>}`
//! and returns a UTF-8 JSON envelope:
//!     `{"version":"1","score":<0..=1>,"details":<...>}`
//!
//! Optional probe export (additive; absent means "no probes"):
//!     ```
//!     (export "alex_probe"  (func (param i32 i32) (result i64)))
//!     ```
//! takes `{"version":"1","content":<...>,"submission":<...>,"seed":<u64>}`
//! and returns a probe envelope (see [`super::grade_contract::ProbeRecord`]).
//!
//! Determinism config:
//!  - NaN canonicalization on
//!  - relaxed SIMD off (its lane-order is implementation-defined)
//!  - threads off
//!  - reference types / multi-memory / memory64 off
//!  - fuel-based interruption (no wall-clock dependency)
//!  - no WASI imports — the grader has no access to clock, RNG, or filesystem
//!  - bounded memory growth via StoreLimits
//!
//! `wasi-virt` for graders that legitimately need a virtualized clock/RNG
//! arrives in a later session; the MCQ canonical grader (Phase 2 session 1)
//! is pure compute and does not need it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use wasmtime::{
    Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};

/// Default per-grade budgets. Conservative for Phase 2; manifests can
/// request more in later phases.
pub const DEFAULT_MEMORY_MAX_BYTES: usize = 128 * 1024 * 1024; // 128 MiB

// ~50B wasm instructions. Still bounded (a runaway loop traps in ~a second of
// JITted execution), but high enough for graders that run a whole language
// engine inside wasm across several test cases — the TypeScript grader spends
// ~1.9B type-stripping with sucrase-in-Boa, and the C/C++ grader spends ~3.6B
// loading JSCPP-in-Boa once per submission plus ~1B per test case interpreting.
pub const DEFAULT_FUEL: u64 = 50_000_000_000;
pub const DEFAULT_OUTPUT_MAX_BYTES: usize = 1024 * 1024; // 1 MiB

// The envelope types live in `grade_contract` so mobile — where this whole
// module is cfg'd out — can still speak ABI v1 with a native grader.
// Re-exported here so existing `wasm_runtime::{GradeInput, ScoreRecord}`
// imports keep working.
pub use super::grade_contract::{GradeInput, ScoreRecord};

#[derive(Debug, Clone, Copy)]
pub struct GraderBudgets {
    pub memory_max_bytes: usize,
    pub fuel: u64,
    pub output_max_bytes: usize,
}

impl Default for GraderBudgets {
    fn default() -> Self {
        Self {
            memory_max_bytes: DEFAULT_MEMORY_MAX_BYTES,
            fuel: DEFAULT_FUEL,
            output_max_bytes: DEFAULT_OUTPUT_MAX_BYTES,
        }
    }
}

/// Per-store data held alongside the WASM instance for limit enforcement.
struct GraderState {
    limits: StoreLimits,
}

/// Reusable runtime that owns the Wasmtime engine and a module cache.
/// Cheap to clone (everything inside is `Arc`).
#[derive(Clone)]
pub struct GraderRuntime {
    engine: Engine,
    /// Compiled module cache keyed by grader_cid. In-memory only for now;
    /// a later session adds an on-disk `Module::serialize` store so app
    /// restarts don't re-pay compilation cost.
    cache: Arc<Mutex<HashMap<String, Module>>>,
}

/// The one true grader `Config`. Determinism-critical and shared by every
/// path that compiles a grader — the live [`GraderRuntime`] engine AND the
/// engine-free [`precompile_grader`]. They MUST use identical config, or a
/// `.cwasm` produced by one won't `deserialize` into the other (Wasmtime
/// fingerprints the config into the artifact and refuses a mismatch).
pub fn grader_config() -> Config {
    let mut config = Config::new();

    // iOS forbids JIT (W^X): Cranelift's native machine code can never be
    // mapped executable, so the default native backend cannot run here.
    // Target Pulley instead — Wasmtime's portable bytecode interpreter, which
    // needs no executable pages. Cranelift still compiles the grader wasm, only
    // it emits Pulley bytecode rather than native code, so every determinism
    // setting below applies unchanged and prior investigation confirmed
    // byte-identical fuel consumption and scores against the native path.
    //
    // Compile-time cfg rather than a runtime branch: the choice is fixed per
    // platform (iOS = interpreter, everything else = JIT) and this keeps the
    // native path zero-cost. `pulley64` is the 64-bit little-endian Pulley
    // target, matching aarch64 iOS. The `pulley` Cargo feature (enabled for
    // iOS in Cargo.toml) is what makes this target runnable.
    #[cfg(target_os = "ios")]
    apply_ios_tuning(&mut config);

    // Determinism — the most important config in this whole module.
    // NaN canonicalization makes float operations bit-identical across
    // platforms (Wasmtime would otherwise be free to leave NaN payloads
    // implementation-defined).
    config.cranelift_nan_canonicalization(true);

    // Fuel-based interruption. We never use wall-clock deadlines —
    // those would tie the determinism story to scheduler whims.
    config.consume_fuel(true);

    // Disable nondeterministic / unsupported features. Threads and
    // async are off by default in this build (default features are
    // off in Cargo.toml); the explicit calls below cover the proposals
    // that *are* compiled in.
    config.wasm_relaxed_simd(false);
    config.wasm_multi_memory(false);
    config.wasm_memory64(false);
    // Reference types are deterministic and useful; leave enabled.

    config
}

/// Everything iOS needs on top of the shared determinism config: the Pulley
/// interpreter backend, plus memory settings that fit inside what iOS will
/// actually hand out.
///
/// iOS forbids JIT (W^X), so Cranelift's native machine code can never be mapped
/// executable. `pulley64` is Wasmtime's portable bytecode interpreter — Cranelift
/// still compiles the grader, it just emits Pulley bytecode instead of native
/// code, so every determinism setting still applies.
///
/// iOS also will not hand out a multi-gigabyte virtual reservation. Wasmtime
/// defaults to reserving 4GiB per linear memory (plus a 32MiB guard region) so
/// generated code can skip explicit bounds checks and rely on signal-based
/// traps. On iOS that reservation fails outright and instantiation dies with
/// `mmap failed to reserve 0x100000000 bytes` — the grader compiles fine and
/// then cannot start. So: reserve only what a grader is allowed to use, drop the
/// guard region, and use explicit bounds checks. Pulley bounds-checks in
/// software anyway, so this costs nothing on this backend. Memory may relocate
/// on growth, which is safe — no raw host pointer outlives a grade.
///
/// Determinism is untouched. These are allocation-strategy knobs, not semantics,
/// and fuel is metered per wasm instruction (bounds checks are not wasm
/// instructions). `pulley_matches_native_fuel_and_score` runs this exact
/// function's output against the native config to keep that honest.
#[cfg(any(target_os = "ios", test))]
fn apply_ios_tuning(config: &mut Config) {
    config
        .target("pulley64")
        .expect("pulley64 is a supported Wasmtime target");
    config.memory_reservation(DEFAULT_MEMORY_MAX_BYTES as u64);
    config.memory_guard_size(0);
    config.memory_may_move(true);
    config.signals_based_traps(false);
}

/// Ahead-of-time compile grader `wasm` into a serialized `.cwasm` artifact
/// using the canonical grader config. Called at plugin *install* time so the
/// first `grade` of a session deserializes compiled code instead of repeating
/// a multi-second Cranelift compile.
///
/// Engine-free: builds a throwaway engine, so no live [`GraderRuntime`] /
/// `AppState` is needed at install time. The output is host- and
/// wasmtime-version-specific — never ship it between machines; always
/// regenerate from the CID-verified `grader.wasm`. Deserialization that fails
/// (version/arch mismatch) is non-fatal at grade time: it falls back to JIT.
#[cfg(not(test))]
pub fn precompile_grader(wasm: &[u8]) -> Result<Vec<u8>, String> {
    precompile_grader_uncached(wasm)
}

#[cfg(test)]
thread_local! {
    /// How often this test thread asked for a grader to be compiled, counting
    /// requests the memo below answers.
    pub(crate) static PRECOMPILES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// In tests, memoize deterministic Cranelift precompilation by BLAKE3 hash of
/// the input Wasm bytes. Built-in graders (JS/TS/Python/C++/MCQ) are identical
/// embedded byte slices installed into fresh temp dirs across many tests;
/// compiling each unique module once per test binary preserves every install,
/// digest-binding, and tamper check without repeating multi-second Cranelift
/// compiles dozens of times.
#[cfg(test)]
pub fn precompile_grader(wasm: &[u8]) -> Result<Vec<u8>, String> {
    use std::sync::OnceLock;

    PRECOMPILES.with(|n| n.set(n.get() + 1));

    type Entry = Arc<OnceLock<Result<Vec<u8>, String>>>;
    static CACHE: OnceLock<Mutex<HashMap<[u8; 32], Entry>>> = OnceLock::new();

    let key = *blake3::hash(wasm).as_bytes();
    let cell = {
        let mut map = CACHE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        Arc::clone(map.entry(key).or_insert_with(|| Arc::new(OnceLock::new())))
    };
    cell.get_or_init(|| precompile_grader_uncached(wasm))
        .clone()
}

fn precompile_grader_uncached(wasm: &[u8]) -> Result<Vec<u8>, String> {
    let engine = Engine::new(&grader_config())
        .map_err(|e| format!("failed to create wasmtime engine: {e}"))?;
    engine
        .precompile_module(wasm)
        .map_err(|e| format!("failed to precompile grader: {e}"))
}

impl GraderRuntime {
    pub fn new() -> Result<Self, String> {
        Self::with_config(grader_config())
    }

    /// Build a runtime on an explicit `Config`. Production always goes through
    /// [`GraderRuntime::new`] so there is exactly one determinism config; this
    /// exists so tests can stand up a second engine pinned to a different
    /// compilation target (native vs `pulley64`) and prove the two agree.
    pub fn with_config(config: Config) -> Result<Self, String> {
        let engine =
            Engine::new(&config).map_err(|e| format!("failed to create wasmtime engine: {e}"))?;

        Ok(Self {
            engine,
            cache: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Run a grader against a `(content, submission)` pair and return the
    /// resulting `ScoreRecord`. The same inputs (and same `wasm_bytes`)
    /// must yield byte-identical output every time.
    ///
    /// `grader_cid` is the BLAKE3 hex of `wasm_bytes`. A cold load verifies
    /// that binding before compiling or deserializing; the CID is then the
    /// in-memory cache key.
    ///
    /// `cwasm_path`, when supplied, points at the precompiled `.cwasm` in the
    /// plugin directory, written at install time. On a cold cache the runtime
    /// tries to deserialize the compiled artifact; if that fails or
    /// the file is absent it falls back to compiling `wasm_bytes` and rewrites
    /// the `.cwasm` for next time. Passing `None` always JIT-compiles.
    pub fn grade(
        &self,
        grader_cid: &str,
        wasm_bytes: &[u8],
        cwasm_path: Option<&Path>,
        input_json: &[u8],
        budgets: GraderBudgets,
    ) -> Result<ScoreRecord, String> {
        self.grade_with_fuel(grader_cid, wasm_bytes, cwasm_path, input_json, budgets)
            .map(|(record, _fuel)| record)
    }

    /// As [`GraderRuntime::grade`], but also reports the fuel the grader burned.
    ///
    /// Fuel is metered by Wasmtime at the *wasm instruction* level, not the host
    /// machine level, so the count is a backend- and machine-independent
    /// fingerprint of the execution. Two runs that consume identical fuel
    /// executed the same instruction sequence — which is what makes it the
    /// check for "the Pulley interpreter and the native JIT agree" (see
    /// `pulley_matches_native_fuel_and_score`).
    pub fn grade_with_fuel(
        &self,
        grader_cid: &str,
        wasm_bytes: &[u8],
        cwasm_path: Option<&Path>,
        input_json: &[u8],
        budgets: GraderBudgets,
    ) -> Result<(ScoreRecord, u64), String> {
        let (out, fuel_consumed) = self
            .invoke_export(
                grader_cid,
                wasm_bytes,
                cwasm_path,
                "alex_grade",
                input_json,
                budgets,
            )?
            .ok_or_else(|| "grader missing required export 'alex_grade'".to_string())?;

        let record: ScoreRecord = serde_json::from_slice(&out)
            .map_err(|e| format!("grader output is not a valid ScoreRecord: {e}"))?;

        if !record.score.is_finite() || record.score < 0.0 || record.score > 1.0 {
            return Err(format!(
                "grader returned out-of-range score {} (expected [0.0, 1.0] finite)",
                record.score
            ));
        }
        if record.version != "1" {
            return Err(format!(
                "grader output declared version '{}', host expects '1'",
                record.version
            ));
        }
        Ok((record, fuel_consumed))
    }

    /// Ask a grader for a probe: a follow-up generated from the learner's own
    /// submission (see [`super::grade_contract::ProbeRecord`]). `input_json`
    /// is a serialized [`super::grade_contract::ProbeInput`].
    ///
    /// `alex_probe` is optional and has the same signature and sandbox as
    /// `alex_grade`. `Ok(None)` when the grader does not export it or
    /// declines to probe this submission.
    pub fn probe(
        &self,
        grader_cid: &str,
        wasm_bytes: &[u8],
        cwasm_path: Option<&Path>,
        input_json: &[u8],
        budgets: GraderBudgets,
    ) -> Result<Option<super::grade_contract::ProbeRecord>, String> {
        let Some((out, _fuel)) = self.invoke_export(
            grader_cid,
            wasm_bytes,
            cwasm_path,
            "alex_probe",
            input_json,
            budgets,
        )?
        else {
            return Ok(None);
        };
        let record: super::grade_contract::ProbeRecord = serde_json::from_slice(&out)
            .map_err(|e| format!("grader output is not a valid ProbeRecord: {e}"))?;
        record.validated()
    }

    /// Run one `(ptr, len) -> packed(ptr, len)` export over `input_json` in a
    /// fresh store and return its output bytes and the fuel it burned.
    /// `Ok(None)` when the module does not export `export`.
    fn invoke_export(
        &self,
        grader_cid: &str,
        wasm_bytes: &[u8],
        cwasm_path: Option<&Path>,
        export: &str,
        input_json: &[u8],
        budgets: GraderBudgets,
    ) -> Result<Option<(Vec<u8>, u64)>, String> {
        let module = self.load_module(grader_cid, wasm_bytes, cwasm_path)?;
        if module.get_export(export).is_none() {
            return Ok(None);
        }

        // Each grade gets its own Store — no shared state between
        // submissions, ever.
        let limits = StoreLimitsBuilder::new()
            .memory_size(budgets.memory_max_bytes)
            .build();
        let mut store = Store::new(&self.engine, GraderState { limits });
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(budgets.fuel)
            .map_err(|e| format!("failed to set fuel: {e}"))?;

        // No host imports — the grader runs against an empty linker.
        // No WASI, no Tauri, nothing. Anything the grader needs must
        // arrive in `input_json`.
        let linker: Linker<GraderState> = Linker::new(&self.engine);
        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|e| format!("failed to instantiate grader: {e}"))?;

        let alloc: TypedFunc<i32, i32> = instance
            .get_typed_func(&mut store, "alex_alloc")
            .map_err(|_| "grader missing required export 'alex_alloc'".to_string())?;
        let entry: TypedFunc<(i32, i32), i64> = instance
            .get_typed_func(&mut store, export)
            .map_err(|_| format!("grader export '{export}' has the wrong signature"))?;
        let memory: Memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| "grader does not export linear memory 'memory'".to_string())?;

        // Allocate input region inside WASM memory.
        let in_len: i32 = input_json
            .len()
            .try_into()
            .map_err(|_| "grader input exceeds i32::MAX".to_string())?;
        let in_ptr = alloc
            .call(&mut store, in_len)
            .map_err(|e| format!("alex_alloc trapped: {e}"))?;
        if in_ptr <= 0 {
            return Err(format!(
                "grader alex_alloc returned non-positive pointer {in_ptr}"
            ));
        }

        // Copy input into the grader's memory.
        memory
            .write(&mut store, in_ptr as usize, input_json)
            .map_err(|e| format!("failed to write input into grader memory: {e}"))?;

        // Call the entry point. Returns a packed (ptr_hi32 << 32) | len_lo32.
        let packed = entry
            .call(&mut store, (in_ptr, in_len))
            .map_err(|e| format!("{export} trapped: {e}"))?;
        let (out_ptr, out_len) = unpack_pointer(packed);
        if out_ptr < 0 || out_len < 0 {
            return Err(format!(
                "grader returned invalid pointer/length ({out_ptr}, {out_len})"
            ));
        }
        let out_len_usize: usize = out_len as usize;
        if out_len_usize > budgets.output_max_bytes {
            return Err(format!(
                "grader output {out_len_usize}B exceeds budget {}B",
                budgets.output_max_bytes
            ));
        }

        let mut out = vec![0u8; out_len_usize];
        memory
            .read(&store, out_ptr as usize, &mut out)
            .map_err(|e| format!("failed to read grader output: {e}"))?;

        // Fuel remaining is only unavailable if fuel metering were off, which
        // `grader_config` guarantees it is not; saturate rather than unwrap so a
        // future config change can never panic a grade.
        let fuel_consumed = budgets
            .fuel
            .saturating_sub(store.get_fuel().unwrap_or(budgets.fuel));

        Ok(Some((out, fuel_consumed)))
    }

    fn load_module(
        &self,
        grader_cid: &str,
        wasm_bytes: &[u8],
        cwasm_path: Option<&Path>,
    ) -> Result<Module, String> {
        if let Some(m) = self
            .cache
            .lock()
            .map_err(|_| "grader cache poisoned".to_string())?
            .get(grader_cid)
            .cloned()
        {
            return Ok(m);
        }

        let computed_cid = blake3::hash(wasm_bytes).to_hex();
        if !computed_cid.as_str().eq_ignore_ascii_case(grader_cid) {
            return Err(format!(
                "grader bytes do not match grader CID: expected {grader_cid}, got {computed_cid}"
            ));
        }

        // Prefer the precompiled `.cwasm`; deserializing compiled code is
        // orders of magnitude faster than a Cranelift compile.
        //
        // It is also the one place in the plugin system where the wasm sandbox
        // is not in the way, so the artifact must be proven to be ours before
        // it is touched. `deserialize`'s own version header is a compatibility
        // check, not an authenticity one — Wasmtime documents the call as
        // unsafe for exactly this reason — so a crafted `.cwasm` with the right
        // header runs as native code. The install path deletes any `.cwasm` a
        // bundle ships, and this is the second lock: local precompilation
        // writes a source-bound digest sidecar, so a file without a matching
        // record is not eligible for deserialization.
        let module = match cwasm_path {
            Some(path) if path.exists() => {
                if let Some(bytes) = read_verified_cwasm(path, grader_cid) {
                    match deserialize_verified(&self.engine, &bytes) {
                        Ok(m) => m,
                        Err(e) => {
                            log::warn!(
                                "precompiled grader {grader_cid} failed to deserialize ({e}); \
                                 recompiling from wasm and rewriting {}",
                                path.display()
                            );
                            self.compile_and_persist(grader_cid, wasm_bytes, Some(path))?
                        }
                    }
                } else {
                    // Present but unattested or bound to different Wasm. Never
                    // deserialize it; overwrite it from the verified source.
                    log::warn!(
                        "precompiled grader {grader_cid} has no matching source-bound digest at {}; \
                         refusing to deserialize it and recompiling from wasm",
                        path.display()
                    );
                    self.compile_and_persist(grader_cid, wasm_bytes, Some(path))?
                }
            }
            other => self.compile_and_persist(grader_cid, wasm_bytes, other)?,
        };

        self.cache
            .lock()
            .map_err(|_| "grader cache poisoned".to_string())?
            .insert(grader_cid.to_string(), module.clone());
        Ok(module)
    }

    /// Cranelift-compile `wasm_bytes`, and (best-effort) write the serialized
    /// artifact to `cwasm_path` so the next cold load can `deserialize` it.
    fn compile_and_persist(
        &self,
        grader_cid: &str,
        wasm_bytes: &[u8],
        cwasm_path: Option<&Path>,
    ) -> Result<Module, String> {
        let module = Module::from_binary(&self.engine, wasm_bytes)
            .map_err(|e| format!("failed to compile grader wasm: {e}"))?;
        if let Some(path) = cwasm_path {
            match module.serialize() {
                Ok(bytes) => {
                    if let Err(e) = std::fs::write(path, &bytes) {
                        log::warn!(
                            "failed to persist precompiled grader to {}: {e}",
                            path.display()
                        );
                        // Leave nothing half-written where the loader looks.
                        let _ = std::fs::remove_file(path);
                        let _ =
                            std::fs::remove_file(crate::plugins::registry::cwasm_digest_path(path));
                    } else if let Err(e) = std::fs::write(
                        crate::plugins::registry::cwasm_digest_path(path),
                        crate::plugins::registry::cwasm_digest_record(grader_cid, &bytes),
                    ) {
                        // An artifact with no digest will be refused on the next
                        // cold load, so remove it rather than leaving a file
                        // that costs a pointless deserialize attempt.
                        log::warn!(
                            "failed to persist precompiled grader digest for {}: {e}",
                            path.display()
                        );
                        let _ = std::fs::remove_file(path);
                    }
                }
                Err(e) => log::warn!("failed to serialize grader for persistence: {e}"),
            }
        }
        Ok(module)
    }
}

/// Read a source-bound `.cwasm` that this installation generated.
///
/// Local precompilation writes the sidecar from the source CID and exact native
/// bytes. A missing, malformed, source-mismatched, or content-mismatched record
/// therefore does not authorize deserialization. Returning the verified bytes
/// also makes the later unsafe call operate on the same read that was hashed,
/// rather than reopening a replaceable path.
///
/// Returns `None` on any error. "Cannot tell" and "not ours" get the same
/// answer because the safe fallback is recompilation from verified Wasm.
fn read_verified_cwasm(path: &Path, grader_cid: &str) -> Option<Vec<u8>> {
    let Ok(recorded) = std::fs::read_to_string(crate::plugins::registry::cwasm_digest_path(path))
    else {
        return None;
    };
    let Ok(bytes) = std::fs::read(path) else {
        return None;
    };
    let actual = blake3::hash(&bytes).to_hex();
    let mut fields = recorded.lines();
    if fields.next() != Some("v1")
        || !fields
            .next()
            .is_some_and(|source| source.eq_ignore_ascii_case(grader_cid))
        || !fields
            .next()
            .is_some_and(|digest| digest.eq_ignore_ascii_case(actual.as_str()))
        || fields.next().is_some()
    {
        return None;
    }
    Some(bytes)
}

/// Deserialize bytes [`read_verified_cwasm`] returned for a grader CID that
/// matches the grader's Wasm. An artifact for another engine is an error.
fn deserialize_verified(engine: &Engine, bytes: &[u8]) -> Result<Module, String> {
    // SAFETY: installation purges bundle-supplied native artifacts, and the
    // sidecar written by local precompilation binds these exact in-memory
    // bytes to the grader CID. Deserializing this same buffer (rather than
    // reopening the path) prevents a verification/use file-replacement race.
    unsafe { Module::deserialize(engine, bytes) }.map_err(|e| e.to_string())
}

/// The precompiled artifact at `path`, if grading `wasm` would load it: its
/// record binds it to `wasm` and this build's engine accepts it. Holds the
/// cache to the same checks as [`GraderRuntime`]'s own load, so `None` means
/// the grader has to be compiled again.
pub fn usable_cwasm(path: &Path, wasm: &[u8]) -> Option<Vec<u8>> {
    let bytes = read_verified_cwasm(path, blake3::hash(wasm).to_hex().as_str())?;
    let engine = Engine::new(&grader_config()).ok()?;
    deserialize_verified(&engine, &bytes).ok()?;
    Some(bytes)
}

/// Unpack the i64 return value of `alex_grade` into `(ptr, len)`. Both
/// halves are i32; we sign-extend each so callers can detect "the grader
/// returned a negative number" without worrying about subtle wrap.
fn unpack_pointer(packed: i64) -> (i32, i32) {
    let ptr = (packed >> 32) as i32;
    let len = (packed & 0xFFFF_FFFF) as i32;
    (ptr, len)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a tiny WASM module that satisfies the grader ABI by always
    /// returning the input as the output. Useful for testing the host
    /// plumbing without writing real grader logic. Compiled at test time
    /// from inline WAT via wat::parse_str — but we don't depend on `wat`
    /// in production, so we precompile and embed bytes.
    ///
    /// Equivalent WAT:
    /// ```wat
    /// (module
    ///   (memory (export "memory") 1)
    ///   (global $bump (mut i32) (i32.const 1024))
    ///   (func (export "alex_alloc") (param i32) (result i32)
    ///     (local $p i32)
    ///     (local.set $p (global.get $bump))
    ///     (global.set $bump (i32.add (global.get $bump) (local.get 0)))
    ///     (local.get $p))
    ///   (func (export "alex_grade") (param i32 i32) (result i64)
    ///     ;; Pack (ptr=param0, len=param1) into one i64 — echo input
    ///     (i64.or
    ///       (i64.shl (i64.extend_i32_u (local.get 0)) (i64.const 32))
    ///       (i64.extend_i32_u (local.get 1)))))
    /// ```
    /// We use the `wat` crate at test-time to keep the test readable.
    fn echo_grader_wasm() -> Vec<u8> {
        let wat = r#"
            (module
              (memory (export "memory") 1)
              (global $bump (mut i32) (i32.const 1024))
              (func (export "alex_alloc") (param i32) (result i32)
                (local $p i32)
                (local.set $p (global.get $bump))
                (global.set $bump (i32.add (global.get $bump) (local.get 0)))
                (local.get $p))
              (func (export "alex_grade") (param i32 i32) (result i64)
                (i64.or
                  (i64.shl (i64.extend_i32_u (local.get 0)) (i64.const 32))
                  (i64.extend_i32_u (local.get 1)))))
        "#;
        wat::parse_str(wat).expect("wat must parse")
    }

    #[test]
    fn echo_module_handshake() {
        // Echo grader returns its input bytes as the output. We feed it a
        // valid ScoreRecord to satisfy the host's output-validation step.
        let runtime = GraderRuntime::new().expect("runtime");
        let echo = echo_grader_wasm();
        let cid = blake3::hash(&echo).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "score": 0.42,
            "details": {"echo": true},
        }))
        .unwrap();
        let result = runtime
            .grade(&cid, &echo, None, &input, GraderBudgets::default())
            .expect("grade succeeds");
        assert_eq!(result.version, "1");
        assert!((result.score - 0.42).abs() < 1e-12);
    }

    #[test]
    fn precompiled_cwasm_round_trips() {
        // precompile_grader → source-bound deserialize must yield a runnable
        // module without falling back to compilation.
        let echo = echo_grader_wasm();
        let cid = blake3::hash(&echo).to_hex().to_string();
        let dir = tempfile::TempDir::new().unwrap();
        let cwasm = dir.path().join("grader.cwasm");
        let bytes = precompile_grader(&echo).expect("precompile");
        std::fs::write(&cwasm, &bytes).unwrap();
        std::fs::write(
            crate::plugins::registry::cwasm_digest_path(&cwasm),
            crate::plugins::registry::cwasm_digest_record(&cid, &bytes),
        )
        .unwrap();
        assert_eq!(
            read_verified_cwasm(&cwasm, &cid).as_deref(),
            Some(bytes.as_slice())
        );

        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1", "score": 0.7, "details": {},
        }))
        .unwrap();
        // Fresh runtime (empty in-memory cache) so the load goes through the
        // `.cwasm` deserialize path, not a cached module.
        let runtime = GraderRuntime::new().expect("runtime");
        let result = runtime
            .grade(
                &cid,
                &echo,
                Some(cwasm.as_path()),
                &input,
                GraderBudgets::default(),
            )
            .expect("grade via precompiled artifact succeeds");
        assert!((result.score - 0.7).abs() < 1e-12);
    }

    #[test]
    fn precompiled_cwasm_is_bound_to_its_source_cid_and_exact_bytes() {
        let echo = echo_grader_wasm();
        let cid = blake3::hash(&echo).to_hex().to_string();
        let dir = tempfile::TempDir::new().unwrap();
        let cwasm = dir.path().join("grader.cwasm");
        let bytes = precompile_grader(&echo).expect("precompile");
        std::fs::write(&cwasm, &bytes).unwrap();
        std::fs::write(
            crate::plugins::registry::cwasm_digest_path(&cwasm),
            crate::plugins::registry::cwasm_digest_record(&cid, &bytes),
        )
        .unwrap();

        assert!(read_verified_cwasm(&cwasm, &"0".repeat(64)).is_none());
        std::fs::write(&cwasm, b"replaced after sidecar creation").unwrap();
        assert!(read_verified_cwasm(&cwasm, &cid).is_none());
    }

    #[test]
    fn cold_load_rejects_a_mismatched_grader_cid() {
        let runtime = GraderRuntime::new().expect("runtime");
        let echo = echo_grader_wasm();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1", "score": 0.7, "details": {},
        }))
        .unwrap();

        let err = runtime
            .grade(
                &"0".repeat(64),
                &echo,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect_err("a cache miss must bind the source bytes to their CID");
        assert!(err.contains("do not match grader CID"), "{err}");
    }

    #[test]
    fn corrupt_cwasm_falls_back_to_jit_and_rewrites() {
        // A garbage `.cwasm` (e.g. a wasmtime-version-stale artifact) must not
        // be fatal: the grade falls back to JIT from `grader.wasm` and rewrites
        // a valid `.cwasm` for next time.
        let echo = echo_grader_wasm();
        let cid = blake3::hash(&echo).to_hex().to_string();
        let dir = tempfile::TempDir::new().unwrap();
        let cwasm = dir.path().join("grader.cwasm");
        std::fs::write(&cwasm, b"not a real cwasm artifact").unwrap();

        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1", "score": 0.3, "details": {},
        }))
        .unwrap();
        let runtime = GraderRuntime::new().expect("runtime");
        let result = runtime
            .grade(
                &cid,
                &echo,
                Some(cwasm.as_path()),
                &input,
                GraderBudgets::default(),
            )
            .expect("grade falls back to JIT despite corrupt cwasm");
        assert!((result.score - 0.3).abs() < 1e-12);

        // The corrupt artifact was rewritten with a real one.
        let rewritten = std::fs::read(&cwasm).unwrap();
        assert_ne!(rewritten, b"not a real cwasm artifact");
        assert!(!rewritten.is_empty());
        assert!(read_verified_cwasm(&cwasm, &cid).is_some());
    }

    #[test]
    fn rejects_grader_without_required_exports() {
        let runtime = GraderRuntime::new().expect("runtime");
        let wat = r#"(module (func (export "noop")))"#;
        let bytes = wat::parse_str(wat).unwrap();
        let cid = blake3::hash(&bytes).to_hex().to_string();
        let input =
            serde_json::to_vec(&serde_json::json!({"version":"1","score":0,"details":{}})).unwrap();
        let err = runtime.grade(&cid, &bytes, None, &input, GraderBudgets::default());
        assert!(err.is_err());
    }

    /// Echo grader that also exports `alex_probe`, echoing its input. Feeding
    /// it a probe envelope exercises the host side of the probe contract.
    fn echo_prober_wasm() -> Vec<u8> {
        let wat = r#"
            (module
              (memory (export "memory") 1)
              (global $bump (mut i32) (i32.const 1024))
              (func (export "alex_alloc") (param i32) (result i32)
                (local $p i32)
                (local.set $p (global.get $bump))
                (global.set $bump (i32.add (global.get $bump) (local.get 0)))
                (local.get $p))
              (func $echo (param i32 i32) (result i64)
                (i64.or
                  (i64.shl (i64.extend_i32_u (local.get 0)) (i64.const 32))
                  (i64.extend_i32_u (local.get 1))))
              (export "alex_grade" (func $echo))
              (export "alex_probe" (func $echo)))
        "#;
        wat::parse_str(wat).expect("wat must parse")
    }

    #[test]
    fn probe_envelope_round_trips_and_details_stay_opaque() {
        let runtime = GraderRuntime::new().expect("runtime");
        let wasm = echo_prober_wasm();
        let cid = blake3::hash(&wasm).to_hex().to_string();
        let output = serde_json::json!({
            "version": "1",
            "question": { "anything": ["the", "grader", "wants"] },
            "expectation": { "secret": 7 },
            "time_box_ms": 30_000,
            "pass_score": 0.5,
            "details": { "opaque": { "nested": true } },
        });
        let probe = runtime
            .probe(
                &cid,
                &wasm,
                None,
                &serde_json::to_vec(&output).unwrap(),
                GraderBudgets::default(),
            )
            .expect("probe runs")
            .expect("grader offered a probe");
        assert_eq!(probe.question, output["question"]);
        assert_eq!(probe.expectation, output["expectation"]);
        assert_eq!(probe.details, output["details"]);
        assert_eq!(probe.time_box_ms, 30_000);
        assert_eq!(probe.pass_score, 0.5);
    }

    #[test]
    fn probe_time_box_is_clamped_and_a_null_question_declines() {
        let runtime = GraderRuntime::new().expect("runtime");
        let wasm = echo_prober_wasm();
        let cid = blake3::hash(&wasm).to_hex().to_string();
        let run = |v: serde_json::Value| {
            runtime.probe(
                &cid,
                &wasm,
                None,
                &serde_json::to_vec(&v).unwrap(),
                GraderBudgets::default(),
            )
        };
        let short = run(serde_json::json!({"version":"1","question":{},"time_box_ms":1}))
            .unwrap()
            .unwrap();
        assert_eq!(short.time_box_ms, 5_000);
        assert_eq!(
            short.pass_score, 1.0,
            "full marks unless the grader says otherwise"
        );
        let long = run(serde_json::json!({"version":"1","question":{},"time_box_ms":86_400_000}))
            .unwrap()
            .unwrap();
        assert_eq!(long.time_box_ms, 600_000);
        assert!(run(serde_json::json!({"version":"1","question":null}))
            .unwrap()
            .is_none());
        assert!(run(serde_json::json!({"version":"2","question":{}})).is_err());
        assert!(run(serde_json::json!({"version":"1","question":{},"pass_score":0})).is_err());
    }

    #[test]
    fn grader_without_a_probe_export_has_no_probe() {
        // Probes are optional: a grader built before the probe contract is
        // not broken by it, it simply cannot serve the `plugin` policy.
        let runtime = GraderRuntime::new().expect("runtime");
        let echo = echo_grader_wasm();
        let cid = blake3::hash(&echo).to_hex().to_string();
        let input = br#"{"version":"1","question":{}}"#;
        assert!(runtime
            .probe(&cid, &echo, None, input, GraderBudgets::default())
            .expect("absence is not an error")
            .is_none());
    }

    #[test]
    fn rejects_out_of_range_score() {
        let runtime = GraderRuntime::new().expect("runtime");
        let echo = echo_grader_wasm();
        let cid = blake3::hash(&echo).to_hex().to_string();
        let input =
            serde_json::to_vec(&serde_json::json!({"version":"1","score":1.5,"details":{}}))
                .unwrap();
        assert!(runtime
            .grade(&cid, &echo, None, &input, GraderBudgets::default())
            .is_err());
    }

    /// Bytes of the canonical MCQ grader compiled to wasm32-unknown-unknown.
    /// Rebuild from `plugins/builtin/mcq-grader/` and re-copy `dist/` after
    /// any change. See that crate's README for the exact command.
    const MCQ_GRADER_WASM: &[u8] =
        include_bytes!("../../../plugins/builtin/mcq-grader/dist/mcq_grader.wasm");

    /// Shared `GraderRuntime` for tests that exercise grader execution rather
    /// than engine construction or `.cwasm` corruption. Each `grade()` call
    /// still instantiates a fresh `Store` and `Instance`, so sharing only avoids
    /// repeating multi-MB Cranelift compiles of the same embedded builtins.
    fn shared_test_runtime() -> &'static GraderRuntime {
        static RUNTIME: std::sync::OnceLock<GraderRuntime> = std::sync::OnceLock::new();
        RUNTIME.get_or_init(|| GraderRuntime::new().expect("runtime"))
    }

    fn run_mcq(content: serde_json::Value, submission: serde_json::Value) -> ScoreRecord {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(MCQ_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": content,
            "submission": submission,
        }))
        .unwrap();
        runtime
            .grade(
                &cid,
                MCQ_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("grade succeeds")
    }

    #[test]
    fn mcq_single_correct_answer_scores_one() {
        let r = run_mcq(
            serde_json::json!({
                "kind": "single",
                "options": ["A", "B", "C"],
                "correct_indices": [1],
            }),
            serde_json::json!({"selected_indices": [1]}),
        );
        assert_eq!(r.score, 1.0);
    }

    #[test]
    fn mcq_single_wrong_answer_scores_zero() {
        let r = run_mcq(
            serde_json::json!({
                "kind": "single",
                "options": ["A", "B", "C"],
                "correct_indices": [1],
            }),
            serde_json::json!({"selected_indices": [0]}),
        );
        assert_eq!(r.score, 0.0);
    }

    #[test]
    fn mcq_multi_partial_credit() {
        // 2 of 2 correct selected, 1 wrong selected: (2 - 1) / 2 = 0.5
        let r = run_mcq(
            serde_json::json!({
                "kind": "multi",
                "options": ["A", "B", "C", "D"],
                "correct_indices": [0, 2],
            }),
            serde_json::json!({"selected_indices": [0, 2, 3]}),
        );
        assert!((r.score - 0.5).abs() < 1e-12, "got {}", r.score);
    }

    #[test]
    fn mcq_multi_select_everything_is_not_full_marks() {
        // Picking every option must NOT yield 1.0 — that would defeat the
        // assessment. With 2 correct and 4 selected (2 wrong), score is
        // max((2 - 2) / 2, 0) = 0.
        let r = run_mcq(
            serde_json::json!({
                "kind": "multi",
                "options": ["A", "B", "C", "D"],
                "correct_indices": [0, 2],
            }),
            serde_json::json!({"selected_indices": [0, 1, 2, 3]}),
        );
        assert_eq!(r.score, 0.0);
    }

    #[test]
    fn mcq_grader_is_byte_reproducible() {
        // The credential trust model rests on byte-identical output for the
        // same input, every run, on every node. Run the grader 100 times
        // against fixed inputs and assert each ScoreRecord serialization is
        // identical at the byte level.
        let runtime = shared_test_runtime();
        let cid = blake3::hash(MCQ_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": {
                "kind": "multi",
                "options": ["A","B","C","D","E"],
                "correct_indices": [0, 2, 4],
            },
            "submission": {"selected_indices": [0, 2, 3]},
        }))
        .unwrap();

        let first = runtime
            .grade(
                &cid,
                MCQ_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("first grade");
        let first_bytes = serde_json::to_vec(&first).unwrap();

        for i in 1..100 {
            let r = runtime
                .grade(
                    &cid,
                    MCQ_GRADER_WASM,
                    None,
                    &input,
                    GraderBudgets::default(),
                )
                .unwrap_or_else(|e| panic!("grade #{i} failed: {e}"));
            let bytes = serde_json::to_vec(&r).unwrap();
            assert_eq!(
                bytes, first_bytes,
                "grade #{i} produced different bytes than the first run"
            );
        }
    }

    /// Bytes of the import-stubbed JavaScript editor grader (Boa engine).
    /// Rebuild via `plugins/builtin/editor-shared/build.sh javascript`.
    const EDITOR_JS_GRADER_WASM: &[u8] = include_bytes!(
        "../../../plugins/builtin/editor-javascript/grader/dist/editor_javascript_grader.wasm"
    );

    fn run_editor_js(content: serde_json::Value, source: &str) -> ScoreRecord {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_JS_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": content,
            "submission": {"source": source},
        }))
        .unwrap();
        runtime
            .grade(
                &cid,
                EDITOR_JS_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("grade succeeds")
    }

    #[test]
    fn editor_js_grader_has_zero_imports() {
        // The grader must run under the empty linker. If the stub step regressed
        // and left a wasm-bindgen import, module compilation would still succeed
        // but instantiation against the empty linker would fail — assert here.
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_JS_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": {"tests": [{"expected_stdout": "1"}]},
            "submission": {"source": "console.log(1)"},
        }))
        .unwrap();
        // A missing-import instantiation error surfaces from grade().
        runtime
            .grade(
                &cid,
                EDITOR_JS_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("instantiates under empty linker (zero imports)");
    }

    #[test]
    fn editor_js_all_tests_pass_scores_one() {
        let r = run_editor_js(
            serde_json::json!({
                "tests": [{"name": "t1", "stdin": "", "expected_stdout": "3"}],
                "grader_private": {"tests": [{"name": "hidden", "stdin": "", "expected_stdout": "3"}]},
            }),
            "console.log(1 + 2)",
        );
        assert_eq!(r.score, 1.0);
    }

    #[test]
    fn editor_js_partial_score_counts_hidden() {
        // One visible test passes, one hidden test fails: 1 of 2 = 0.5.
        let r = run_editor_js(
            serde_json::json!({
                "tests": [{"expected_stdout": "3"}],
                "grader_private": {"tests": [{"expected_stdout": "4"}]},
            }),
            "console.log(3)",
        );
        assert!((r.score - 0.5).abs() < 1e-12, "got {}", r.score);
    }

    #[test]
    fn editor_js_reads_stdin() {
        let r = run_editor_js(
            serde_json::json!({"tests": [{"stdin": "world", "expected_stdout": "hi world"}]}),
            "console.log('hi ' + readLine())",
        );
        assert_eq!(r.score, 1.0);
    }

    /// iOS runs graders on Wasmtime's Pulley interpreter instead of the native
    /// Cranelift JIT (Apple forbids W^X), and credential trust depends on both
    /// backends agreeing exactly — a learner must not get a different score for
    /// the same submission because they used an iPhone.
    ///
    /// This proves it on the host: compile and run the real JS grader twice,
    /// once through the shipped native config and once through an otherwise
    /// identical config pinned to `pulley64`, then compare score *and* fuel.
    /// Fuel is metered per wasm instruction, so equal fuel means both backends
    /// executed the same instruction sequence. Because Pulley bytecode
    /// execution is host-independent, the pulley64 result obtained here is the
    /// same one an iOS device produces — no device needed to catch a
    /// divergence, and CI now guards it on every PR.
    #[test]
    fn pulley_matches_native_fuel_and_score() {
        let cid = blake3::hash(EDITOR_JS_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": {
                "tests": [{"stdin": "5", "expected_stdout": "25"}],
                "grader_private": {"tests": [{"stdin": "9", "expected_stdout": "81"}]},
            },
            "submission": {"source": "const n = Number(readLine()); console.log(n * n)"},
        }))
        .unwrap();

        let run = |config: Config| {
            GraderRuntime::with_config(config)
                .expect("runtime")
                .grade_with_fuel(
                    &cid,
                    EDITOR_JS_GRADER_WASM,
                    None,
                    &input,
                    GraderBudgets::default(),
                )
                .expect("grade succeeds")
        };

        // Native path: exactly what desktop and Android ship. Tests only ever
        // build for the host, so `grader_config()` here is the native backend.
        let (native_record, native_fuel) = run(grader_config());

        // Interpreter path: byte-for-byte the config iOS ships, including the
        // constrained memory reservation and explicit bounds checks — not just
        // the pulley64 target — so this also guards against a memory knob
        // perturbing results.
        let mut pulley = grader_config();
        apply_ios_tuning(&mut pulley);
        let (pulley_record, pulley_fuel) = run(pulley);

        assert_eq!(
            native_record.score, pulley_record.score,
            "score diverged between native ({}) and pulley ({})",
            native_record.score, pulley_record.score
        );
        assert_eq!(
            native_record.details, pulley_record.details,
            "per-test details diverged between backends"
        );
        assert_eq!(
            native_fuel, pulley_fuel,
            "fuel diverged: native burned {native_fuel}, pulley burned {pulley_fuel} — \
             the two backends did not execute the same instruction sequence"
        );
        assert!(
            native_fuel > 0,
            "grader burned no fuel — did it actually run?"
        );
    }

    #[test]
    fn editor_js_grader_is_byte_reproducible() {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_JS_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": {
                "tests": [{"stdin": "5", "expected_stdout": "25"}],
                "grader_private": {"tests": [{"stdin": "9", "expected_stdout": "81"}]},
            },
            "submission": {"source": "const n = Number(readLine()); console.log(n * n)"},
        }))
        .unwrap();

        let first = runtime
            .grade(
                &cid,
                EDITOR_JS_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("first grade");
        let first_bytes = serde_json::to_vec(&first).unwrap();
        assert_eq!(first.score, 1.0);

        for i in 1..50 {
            let r = runtime
                .grade(
                    &cid,
                    EDITOR_JS_GRADER_WASM,
                    None,
                    &input,
                    GraderBudgets::default(),
                )
                .unwrap_or_else(|e| panic!("grade #{i} failed: {e}"));
            assert_eq!(
                serde_json::to_vec(&r).unwrap(),
                first_bytes,
                "grade #{i} produced different bytes"
            );
        }
    }

    /// Bytes of the import-stubbed TypeScript editor grader (Boa + sucrase).
    const EDITOR_TS_GRADER_WASM: &[u8] = include_bytes!(
        "../../../plugins/builtin/editor-typescript/grader/dist/editor_typescript_grader.wasm"
    );

    fn run_editor_ts(content: serde_json::Value, source: &str) -> ScoreRecord {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_TS_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": content,
            "submission": {"source": source},
        }))
        .unwrap();
        runtime
            .grade(
                &cid,
                EDITOR_TS_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("grade succeeds")
    }

    #[test]
    fn editor_ts_strips_types_and_runs() {
        // Type annotations must be stripped in-engine (sucrase) before running.
        let r = run_editor_ts(
            serde_json::json!({"tests": [{"stdin": "20", "expected_stdout": "40"}]}),
            "const n: number = Number(readLine()); const d = (x: number): number => x * 2; console.log(d(n));",
        );
        assert_eq!(r.score, 1.0);
    }

    #[test]
    fn editor_ts_interfaces_and_generics_are_erased() {
        let r = run_editor_ts(
            serde_json::json!({"tests": [{"expected_stdout": "3"}]}),
            "interface Box<T> { v: T } const b: Box<number> = { v: 3 }; function id<T>(x: T): T { return x; } console.log(id(b).v);",
        );
        assert_eq!(r.score, 1.0);
    }

    #[test]
    fn editor_ts_grader_is_byte_reproducible() {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_TS_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": {"tests": [{"stdin": "7", "expected_stdout": "49"}]},
            "submission": {"source": "const n: number = Number(readLine()); console.log(n * n);"},
        }))
        .unwrap();
        let first = runtime
            .grade(
                &cid,
                EDITOR_TS_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("first grade");
        let first_bytes = serde_json::to_vec(&first).unwrap();
        assert_eq!(first.score, 1.0);
        for i in 1..30 {
            let r = runtime
                .grade(
                    &cid,
                    EDITOR_TS_GRADER_WASM,
                    None,
                    &input,
                    GraderBudgets::default(),
                )
                .unwrap_or_else(|e| panic!("grade #{i} failed: {e}"));
            assert_eq!(serde_json::to_vec(&r).unwrap(), first_bytes);
        }
    }

    /// Bytes of the import-stubbed C/C++ editor grader (Boa + JSCPP).
    const EDITOR_CPP_GRADER_WASM: &[u8] =
        include_bytes!("../../../plugins/builtin/editor-cpp/grader/dist/editor_cpp_grader.wasm");

    fn run_editor_cpp(content: serde_json::Value, source: &str) -> ScoreRecord {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_CPP_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": content,
            "submission": {"source": source},
        }))
        .unwrap();
        runtime
            .grade(
                &cid,
                EDITOR_CPP_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("grade succeeds")
    }

    #[test]
    fn editor_cpp_interprets_and_scores() {
        // C/C++ interpreted in-engine by JSCPP; reads stdin, prints stdout.
        let r = run_editor_cpp(
            serde_json::json!({
                "tests": [{"name": "ex", "stdin": "4", "expected_stdout": "8"}],
                "grader_private": {"tests": [{"name": "big", "stdin": "1000", "expected_stdout": "2000"}]},
            }),
            "#include <iostream>\nusing namespace std;\nint main(){int n;cin>>n;cout<<n*2<<endl;return 0;}",
        );
        assert_eq!(r.score, 1.0);
    }

    #[test]
    fn editor_cpp_grader_is_byte_reproducible() {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_CPP_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": {"tests": [{"stdin": "6", "expected_stdout": "36"}]},
            "submission": {"source": "#include <iostream>\nusing namespace std;\nint main(){int n;cin>>n;cout<<n*n<<endl;return 0;}"},
        }))
        .unwrap();
        let first = runtime
            .grade(
                &cid,
                EDITOR_CPP_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("first grade");
        let first_bytes = serde_json::to_vec(&first).unwrap();
        assert_eq!(first.score, 1.0);
        for i in 1..20 {
            let r = runtime
                .grade(
                    &cid,
                    EDITOR_CPP_GRADER_WASM,
                    None,
                    &input,
                    GraderBudgets::default(),
                )
                .unwrap_or_else(|e| panic!("grade #{i} failed: {e}"));
            assert_eq!(serde_json::to_vec(&r).unwrap(), first_bytes);
        }
    }

    /// Bytes of the import-stubbed Python editor grader (RustPython VM).
    const EDITOR_PYTHON_GRADER_WASM: &[u8] = include_bytes!(
        "../../../plugins/builtin/editor-python/grader/dist/editor_python_grader.wasm"
    );

    fn run_editor_python(content: serde_json::Value, source: &str) -> ScoreRecord {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_PYTHON_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": content,
            "submission": {"source": source},
        }))
        .unwrap();
        runtime
            .grade(
                &cid,
                EDITOR_PYTHON_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("grade succeeds")
    }

    #[test]
    fn editor_python_runs_and_scores() {
        let r = run_editor_python(
            serde_json::json!({
                "tests": [{"name": "ex", "stdin": "4", "expected_stdout": "8"}],
                "grader_private": {"tests": [{"name": "big", "stdin": "1000", "expected_stdout": "2000"}]},
            }),
            "n = int(input())\nprint(n * 2)",
        );
        assert_eq!(r.score, 1.0);
    }

    #[test]
    fn editor_python_loops_and_comprehensions() {
        let r = run_editor_python(
            serde_json::json!({"tests": [{"stdin": "10", "expected_stdout": "55"}]}),
            "print(sum(i for i in range(1, int(input()) + 1)))",
        );
        assert_eq!(r.score, 1.0);
    }

    #[test]
    fn editor_python_grader_is_byte_reproducible() {
        let runtime = shared_test_runtime();
        let cid = blake3::hash(EDITOR_PYTHON_GRADER_WASM).to_hex().to_string();
        let input = serde_json::to_vec(&serde_json::json!({
            "version": "1",
            "content": {"tests": [{"stdin": "7", "expected_stdout": "49"}]},
            "submission": {"source": "n = int(input())\nprint(n * n)"},
        }))
        .unwrap();
        let first = runtime
            .grade(
                &cid,
                EDITOR_PYTHON_GRADER_WASM,
                None,
                &input,
                GraderBudgets::default(),
            )
            .expect("first grade");
        let first_bytes = serde_json::to_vec(&first).unwrap();
        assert_eq!(first.score, 1.0);
        for i in 1..30 {
            let r = runtime
                .grade(
                    &cid,
                    EDITOR_PYTHON_GRADER_WASM,
                    None,
                    &input,
                    GraderBudgets::default(),
                )
                .unwrap_or_else(|e| panic!("grade #{i} failed: {e}"));
            assert_eq!(serde_json::to_vec(&r).unwrap(), first_bytes);
        }
    }

    #[test]
    fn fuel_exhaustion_is_a_trap() {
        // Infinite-loop grader. The host's fuel limit must trap it.
        let wat = r#"
            (module
              (memory (export "memory") 1)
              (func (export "alex_alloc") (param i32) (result i32) (i32.const 1024))
              (func (export "alex_grade") (param i32 i32) (result i64)
                (loop $l (br $l))
                (i64.const 0)))
        "#;
        let bytes = wat::parse_str(wat).unwrap();
        let runtime = GraderRuntime::new().expect("runtime");
        let cid = blake3::hash(&bytes).to_hex().to_string();
        let budgets = GraderBudgets {
            fuel: 10_000,
            ..GraderBudgets::default()
        };
        let err = runtime.grade(&cid, &bytes, None, b"{}", budgets);
        assert!(err.is_err(), "fuel exhaustion must trap");
    }
}
