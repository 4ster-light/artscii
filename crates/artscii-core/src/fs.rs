//! Safe atomic filesystem writes and caller-configurable path confinement.
//!
//! All file writes in ArtSCII go through sibling temporary files created with
//! [`OpenOptions::create_new(true)`](std::fs::OpenOptions::create_new) so that
//! shared directories (such as `/tmp`) are not vulnerable to pre-planted
//! symlinks and failed writes never leave truncated destination files behind.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{ArtsciiError, Result};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
const MAX_TEMP_ATTEMPTS: usize = 64;

/// Controls which host filesystem paths an embeddable ArtSCII library is
/// permitted to read or write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PathPolicy {
    /// Permit any host filesystem path (appropriate for local CLI usage).
    #[default]
    AllowAll,
    /// Restrict filesystem access to paths inside a canonicalized root
    /// directory. Traversal outside the root (including via symlinks) is
    /// rejected with [`ArtsciiError::PathDenied`].
    ConfinedTo(PathBuf),
    /// Reject all filesystem access (appropriate for memory-only callers).
    Disabled,
}

impl PathPolicy {
    /// Create a confined policy rooted at `root`, canonicalizing `root` up front.
    pub fn confined_to(root: impl AsRef<Path>) -> Result<Self> {
        let canonical = fs::canonicalize(root.as_ref())?;
        Ok(Self::ConfinedTo(canonical))
    }

    /// Validate and resolve a path for reading under this policy.
    pub fn resolve_read(&self, path: &Path) -> Result<PathBuf> {
        match self {
            Self::AllowAll => Ok(path.to_path_buf()),
            Self::Disabled => Err(ArtsciiError::PathDenied(path.to_path_buf())),
            Self::ConfinedTo(root) => {
                let canonical_root = fs::canonicalize(root)?;
                let canonical_target = fs::canonicalize(path)?;
                if canonical_target.starts_with(&canonical_root) {
                    Ok(canonical_target)
                } else {
                    Err(ArtsciiError::PathDenied(path.to_path_buf()))
                }
            }
        }
    }

    /// Validate and resolve a destination path for writing under this policy.
    ///
    /// Canonicalizes the parent directory (which must already exist) and checks
    /// that the destination stays within the confined root.
    pub fn resolve_write(&self, path: &Path) -> Result<PathBuf> {
        match self {
            Self::AllowAll => Ok(path.to_path_buf()),
            Self::Disabled => Err(ArtsciiError::PathDenied(path.to_path_buf())),
            Self::ConfinedTo(root) => {
                let canonical_root = fs::canonicalize(root)?;
                let file_name = path
                    .file_name()
                    .ok_or_else(|| ArtsciiError::PathDenied(path.to_path_buf()))?;
                let parent = parent_dir(path);
                let canonical_parent = fs::canonicalize(parent)?;
                let candidate = canonical_parent.join(file_name);
                if candidate.starts_with(&canonical_root) {
                    Ok(candidate)
                } else {
                    Err(ArtsciiError::PathDenied(path.to_path_buf()))
                }
            }
        }
    }
}

/// Atomically write `contents` to `path` via a sibling temporary file created
/// with `create_new(true)`, `sync_all`, atomic `fs::rename`, and parent
/// directory sync.
pub fn write_file_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut temp = TempOutputFile::create_sibling(path)?;
    temp.file_mut().write_all(contents)?;
    temp.persist()
}

#[derive(Debug)]
struct TempPathGuard {
    temp_path: PathBuf,
    persisted: bool,
}

impl Drop for TempPathGuard {
    fn drop(&mut self) {
        if !self.persisted {
            let _ = fs::remove_file(&self.temp_path);
        }
    }
}

/// An open sibling temporary file that is atomically renamed into place on
/// [`persist`](Self::persist), or unlinked on drop if an error occurs first.
#[derive(Debug)]
pub struct TempOutputFile {
    // Declared first so the file handle is always closed before `guard` unlinks
    // `temp_path` on drop (required on Windows).
    file: File,
    target_path: PathBuf,
    guard: TempPathGuard,
}

impl TempOutputFile {
    /// Create a brand-new sibling temporary file in the same directory as
    /// `target` using `OpenOptions::create_new(true)`.
    pub fn create_sibling(target: &Path) -> io::Result<Self> {
        let (file, temp_path) = create_unique_sibling(target)?;
        Ok(Self {
            file,
            target_path: target.to_path_buf(),
            guard: TempPathGuard {
                temp_path,
                persisted: false,
            },
        })
    }

    /// Borrow the underlying temporary file handle for writing.
    pub fn file_mut(&mut self) -> &mut File {
        &mut self.file
    }

    /// Path of the temporary file on disk.
    pub fn path(&self) -> &Path {
        &self.guard.temp_path
    }

