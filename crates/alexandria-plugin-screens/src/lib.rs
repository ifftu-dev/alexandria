//! The screen-file index of Alexandria's built-in plugins.
//!
//! A built-in plugin's screen is every file it shows in the webview: `ui/`
//! (except tests), plus its `icon.svg`, `README.md` and `screenshots/`. Only
//! course-scoped plugins are indexed: a global plugin (MCQ) keeps its screen
//! in the binary, and graders always stay embedded.
//!
//! The app's build script embeds this index so a device knows the BLAKE3 hash
//! and size of every screen file of its release, and the release workflow uses
//! [`stage`] to publish each file as an asset named by its hash. Both read the
//! same rule here, so the index and the published files cannot disagree.
//!
//! The demo video clips ([`videos`]) are indexed and published the same way.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file name of the index in a staged release directory.
pub const INDEX_FILENAME: &str = "plugin-screen-index.json";

/// The file name of the public plugin catalog in a staged release directory.
/// The website renders its plugin index page from it.
pub const CATALOG_FILENAME: &str = "plugin-index.json";

/// The catalog's format number; the website refuses any other.
pub const CATALOG_FORMAT: u32 = 1;

/// The public catalog of every built-in plugin in a release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub format: u32,
    /// The release tag, e.g. `v0.12.0-alpha`.
    pub release: String,
    /// Sorted by plugin id.
    pub plugins: Vec<CatalogEntry>,
}

/// One built-in plugin as the website lists it, from its manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub plugin_id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub kinds: Vec<String>,
    pub platforms: Vec<String>,
    pub subject_tags: Vec<String>,
    /// `course` (downloads on first use) or `global` (ships in the app).
    pub scope: String,
    /// Bytes the first use downloads: each distinct screen file once; 0 for
    /// a global plugin.
    pub download_bytes: u64,
}

/// One screen file of one built-in plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenFile {
    /// The manifest `id`: publisher DID + `#` + slug.
    pub plugin_id: String,
    /// The manifest `version`.
    pub version: String,
    /// The plugin's directory under `plugins/builtin/`.
    pub slug: String,
    /// Path inside the bundle, `/`-separated.
    pub path: String,
    /// Lowercase hex BLAKE3 of the file's bytes.
    pub blake3: String,
    /// Size in bytes.
    pub size: u64,
}

/// The file name of the demo video index the app's build script writes.
pub const VIDEO_INDEX_FILENAME: &str = "demo-video-index.json";

/// One demo video clip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoFile {
    /// The file name without its extension; the example courses name it.
    pub id: String,
    /// `mp4` or `webm`.
    pub extension: String,
    /// Lowercase hex BLAKE3 of the file's bytes.
    pub blake3: String,
    /// Size in bytes.
    pub size: u64,
}

