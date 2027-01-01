//! `alexandria-plugin-screens stage <plugins/builtin> <out-dir>
//! [--release <tag>] [--videos <dir>]`: copy every built-in screen file into
//! `out-dir` named by its BLAKE3 hash, with the index beside them, ready to
//! upload as release assets. `--release` also writes the public plugin
//! catalog (`plugin-index.json`); `--videos` also stages the demo clips.

use std::io;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: alexandria-plugin-screens stage <plugins/builtin> <out-dir> \
                     [--release <tag>] [--videos <dir>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [cmd, root, out, flags @ ..] = args.as_slice() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let (mut release, mut videos) = (None, None);
    for flag in flags.chunks(2) {
        match flag {
            [name, tag] if name == "--release" => release = Some(tag),
            [name, dir] if name == "--videos" => videos = Some(dir),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    if cmd != "stage" {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    match stage(
        Path::new(root),
        Path::new(out),
        release.map(String::as_str),
        videos.map(Path::new),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn stage(root: &Path, out: &Path, release: Option<&str>, videos: Option<&Path>) -> io::Result<()> {
    let files = match release {
        Some(tag) => alexandria_plugin_screens::stage_release(root, out, tag)?,
        None => alexandria_plugin_screens::stage(root, out)?,
    };
    let bytes: u64 = files.iter().map(|f| f.size).sum();
    println!("staged {} screen files ({bytes} bytes)", files.len());
    if let Some(dir) = videos {
        let clips = alexandria_plugin_screens::stage_videos(dir, out)?;
        let bytes: u64 = clips.iter().map(|f| f.size).sum();
        println!("staged {} demo videos ({bytes} bytes)", clips.len());
    }
    Ok(())
}
