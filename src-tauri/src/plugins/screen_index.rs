//! The screen files of this release's built-in plugins, by hash.
//!
//! `build.rs` indexes every screen file of every course-scoped built-in
//! (plugin id, version, path, BLAKE3, size; see `alexandria-plugin-screens`)
//! and this module embeds that index. A device fetches each file by its hash:
//! from its own store, from peers, then from the network profile's
//! `release_file_origins`, where the release workflow publishes every file as
//! an asset named by its hash under [`release_tag`]. MCQ (the one global
//! plugin) and every grader stay in the binary and are not indexed.

use std::sync::LazyLock;

pub use alexandria_plugin_screens::ScreenFile;

const INDEX_JSON: &str = include_str!(concat!(env!("OUT_DIR"), "/plugin-screen-index.json"));

static INDEX: LazyLock<Vec<ScreenFile>> = LazyLock::new(|| {
    serde_json::from_str(INDEX_JSON).expect("build.rs writes a valid screen index")
});

/// Every indexed screen file, sorted by plugin id then path.
pub fn all() -> &'static [ScreenFile] {
    &INDEX
}

/// The screen files of one plugin version.
pub fn files_of<'a>(
    plugin_id: &'a str,
    version: &'a str,
) -> impl Iterator<Item = &'static ScreenFile> + 'a {
    all()
        .iter()
        .filter(move |f| f.plugin_id == plugin_id && f.version == version)
}

/// The release tag this binary's screen files are published under.
pub fn release_tag() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::plugin::PluginScope;
    use crate::plugins::builtins::BUILTIN_PLUGINS;
    use crate::plugins::manifest;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn hex(bytes: &[u8]) -> String {
        blake3::hash(bytes).to_hex().to_string()
    }

    /// Every course-scoped built-in has its whole `ui/` tree (tests and
    /// dotfiles aside) indexed under its shipped version; MCQ has nothing.
    #[test]
    fn every_course_screen_file_is_indexed() {
        fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let path = format!("{rel}/{name}");
                if entry.path().is_dir() {
                    walk(&entry.path(), &path, out);
                } else if !name.contains(".test.") {
                    out.push(path);
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/builtin");
        let mut indexed_plugins = 0;
        for bundle in BUILTIN_PLUGINS {
            let m = manifest::parse_and_validate(bundle.manifest_json).unwrap();
            let indexed: Vec<String> = files_of(&m.id, &m.version)
                .map(|f| f.path.clone())
                .collect();
            if m.scope != PluginScope::Course {
                assert!(indexed.is_empty(), "{}", bundle.slug);
                continue;
            }
            indexed_plugins += 1;
            let mut on_disk = Vec::new();
            walk(&root.join(bundle.slug).join("ui"), "ui", &mut on_disk);
            for path in on_disk {
                assert!(
                    indexed.contains(&path),
                    "{}/{path} is not indexed",
                    bundle.slug
                );
            }
        }
        let distinct: BTreeSet<&str> = all().iter().map(|f| f.plugin_id.as_str()).collect();
        assert_eq!(distinct.len(), indexed_plugins);
    }

    /// Every indexed file hashes and sizes the same on disk in
    /// `plugins/builtin/`.
    #[test]
    fn the_index_matches_the_files_in_plugins_builtin() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/builtin");
        for file in all() {
            let bytes = std::fs::read(root.join(&file.slug).join(&file.path))
                .unwrap_or_else(|e| panic!("{}/{}: {e}", file.slug, file.path));
            assert_eq!(hex(&bytes), file.blake3, "{}/{}", file.slug, file.path);
            assert_eq!(bytes.len() as u64, file.size, "{}/{}", file.slug, file.path);
        }
    }

    #[test]
    fn the_release_tag_is_the_app_version() {
        assert_eq!(release_tag(), concat!("v", env!("CARGO_PKG_VERSION")));
    }
}