/// Index every clip in `dir` (`demo-world/content/videos/`), sorted by id.
/// Anything that is not a video is refused, so no file goes unpublished.
pub fn videos(dir: &Path) -> io::Result<Vec<VideoFile>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let part = |p: Option<&std::ffi::OsStr>| p.and_then(|p| p.to_str()).map(str::to_owned);
        let name = part(path.file_name()).unwrap_or_default();
        if name.starts_with('.') {
            continue;
        }
        let (Some(id), Some(extension)) = (part(path.file_stem()), part(path.extension())) else {
            return Err(invalid(format!("{}: not a video", path.display())));
        };
        if !matches!(extension.as_str(), "mp4" | "webm") {
            return Err(invalid(format!("{}: not a video", path.display())));
        }
        let bytes = fs::read(&path)?;
        out.push(VideoFile {
            id,
            extension,
            blake3: blake3::hash(&bytes).to_hex().to_string(),
            size: bytes.len() as u64,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    if let Some(pair) = out.windows(2).find(|pair| pair[0].id == pair[1].id) {
        return Err(invalid(format!("two clips are named {}", pair[0].id)));
    }
    Ok(out)
}

/// Copy every clip in `dir` into `out_dir` named by its hash, beside the
/// staged screen files.
pub fn stage_videos(dir: &Path, out_dir: &Path) -> io::Result<Vec<VideoFile>> {
    let files = videos(dir)?;
    fs::create_dir_all(out_dir)?;
    for file in &files {
        fs::copy(
            dir.join(format!("{}.{}", file.id, file.extension)),
            out_dir.join(&file.blake3),
        )?;
    }
    Ok(files)
}

/// Whether `rel` (a bundle-relative `/`-separated path) is part of a screen.
pub fn is_screen_file(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if name.starts_with('.') || name.contains(".test.") {
        return false;
    }
    rel.starts_with("ui/")
        || rel.starts_with("screenshots/")
        || rel == "icon.svg"
        || rel == "README.md"
}

/// Index every screen file of every course-scoped plugin under `root`
/// (`plugins/builtin/`), sorted by plugin id then path.
pub fn index(root: &Path) -> io::Result<Vec<ScreenFile>> {
    let mut out = Vec::new();
    for dir in plugin_dirs(root)? {
        let manifest = read_manifest(&dir)?;
        if manifest["scope"].as_str() != Some("course") {
            continue;
        }
        let field = |key: &str| {
            manifest[key]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid(format!("{}: manifest has no {key}", dir.display())))
        };
        let (plugin_id, version) = (field("id")?, field("version")?);
        let slug = slug_of(&dir)?;
        let mut files = BTreeSet::new();
        collect(&dir, &dir, &mut files)?;
        for rel in files.into_iter().filter(|r| is_screen_file(r)) {
            let bytes = fs::read(dir.join(&rel))?;
            out.push(ScreenFile {
                plugin_id: plugin_id.clone(),
                version: version.clone(),
                slug: slug.clone(),
                path: rel,
                blake3: blake3::hash(&bytes).to_hex().to_string(),
                size: bytes.len() as u64,
            });
        }
    }
    out.sort_by(|a, b| (&a.plugin_id, &a.path).cmp(&(&b.plugin_id, &b.path)));
    Ok(out)
}

/// The catalog of every built-in plugin under `root` for `release`. Download
/// sizes come from the same [`index`] the release publishes.
pub fn catalog(root: &Path, release: &str) -> io::Result<Catalog> {
    let files = index(root)?;
    let mut plugins = Vec::new();
    for dir in plugin_dirs(root)? {
        let manifest = read_manifest(&dir)?;
        let text = |key: &str| {
            manifest[key]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| invalid(format!("{}: manifest has no {key}", dir.display())))
        };
        let list = |key: &str| -> Vec<String> {
            manifest[key]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let plugin_id = text("id")?;
        let mut hashes = BTreeSet::new();
        let download_bytes = files
            .iter()
            .filter(|f| f.plugin_id == plugin_id && hashes.insert(f.blake3.clone()))
            .map(|f| f.size)
            .sum();
        plugins.push(CatalogEntry {
            slug: slug_of(&dir)?,
            name: text("name")?,
            description: text("description").unwrap_or_default(),
            version: text("version")?,
            kinds: list("kinds"),
            platforms: list("platforms"),
            subject_tags: list("subject_tags"),
            scope: text("scope").unwrap_or_else(|_| "course".to_owned()),
            download_bytes,
            plugin_id,
        });
    }
    plugins.sort_by(|a, b| a.plugin_id.cmp(&b.plugin_id));
    Ok(Catalog {
        format: CATALOG_FORMAT,
        release: release.to_owned(),
        plugins,
    })
}

/// [`stage`], plus the public [`catalog`] for `release` as
/// [`CATALOG_FILENAME`].
pub fn stage_release(root: &Path, out_dir: &Path, release: &str) -> io::Result<Vec<ScreenFile>> {
    let files = stage(root, out_dir)?;
    let json =
        serde_json::to_vec_pretty(&catalog(root, release)?).map_err(|e| invalid(e.to_string()))?;
    fs::write(out_dir.join(CATALOG_FILENAME), json)?;
    Ok(files)
}

