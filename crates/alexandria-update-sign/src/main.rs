//! CLI helper for `SLH-DSA-SHA2-192s` desktop update signing and verification.
//!
//! Subcommands:
//! - `keygen [--out <secret-key-path>]`
//! - `pubkey [--key-file <path>]`
//! - `check-key [--key-file <path>]`
//! - `sign <artifact> [--out <sig-path>] [--key-file <path>]`
//! - `verify <artifact> [--sig <sig-path>] [--pubkey <encoded-pk>]`

use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use alexandria_update_sign::{
    pinned_public_key, verify_file, UpdatePublicKey, UpdateSecretKey, DETACHED_SIG_SUFFIX,
    ENV_SECRET_KEY,
};
use zeroize::Zeroizing;

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> &'static str {
    "Usage:
  alexandria-update-sign keygen [--out <secret-key-path>]
  alexandria-update-sign pubkey [--key-file <path>]
  alexandria-update-sign check-key [--key-file <path>]
  alexandria-update-sign sign <artifact> [--out <sig-path>] [--key-file <path>]
  alexandria-update-sign verify <artifact> [--sig <sig-path>] [--pubkey <encoded-pk>]

Secret keys are read from --key-file or the ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY environment variable."
}

fn run(args: Vec<String>) -> Result<(), String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Err(usage().to_string());
    };
    let rest = &args[1..];
    match cmd {
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            Ok(())
        }
        "keygen" => cmd_keygen(rest),
        "pubkey" => cmd_pubkey(rest),
        "check-key" => cmd_check_key(rest),
        "sign" => cmd_sign(rest),
        "verify" => cmd_verify(rest),
        other => Err(format!("unknown subcommand `{other}`\n\n{}", usage())),
    }
}

fn cmd_keygen(args: &[String]) -> Result<(), String> {
    let mut out_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--out requires a path".to_string())?;
                out_path = Some(PathBuf::from(value));
                i += 2;
            }
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }

    let t0 = Instant::now();
    let (pk, sk) = UpdateSecretKey::generate().map_err(|e| e.to_string())?;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let pk_encoded = pk.encode();
    let sk_encoded = sk.encode();

    if let Some(path) = out_path {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts
            .open(&path)
            .map_err(|e| format!("failed to create {}: {e}", path.display()))?;
        file.write_all(sk_encoded.as_bytes())
            .and_then(|()| file.write_all(b"\n"))
            .and_then(|()| file.sync_all())
            .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        println!("WROTE_SECRET_KEY {}", path.display());
        println!("PUBLIC_KEY       {pk_encoded}");
        eprintln!("Generated SLH-DSA-SHA2-192s keypair in {elapsed_ms:.1} ms.");
    } else {
        println!("PUBLIC_KEY  {pk_encoded}");
        println!("SECRET_KEY  {}", sk_encoded.as_str());
        eprintln!();
        eprintln!("Generated SLH-DSA-SHA2-192s keypair in {elapsed_ms:.1} ms.");
        eprintln!(
            "1. Pin PUBLIC_KEY in PINNED_UPDATE_PUBLIC_KEY (crates/alexandria-update-sign/src/lib.rs)."
        );
        eprintln!(
            "2. Store SECRET_KEY in GitHub Actions secret {ENV_SECRET_KEY} (never commit it)."
        );
    }

    Ok(())
}

fn load_secret_key(key_file: Option<&Path>) -> Result<UpdateSecretKey, String> {
    let raw: Zeroizing<String> = match key_file {
        Some(path) => Zeroizing::new(
            fs::read_to_string(path)
                .map_err(|e| format!("failed to read secret key {}: {e}", path.display()))?,
        ),
        None => Zeroizing::new(env::var(ENV_SECRET_KEY).map_err(|_| {
            format!("secret key not provided: pass --key-file or set {ENV_SECRET_KEY}")
        })?),
    };
    UpdateSecretKey::parse(&raw).map_err(|e| e.to_string())
}

