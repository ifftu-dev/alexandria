fn main() {
    tauri_build::build();

    // Re-run when any embedded plugin asset or bootstrap script changes
    // — these are pulled in via include_bytes!/include_str! and Cargo
    // doesn't track them by default.
    println!("cargo:rerun-if-changed=src/plugins/bootstrap.js");
    println!("cargo:rerun-if-changed=../plugins/builtin");
    println!("cargo:rerun-if-changed=../demo-world/content/videos");
    println!(
        "cargo:rustc-env=ALEX_BUILTIN_PLUGINS_FINGERPRINT={}",
        builtin_plugins_fingerprint(std::path::Path::new("../plugins/builtin"))
    );
    write_plugin_screen_index();
    write_demo_video_index();

    // On iOS, the `if-watch` crate (pulled in by libp2p's QUIC transport)
    // references macOS-only SCDynamicStore symbols from SystemConfiguration.
    // These symbols don't exist in iOS's SystemConfiguration framework.
    // We compile a small C stub that provides no-op implementations so the
    // linker succeeds. if-watch never reaches them on iOS (mDNS is disabled,
    // and it falls back to polling); anything else that does gets NULL back.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    // The Wasmtime grader sandbox now runs on every platform. Desktop and
    // Android execute Cranelift's native machine code directly (JIT). iOS
    // forbids JIT — Cranelift output can never be mapped executable — so iOS
    // targets Wasmtime's Pulley bytecode interpreter instead (see
    // `grader_config` in plugins/wasm_runtime.rs, and the iOS-only `pulley`
    // feature on the wasmtime dependency in Cargo.toml). Pulley needs no
    // executable pages, so the sandbox is available there too.
    //
    // We keep the single named `grader` cfg — rather than a parallel
    // `grader_pulley` — because the interpreter/JIT choice is entirely
    // internal to `grader_config`: every call site (AppState field, IPC
    // command, precompile step) is identical on all platforms. One cfg keeps
    // that machinery in one shape everywhere; the only per-target branch is
    // the Engine's target triple. `grader` is now set unconditionally and is
    // retained as the compile-in switch for the whole grader subsystem.
    println!("cargo::rustc-check-cfg=cfg(grader)");
    println!("cargo:rustc-cfg=grader");

    // `tutoring_video`: this target's video feature is on, so the media
    // crate's video types exist and the platform adapter publishes and
    // watches video. iOS has its own (VideoToolbox); desktop and Android
    // share the ffmpeg ones, exactly as the two former managers gated it.
    // Without it every platform still makes real audio-only calls. Which
    // adapter fills the seam is decided per target in
    // `tutoring/media/mod.rs`.
    println!("cargo::rustc-check-cfg=cfg(tutoring_video)");
    let has_feature = |f: &str| std::env::var(format!("CARGO_FEATURE_{f}")).is_ok();
    let video = if target_os == "ios" {
        has_feature("TUTORING_VIDEO_IOS")
    } else {
        has_feature("TUTORING_VIDEO") || has_feature("TUTORING_VIDEO_STATIC")
    };
    if video {
        println!("cargo:rustc-cfg=tutoring_video");
    }

    if target_os == "macos" {
        // Carbon provides IsSecureEventInputEnabled / DisableSecureEventInput,
        // used to clear a WKWebView Secure Event Input leak that otherwise
        // blocks global hotkey tools while the app is foreground.
        println!("cargo:rustc-link-lib=framework=Carbon");
    }
    if target_os == "ios" {
        println!("cargo:rerun-if-changed=ios/sc_dynamic_store_stubs.c");
        cc::Build::new()
            .file("ios/sc_dynamic_store_stubs.c")
            .compile("sc_stubs");

        // Link AudioToolbox framework for cpal/coreaudio audio I/O on iOS.
        // SystemConfiguration for the SCNetworkReachability symbols the
        // `system-configuration` sys crate uses; its own link attribute is
        // macOS-only.
        println!("cargo:rustc-link-lib=framework=SystemConfiguration");
        println!("cargo:rustc-link-lib=framework=AudioToolbox");

        // Link VideoToolbox + CoreMedia + CoreVideo for H.264 encoding/decoding
        // via VTCompressionSession / VTDecompressionSession (Phase 3: mobile video).
        println!("cargo:rustc-link-lib=framework=VideoToolbox");
        println!("cargo:rustc-link-lib=framework=CoreMedia");
        println!("cargo:rustc-link-lib=framework=CoreVideo");

        // Link AVFoundation for camera capture (AVCaptureSession).
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");

        // Link libresolv for netdev (pulled in by iroh/netwatch), which calls
        // _res_9_ninit / _res_9_getservers / _res_9_ndestroy on Apple targets.
        println!("cargo:rustc-link-lib=resolv");
    }
}

/// The hash and size of every demo video, embedded by `demo_videos`. Built
/// from the clips themselves, so it cannot go stale.
fn write_demo_video_index() {
    let files =
        alexandria_plugin_screens::videos(std::path::Path::new("../demo-world/content/videos"))
            .expect("index the demo videos");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"))
        .join(alexandria_plugin_screens::VIDEO_INDEX_FILENAME);
    std::fs::write(
        out,
        serde_json::to_vec(&files).expect("serialize the demo video index"),
    )
    .expect("write the demo video index");
}

/// The hash and size of every built-in screen file, embedded by
/// `plugins::screen_index`. A device fetches each file by that hash.
fn write_plugin_screen_index() {
    let files = alexandria_plugin_screens::index(std::path::Path::new("../plugins/builtin"))
        .expect("index the built-in plugin screen files");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"))
        .join(alexandria_plugin_screens::INDEX_FILENAME);
    std::fs::write(
        out,
        serde_json::to_vec(&files).expect("serialize the screen index"),
    )
    .expect("write the screen index");
}

/// Fingerprint of every file under the embedded built-in plugin tree, so the
/// app can tell whether this build carries different plugin bytes from the
/// one that last refreshed a profile's installed plugins. Paths are sorted
/// and length-prefixed so the value depends only on content.
fn builtin_plugins_fingerprint(root: &std::path::Path) -> String {
    use std::hash::Hasher;

    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push(path);
            }
        }
    }

    let mut files = Vec::new();
    walk(root, &mut files);
    files.sort();
    let mut hasher = std::hash::DefaultHasher::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let rel = rel.to_string_lossy();
        let bytes = std::fs::read(&path).unwrap_or_default();
        hasher.write_usize(rel.len());
        hasher.write(rel.as_bytes());
        hasher.write_usize(bytes.len());
        hasher.write(&bytes);
    }
    format!("{:016x}", hasher.finish())
}