/// Copy every indexed file into `out_dir` named by its hash (a file shared by
/// two plugins is written once), and write the index there as
/// [`INDEX_FILENAME`]. Returns the index.
pub fn stage(root: &Path, out_dir: &Path) -> io::Result<Vec<ScreenFile>> {
    let files = index(root)?;
    fs::create_dir_all(out_dir)?;
    for file in &files {
        let dest = out_dir.join(&file.blake3);
        if !dest.exists() {
            fs::copy(root.join(&file.slug).join(&file.path), dest)?;
        }
    }
    let json = serde_json::to_vec_pretty(&files).map_err(|e| invalid(e.to_string()))?;
    fs::write(out_dir.join(INDEX_FILENAME), json)?;
    Ok(files)
}

/// Every plugin directory (one with a `manifest.json`) under `root`, sorted.
fn plugin_dirs(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(root)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("manifest.json").is_file())
        .collect();
    dirs.sort();
    Ok(dirs)
}

fn read_manifest(dir: &Path) -> io::Result<serde_json::Value> {
    serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)
        .map_err(|e| invalid(format!("{}: {e}", dir.display())))
}

fn slug_of(dir: &Path) -> io::Result<String> {
    dir.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .ok_or_else(|| invalid(format!("{}: not UTF-8", dir.display())))
}