fn parse_optional_key_file(args: &[String]) -> Result<Option<PathBuf>, String> {
    let mut key_file: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--key-file" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--key-file requires a path".to_string())?;
                key_file = Some(PathBuf::from(value));
                i += 2;
            }
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }
    Ok(key_file)
}

fn cmd_pubkey(args: &[String]) -> Result<(), String> {
    let key_file = parse_optional_key_file(args)?;
    let sk = load_secret_key(key_file.as_deref())?;
    println!("{}", sk.public_key().encode());
    Ok(())
}

fn cmd_check_key(args: &[String]) -> Result<(), String> {
    let key_file = parse_optional_key_file(args)?;
    let sk = load_secret_key(key_file.as_deref())?;
    let derived = sk.public_key();
    let pinned = pinned_public_key().map_err(|e| {
        format!(
            "{e}. Pin `{}` in PINNED_UPDATE_PUBLIC_KEY (crates/alexandria-update-sign/src/lib.rs).",
            derived.encode()
        )
    })?;

    if derived != pinned {
        return Err(format!(
            "SLH-DSA secret key does not match PINNED_UPDATE_PUBLIC_KEY\n  derived: {}\n  pinned:  {}",
            derived.encode(),
            pinned.encode()
        ));
    }

    println!(
        "ok: SLH-DSA secret key matches pinned public key {}",
        pinned.encode()
    );
    Ok(())
}

fn default_sig_path(artifact: &Path) -> PathBuf {
    let mut os = artifact.as_os_str().to_os_string();
    os.push(DETACHED_SIG_SUFFIX);
    PathBuf::from(os)
}

fn cmd_sign(args: &[String]) -> Result<(), String> {
    let Some(artifact) = args.first().map(PathBuf::from) else {
        return Err("sign requires <artifact>".to_string());
    };
    let mut out_path: Option<PathBuf> = None;
    let mut key_file: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--out requires a path".to_string())?;
                out_path = Some(PathBuf::from(value));
                i += 2;
            }
            "--key-file" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--key-file requires a path".to_string())?;
                key_file = Some(PathBuf::from(value));
                i += 2;
            }
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }

    let sk = load_secret_key(key_file.as_deref())?;
    let sig_path = out_path.unwrap_or_else(|| default_sig_path(&artifact));

    let t0 = Instant::now();
    let sig = sk
        .sign_file(&artifact)
        .map_err(|e| format!("failed to sign {}: {e}", artifact.display()))?;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    fs::write(&sig_path, &sig)
        .map_err(|e| format!("failed to write {}: {e}", sig_path.display()))?;
    println!(
        "signed {} -> {} ({elapsed_ms:.1} ms)",
        artifact.display(),
        sig_path.display()
    );
    Ok(())
}

fn cmd_verify(args: &[String]) -> Result<(), String> {
    let Some(artifact) = args.first().map(PathBuf::from) else {
        return Err("verify requires <artifact>".to_string());
    };
    let mut sig_path: Option<PathBuf> = None;
    let mut pubkey_arg: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--sig" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--sig requires a path".to_string())?;
                sig_path = Some(PathBuf::from(value));
                i += 2;
            }
            "--pubkey" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--pubkey requires a public key".to_string())?;
                pubkey_arg = Some(value.clone());
                i += 2;
            }
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }

    let pubkey = match pubkey_arg {
        Some(raw) => UpdatePublicKey::parse(&raw).map_err(|e| e.to_string())?,
        None => pinned_public_key().map_err(|e| e.to_string())?,
    };
    let sig_path = sig_path.unwrap_or_else(|| default_sig_path(&artifact));
    let sig_text = fs::read_to_string(&sig_path)
        .map_err(|e| format!("failed to read {}: {e}", sig_path.display()))?;

    let t0 = Instant::now();
    verify_file(&artifact, &sig_text, &pubkey).map_err(|e| e.to_string())?;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "verified {} with {} ({elapsed_ms:.1} ms)",
        artifact.display(),
        sig_path.display()
    );
    Ok(())
}