    /// Flush file data to disk, atomically replace the target path, and sync
    /// the parent directory.
    pub fn persist(self) -> io::Result<()> {
        let Self {
            file,
            target_path,
            mut guard,
        } = self;
        sync_and_close(file)?;
        fs::rename(&guard.temp_path, &target_path)?;
        guard.persisted = true;
        sync_parent_dir(&target_path)?;
        Ok(())
    }
}

fn sync_and_close(file: File) -> io::Result<()> {
    file.sync_all()
}

/// A uniquely reserved sibling file path (preserving the target's extension)
/// for external writers such as FFmpeg that open their own output path.
///
/// Created atomically with `create_new(true)` to guarantee no pre-existing
/// symlink occupies the path, and unlinked on drop unless [`persist`](Self::persist)
/// succeeds.
#[derive(Debug)]
pub struct ReservedTempPath {
    temp_path: PathBuf,
    target_path: PathBuf,
    persisted: bool,
}

impl ReservedTempPath {
    /// Atomically reserve a unique sibling path next to `target` preserving
    /// `target`'s file extension (so container muxers can infer the format).
    pub fn create_sibling(target: &Path) -> io::Result<Self> {
        let (_file, temp_path) = create_unique_sibling(target)?;
        Ok(Self {
            temp_path,
            target_path: target.to_path_buf(),
            persisted: false,
        })
    }

    /// Path that the external writer should write into.
    pub fn path(&self) -> &Path {
        &self.temp_path
    }

    /// Atomically rename the written temporary file to the final target path
    /// and sync the parent directory.
    pub fn persist(mut self) -> io::Result<()> {
        fs::rename(&self.temp_path, &self.target_path)?;
        self.persisted = true;
        sync_parent_dir(&self.target_path)?;
        Ok(())
    }
}

impl Drop for ReservedTempPath {
    fn drop(&mut self) {
        if !self.persisted {
            let _ = fs::remove_file(&self.temp_path);
        }
    }
}

fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn create_unique_sibling(target: &Path) -> io::Result<(File, PathBuf)> {
    let dir = parent_dir(target);
    let pid = std::process::id();
    let ext = target.extension();

    for _ in 0..MAX_TEMP_ATTEMPTS {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut name = OsString::from(format!(".artscii-tmp-{pid}-{seq}"));
        if let Some(ext) = ext {
            name.push(".");
            name.push(ext);
        }
        let candidate = dir.join(name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((file, candidate)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "failed to create a unique temporary output file",
    ))
}

#[cfg(unix)]
fn sync_parent_dir(target: &Path) -> io::Result<()> {
    let dir = parent_dir(target);
    if let Ok(dir_file) = File::open(dir) {
        // Some virtual filesystems (e.g. tmpfs variants, FUSE) return EINVAL
        // or EROFS on directory fsync; tolerate those while propagating I/O failures.
        if let Err(err) = dir_file.sync_all()
            && !matches!(
                err.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::PermissionDenied
            )
        {
            return Err(err);
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn sync_parent_dir(_target: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_test_dir(label: &str) -> PathBuf {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "artscii-core-fs-test-{label}-{}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_file_atomic_creates_and_replaces_without_leaving_temps() {
        let dir = unique_test_dir("atomic");
        let target = dir.join("out.txt");

        write_file_atomic(&target, b"first").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");

        write_file_atomic(&target, b"second").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second");

        let entries: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropped_temp_file_is_cleaned_up() {
        let dir = unique_test_dir("cleanup");
        let target = dir.join("never.gif");
        let temp_path = {
            let temp = TempOutputFile::create_sibling(&target).unwrap();
            let p = temp.path().to_path_buf();
            assert!(p.exists());
            assert_eq!(p.extension().and_then(|e| e.to_str()), Some("gif"));
            p
        };
        assert!(!temp_path.exists());
        assert!(!target.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_policy_enforces_disabled_and_confined_roots() {
        let dir = unique_test_dir("policy");
        let inside = dir.join("ok.txt");
        fs::write(&inside, b"hi").unwrap();

        let outside_dir = unique_test_dir("outside");
        let outside = outside_dir.join("escape.txt");
        fs::write(&outside, b"nope").unwrap();

        let disabled = PathPolicy::Disabled;
        assert!(matches!(
            disabled.resolve_read(&inside),
            Err(ArtsciiError::PathDenied(_))
        ));
        assert!(matches!(
            disabled.resolve_write(&inside),
            Err(ArtsciiError::PathDenied(_))
        ));

        let confined = PathPolicy::confined_to(&dir).unwrap();
        assert!(confined.resolve_read(&inside).is_ok());
        assert!(confined.resolve_write(&dir.join("new.txt")).is_ok());
        assert!(matches!(
            confined.resolve_read(&outside),
            Err(ArtsciiError::PathDenied(_))
        ));
        assert!(matches!(
            confined.resolve_write(&outside),
            Err(ArtsciiError::PathDenied(_))
        ));

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside_dir);
    }
}