fn collect(root: &Path, dir: &Path, out: &mut BTreeSet<String>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let ty = entry.file_type()?;
        if ty.is_dir() {
            collect(root, &path, out)?;
        } else if ty.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| invalid(e.to_string()))?
                .to_str()
                .ok_or_else(|| invalid(format!("{}: not UTF-8", path.display())))?
                .replace('\\', "/");
            out.insert(rel);
        }
    }
    Ok(())
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn manifest(id: &str, scope: &str) -> Vec<u8> {
        format!(r#"{{"id":"{id}","version":"1.2.0","scope":"{scope}"}}"#).into_bytes()
    }

    #[test]
    fn stages_every_clip_by_its_hash_and_refuses_other_files() {
        let dir = tempdir();
        let (clips, out) = (dir.join("videos"), dir.join("out"));
        write(&clips.join("b.webm"), b"second");
        write(&clips.join("a.mp4"), b"first");
        write(&clips.join(".DS_Store"), b"");
        let files = stage_videos(&clips, &out).unwrap();
        let ids: Vec<_> = files.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(files[0].size, 5);
        assert_eq!(fs::read(out.join(&files[1].blake3)).unwrap(), b"second");

        write(&clips.join("a.webm"), b"same name");
        assert!(videos(&clips).is_err());
        fs::remove_file(clips.join("a.webm")).unwrap();
        write(&clips.join("notes.txt"), b"");
        assert!(videos(&clips).is_err());
    }

    #[test]
    fn indexes_course_plugin_screens_only() {
        let tmp = tempdir();
        let root = tmp.as_path();
        write(
            &root.join("chart/manifest.json"),
            &manifest("did:x#chart", "course"),
        );
        write(&root.join("chart/ui/index.html"), b"<html>");
        write(&root.join("chart/ui/vendor/lib.js"), b"lib");
        write(&root.join("chart/ui/app.test.js"), b"test");
        write(&root.join("chart/ui/.DS_Store"), b"junk");
        write(&root.join("chart/icon.svg"), b"<svg>");
        write(&root.join("chart/README.md"), b"# Chart");
        write(&root.join("chart/screenshots/a.webp"), b"webp");
        write(&root.join("chart/build/build.mjs"), b"build");
        write(&root.join("chart/grader/dist/g.wasm"), b"wasm");
        write(
            &root.join("mcq/manifest.json"),
            &manifest("did:x#mcq", "global"),
        );
        write(&root.join("mcq/ui/index.html"), b"<html>");
        write(&root.join("mcq-grader/src/lib.rs"), b"fn");

        let files = index(root).unwrap();
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "README.md",
                "icon.svg",
                "screenshots/a.webp",
                "ui/index.html",
                "ui/vendor/lib.js"
            ]
        );
        let html = files.iter().find(|f| f.path == "ui/index.html").unwrap();
        assert_eq!(html.plugin_id, "did:x#chart");
        assert_eq!(html.version, "1.2.0");
        assert_eq!(html.slug, "chart");
        assert_eq!(html.size, 6);
        assert_eq!(html.blake3, blake3::hash(b"<html>").to_hex().to_string());
    }

    #[test]
    fn stage_writes_each_file_once_by_hash_with_the_index() {
        let tmp = tempdir();
        let root = tmp.join("builtin");
        for slug in ["a", "b"] {
            write(
                &root.join(slug).join("manifest.json"),
                &manifest(&format!("did:x#{slug}"), "course"),
            );
            write(&root.join(slug).join("ui/shared.js"), b"same bytes");
        }
        let out = tmp.join("out");
        let files = stage(&root, &out).unwrap();
        assert_eq!(files.len(), 2);
        let mut names: Vec<String> = fs::read_dir(&out)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let hash = blake3::hash(b"same bytes").to_hex().to_string();
        assert_eq!(names, [hash.clone(), INDEX_FILENAME.to_string()]);
        assert_eq!(fs::read(out.join(&hash)).unwrap(), b"same bytes");
        let written: Vec<ScreenFile> =
            serde_json::from_slice(&fs::read(out.join(INDEX_FILENAME)).unwrap()).unwrap();
        assert_eq!(written, files);
    }

    #[test]
    fn catalog_lists_every_plugin_with_its_first_download_size() {
        let tmp = tempdir();
        let root = tmp.join("builtin");
        write(
            &root.join("chart/manifest.json"),
            br#"{"id":"did:x#chart","version":"0.1.0","scope":"course","name":"Chart",
                "description":"Graphs.","kinds":["graded","interactive"],
                "platforms":["macos","windows","linux","ios","android"],"subject_tags":["maths"]}"#,
        );
        write(&root.join("chart/ui/index.html"), b"<html>");
        write(&root.join("chart/ui/copy.html"), b"<html>");
        write(&root.join("chart/ui/app.js"), b"app");
        write(
            &root.join("mcq/manifest.json"),
            br#"{"id":"did:x#mcq","version":"1.0.0","scope":"global","name":"MCQ","kinds":["graded"]}"#,
        );
        write(&root.join("mcq/ui/index.html"), b"<html>");

        let out = tmp.join("out");
        stage_release(&root, &out, "v1.2.3").unwrap();
        let written: Catalog =
            serde_json::from_slice(&fs::read(out.join(CATALOG_FILENAME)).unwrap()).unwrap();
        assert_eq!(written.format, CATALOG_FORMAT);
        assert_eq!(written.release, "v1.2.3");
        let ids: Vec<&str> = written
            .plugins
            .iter()
            .map(|p| p.plugin_id.as_str())
            .collect();
        assert_eq!(ids, ["did:x#chart", "did:x#mcq"]);
        let chart = &written.plugins[0];
        assert_eq!(chart.slug, "chart");
        assert_eq!(chart.name, "Chart");
        assert_eq!(chart.kinds, ["graded", "interactive"]);
        assert_eq!(chart.platforms.len(), 5);
        // Two identical files download once: 6 + 3 bytes.
        assert_eq!(chart.download_bytes, 9);
        let mcq = &written.plugins[1];
        assert_eq!((mcq.scope.as_str(), mcq.download_bytes), ("global", 0));
        assert_eq!(mcq.description, "");
    }

    /// A fresh directory under the system temp dir.
    fn tempdir() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alexandria-plugin-screens-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
