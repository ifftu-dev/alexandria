//! CLI helper for `SLH-DSA-SHA2-192s` desktop update signing and verification.
//!
//! Subcommands:
//! - `keygen [--out <secret-key-path>]`
//! - `pubkey [--key-file <path>]`
//! - `check-key [--key-file <path>]`
//! - `sign <artifact> [--out <sig-path>] [--key-file <path>]`
//! - `verify <artifact> [--sig <sig-path>] [--pubkey <encoded-pk>]`
//! - `sign-release <artifact> --version <v> --platform <p> [--out ..] [--key-file ..]`
//! - `verify-release <artifact> --version <v> --platform <p> [--sig ..] [--pubkey ..]`

use std::collections::HashMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use alexandria_update_sign::{
    pinned_public_key, verify_reader, verify_release, UpdatePublicKey, UpdateRelease,
    UpdateSecretKey, DETACHED_SIG_SUFFIX, ENV_SECRET_KEY, RELEASE_SIG_SUFFIX,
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
  alexandria-update-sign sign-release <artifact> --version <version> --platform <platform> [--out <sig-path>] [--key-file <path>]
  alexandria-update-sign verify-release <artifact> --version <version> --platform <platform> [--sig <sig-path>] [--pubkey <encoded-pk>]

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
        "sign" => cmd_sign(rest, Kind::Artifact),
        "verify" => cmd_verify(rest, Kind::Artifact),
        "sign-release" => cmd_sign(rest, Kind::Release),
        "verify-release" => cmd_verify(rest, Kind::Release),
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

/// The two detached signatures the CLI makes and checks.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Artifact,
    Release,
}

/// What `sign`, `verify`, `sign-release` and `verify-release` are given.
struct Target {
    artifact: PathBuf,
    /// Set for a release signature.
    release: Option<UpdateRelease>,
    options: HashMap<String, String>,
}

impl Target {
    fn parse(args: &[String], kind: Kind, allowed: [&str; 2]) -> Result<Self, String> {
        let (artifact, mut rest) = args
            .split_first()
            .ok_or_else(|| "an <artifact> is required".to_string())?;
        let mut options = HashMap::new();
        while let Some((name, tail)) = rest.split_first() {
            let named_release =
                kind == Kind::Release && ["--version", "--platform"].contains(&name.as_str());
            if !named_release && !allowed.contains(&name.as_str()) {
                return Err(format!("unexpected argument `{name}`"));
            }
            let (value, tail) = tail
                .split_first()
                .ok_or_else(|| format!("{name} requires a value"))?;
            if options.insert(name.clone(), value.clone()).is_some() {
                return Err(format!("{name} is given twice"));
            }
            rest = tail;
        }
        let release = match kind {
            Kind::Artifact => None,
            Kind::Release => {
                let (Some(version), Some(platform)) =
                    (options.get("--version"), options.get("--platform"))
                else {
                    return Err("--version and --platform are required".to_string());
                };
                Some(UpdateRelease::new(version, platform).map_err(|e| e.to_string())?)
            }
        };
        Ok(Self {
            artifact: PathBuf::from(artifact),
            release,
            options,
        })
    }

    /// The path `option` names, or the artifact's with the kind's suffix.
    fn sig_path(&self, option: &str) -> PathBuf {
        if let Some(path) = self.options.get(option) {
            return PathBuf::from(path);
        }
        let mut path = self.artifact.as_os_str().to_os_string();
        path.push(match self.release {
            None => DETACHED_SIG_SUFFIX,
            Some(_) => RELEASE_SIG_SUFFIX,
        });
        PathBuf::from(path)
    }

    fn open(&self) -> Result<File, String> {
        File::open(&self.artifact)
            .map_err(|e| format!("failed to read {}: {e}", self.artifact.display()))
    }
}

fn cmd_sign(args: &[String], kind: Kind) -> Result<(), String> {
    let target = Target::parse(args, kind, ["--out", "--key-file"])?;
    let sk = load_secret_key(target.options.get("--key-file").map(Path::new))?;
    let sig_path = target.sig_path("--out");
    let mut file = target.open()?;

    let t0 = Instant::now();
    let sig = match &target.release {
        None => sk.sign_reader(&mut file),
        Some(release) => sk.sign_release(&mut file, release),
    }
    .map_err(|e| format!("failed to sign {}: {e}", target.artifact.display()))?;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    fs::write(&sig_path, &sig)
        .map_err(|e| format!("failed to write {}: {e}", sig_path.display()))?;
    println!(
        "signed {} -> {} ({elapsed_ms:.1} ms)",
        target.artifact.display(),
        sig_path.display()
    );
    Ok(())
}

fn cmd_verify(args: &[String], kind: Kind) -> Result<(), String> {
    let target = Target::parse(args, kind, ["--sig", "--pubkey"])?;
    let pubkey = match target.options.get("--pubkey") {
        Some(raw) => UpdatePublicKey::parse(raw),
        None => pinned_public_key(),
    }
    .map_err(|e| e.to_string())?;
    let sig_path = target.sig_path("--sig");
    let sig_text = fs::read_to_string(&sig_path)
        .map_err(|e| format!("failed to read {}: {e}", sig_path.display()))?;
    let mut file = target.open()?;

    let t0 = Instant::now();
    match &target.release {
        None => verify_reader(&mut file, &sig_text, &pubkey),
        Some(release) => verify_release(&mut file, release, &sig_text, &pubkey),
    }
    .map_err(|e| e.to_string())?;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "verified {} with {} ({elapsed_ms:.1} ms)",
        target.artifact.display(),
        sig_path.display()
    );
    Ok(())
}
