//! Files and folders only the owning account can read.
//!
//! On Unix desktops a folder is created `0700` and a file `0600`, and existing
//! ones are brought to the same modes. iOS, Android and Windows already keep
//! app data private to the app or the account, so there the modes are left to
//! the system.

use std::io::{self, Write};
use std::path::Path;

/// Create `dir` and any missing parents, readable by the owner only.
pub fn create_dir(dir: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)?;
    restrict(dir);
    Ok(())
}

/// Write `bytes` to `file`, readable by the owner only.
pub fn write(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut opened = create(file, true)?;
    opened.write_all(bytes)?;
    opened.sync_all()
}

/// Make sure `file` exists, readable by the owner only. Its content is kept.
pub fn ensure_file(file: &Path) -> io::Result<()> {
    create(file, false).map(drop)
}

fn create(file: &Path, truncate: bool) -> io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(truncate);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let opened = options.open(file)?;
    restrict(file);
    Ok(opened)
}

/// Take away every other account's access to an existing file or folder.
///
/// A drive that keeps no Unix modes refuses the change. That is logged rather
/// than returned, so a profile on such a drive still opens.
pub fn restrict(path: &Path) {
    #[cfg(all(unix, not(any(target_os = "ios", target_os = "android"))))]
    {
        use std::os::unix::fs::PermissionsExt;
        let result = std::fs::metadata(path).and_then(|metadata| {
            let mode = if metadata.is_dir() { 0o700 } else { 0o600 };
            if metadata.permissions().mode() & 0o777 == mode {
                return Ok(());
            }
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        });
        if let Err(error) = result {
            log::warn!("could not restrict {}: {error}", path.display());
        }
    }
    #[cfg(not(all(unix, not(any(target_os = "ios", target_os = "android")))))]
    let _ = path;
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn new_and_existing_entries_are_readable_by_the_owner_only() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("outer/inner");
        create_dir(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(dir.parent().unwrap()), 0o700);

        let file = dir.join("file");
        std::fs::write(&file, b"kept").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        ensure_file(&file).unwrap();
        assert_eq!(mode(&file), 0o600);
        assert_eq!(std::fs::read(&file).unwrap(), b"kept");

        write(&file, b"new").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"new");

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        create_dir(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
    }
}
