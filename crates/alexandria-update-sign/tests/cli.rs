use std::fs;
use std::process::Command;

use tempfile::TempDir;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_alexandria-update-sign"))
}

#[test]
fn cli_keygen_sign_verify_roundtrip_and_failure_modes() {
    let dir = TempDir::new().expect("tempdir");
    let key_path = dir.path().join("update.sk");
    let artifact_path = dir.path().join("Alexandria-1.0.0.AppImage");
    let sig_path = dir.path().join("Alexandria-1.0.0.AppImage.slhdsa.sig");

    // 1. Keygen writing secret key to file.
    let keygen_out = bin()
        .args(["keygen", "--out", key_path.to_str().unwrap()])
        .output()
        .expect("run keygen");
    assert!(
        keygen_out.status.success(),
        "keygen failed: {}",
        String::from_utf8_lossy(&keygen_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&keygen_out.stdout);
    let pubkey = stdout
        .lines()
        .find_map(|l| l.strip_prefix("PUBLIC_KEY"))
        .map(str::trim)
        .expect("PUBLIC_KEY line")
        .to_string();
    assert!(pubkey.starts_with("slhdsa-sha2-192s-pk1:"));

    // 2. pubkey subcommand derives matching public key from env var.
    let secret_text = fs::read_to_string(&key_path).expect("read secret key");
    let pubkey_out = bin()
        .arg("pubkey")
        .env("ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY", secret_text.trim())
        .output()
        .expect("run pubkey");
    assert!(pubkey_out.status.success());
    assert_eq!(String::from_utf8_lossy(&pubkey_out.stdout).trim(), pubkey);

    // 3. Sign an artifact using the env var.
    fs::write(&artifact_path, b"update-artifact-bytes-v1").expect("write artifact");
    let sign_out = bin()
        .args(["sign", artifact_path.to_str().unwrap()])
        .env("ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY", secret_text.trim())
        .output()
        .expect("run sign");
    assert!(
        sign_out.status.success(),
        "sign failed: {}",
        String::from_utf8_lossy(&sign_out.stderr)
    );
    assert!(sig_path.exists(), "default .slhdsa.sig must be created");

    // 4. Verify passes with matching pubkey.
    let verify_out = bin()
        .args([
            "verify",
            artifact_path.to_str().unwrap(),
            "--pubkey",
            &pubkey,
        ])
        .output()
        .expect("run verify");
    assert!(
        verify_out.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&verify_out.stderr)
    );

    // 5. Tampered artifact fails verify.
    fs::write(&artifact_path, b"update-artifact-bytes-v1-tampered").expect("tamper artifact");
    let tampered_out = bin()
        .args([
            "verify",
            artifact_path.to_str().unwrap(),
            "--pubkey",
            &pubkey,
        ])
        .output()
        .expect("run verify tampered");
    assert!(
        !tampered_out.status.success(),
        "tampered artifact must fail verification"
    );

    // 6. Wrong public key fails verify on original artifact.
    fs::write(&artifact_path, b"update-artifact-bytes-v1").expect("restore artifact");
    let key2_path = dir.path().join("other.sk");
    let keygen2 = bin()
        .args(["keygen", "--out", key2_path.to_str().unwrap()])
        .output()
        .expect("run keygen 2");
    let wrong_pubkey = String::from_utf8_lossy(&keygen2.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("PUBLIC_KEY"))
        .map(str::trim)
        .expect("PUBLIC_KEY 2")
        .to_string();
    let wrong_key_out = bin()
        .args([
            "verify",
            artifact_path.to_str().unwrap(),
            "--pubkey",
            &wrong_pubkey,
        ])
        .output()
        .expect("run verify wrong key");
    assert!(
        !wrong_key_out.status.success(),
        "wrong public key must fail verification"
    );
}

#[test]
fn cli_release_signature_roundtrip_and_refusals() {
    let dir = TempDir::new().expect("tempdir");
    let key = dir.path().join("update.sk");
    let artifact = dir.path().join("app.AppImage");
    fs::write(&artifact, b"installer").expect("write artifact");
    let run = |args: &[&str]| {
        let out = bin().args(args).output().expect("run");
        (
            out.status.success(),
            String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap(),
        )
    };
    let (key, artifact) = (key.to_str().unwrap(), artifact.to_str().unwrap());
    let (_, out) = run(&["keygen", "--out", key]);
    let pubkey = out
        .lines()
        .find_map(|l| l.strip_prefix("PUBLIC_KEY"))
        .expect("PUBLIC_KEY line")
        .trim();

    let named = ["--version", "1.2.3", "--platform", "linux-x86_64"];
    let sign = [
        &["sign-release", artifact],
        &named[..],
        &["--key-file", key],
    ]
    .concat();
    let (ok, out) = run(&sign);
    assert!(ok, "{out}");
    let sig = format!("{artifact}.release.slhdsa.sig");
    assert!(fs::metadata(&sig).is_ok());

    let verify = |named: &[&str]| {
        run(&[&["verify-release", artifact], named, &["--pubkey", pubkey]].concat())
    };
    assert!(verify(&named).0);
    for (named, message) in [
        (
            &["--version", "1.2.4", "--platform", "linux-x86_64"][..],
            "not for version 1.2.4 on linux-x86_64",
        ),
        (
            &["--version", "1.2.3", "--platform", "windows-x86_64"],
            "not for version 1.2.3 on windows-x86_64",
        ),
        (
            &["--version", "1.2.3"],
            "--version and --platform are required",
        ),
        (
            &["--version", "1.2.3", "--version", "1.2.4"],
            "--version is given twice",
        ),
        (
            &["--version", "1.2.3\n", "--platform", "linux-x86_64"],
            "is not a version",
        ),
    ] {
        let (ok, out) = verify(named);
        assert!(!ok && out.contains(message), "{named:?}: {out}");
    }
    let (_, out) = run(&["keygen", "--out", &format!("{key}.other")]);
    let other_pubkey = out
        .lines()
        .find_map(|l| l.strip_prefix("PUBLIC_KEY"))
        .expect("other PUBLIC_KEY line")
        .trim();
    let (ok, out) = run(&[
        &["verify-release", artifact],
        &named[..],
        &["--pubkey", other_pubkey],
    ]
    .concat());
    assert!(!ok && out.contains("not for version 1.2.3"), "{out}");

    let (ok, out) = run(&["verify", artifact, "--sig", &sig, "--pubkey", pubkey]);
    assert!(!ok && out.contains("unexpected header"), "{out}");
    let (ok, out) = run(&["sign", artifact, "--version", "1.2.3"]);
    assert!(!ok && out.contains("unexpected argument"), "{out}");

    fs::write(artifact, b"another installer").expect("change artifact");
    let (ok, out) = verify(&named);
    assert!(!ok && out.contains("not for version 1.2.3"), "{out}");
}
