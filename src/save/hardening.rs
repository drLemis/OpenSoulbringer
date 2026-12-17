//! Atomic file replacement and rolling per-file backups for save data.
//!
//! Atomic writes create a temporary file in the same directory as the target,
//! flush and sync it, then rename it over the target. A failed write removes
//! the temporary file and leaves the previous target untouched.
//!
//! Backups are stored in a `backup` subdirectory next to the target:
//!
//! ```text
//! <dir>/s_main.sav            current file
//! <dir>/backup/s_main.sav.1   previous version (newest)
//! <dir>/backup/s_main.sav.2   next older version
//! <dir>/backup/s_main.sav.3   oldest retained version
//! ```
//!
//! Generation numbers are one-based and the retention count defaults to
//! [`DEFAULT_BACKUP_RETENTION`]. Backup rotation only touches files inside the
//! target's own `backup` subdirectory.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::error::SaveError;

/// Default number of per-file backup generations kept.
pub const DEFAULT_BACKUP_RETENTION: usize = 3;
/// Name of the backup subdirectory next to a save file.
pub const BACKUP_DIR_NAME: &str = "backup";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Options controlling save file writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteOptions {
    /// Write a temporary file, flush/sync it, then rename it over the target.
    pub atomic: bool,
    /// Copy the previous target into `<dir>/backup/<file>.<generation>` before
    /// replacing it.
    pub backups: bool,
    /// Number of backup generations to keep when `backups` is enabled.
    pub backup_retention: usize,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            atomic: true,
            backups: true,
            backup_retention: DEFAULT_BACKUP_RETENTION,
        }
    }
}

impl WriteOptions {
    /// Hardened defaults: atomic writes and three rolling backups.
    pub fn hardened() -> Self {
        Self::default()
    }

    /// Disable both atomic replacement and backups (plain direct writes).
    pub fn plain() -> Self {
        Self {
            atomic: false,
            backups: false,
            backup_retention: 0,
        }
    }

    /// Keep atomic writes but disable backups.
    pub fn without_backups(mut self) -> Self {
        self.backups = false;
        self
    }

    /// Disable atomic replacement while keeping the configured backup policy.
    pub fn without_atomic(mut self) -> Self {
        self.atomic = false;
        self
    }

    /// Set the rolling backup retention count.
    pub fn with_backup_retention(mut self, retention: usize) -> Self {
        self.backup_retention = retention;
        self
    }
}

fn io_error(path: &Path, error: io::Error) -> SaveError {
    SaveError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

/// Directory that holds rolling backups for `target`.
pub fn backup_directory(target: &Path) -> PathBuf {
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(BACKUP_DIR_NAME),
        _ => PathBuf::from(".").join(BACKUP_DIR_NAME),
    }
}

/// Path of backup generation `generation` (one-based) for `target`.
pub fn backup_file_path(target: &Path, generation: usize) -> PathBuf {
    let name = target
        .file_name()
        .unwrap_or_else(|| OsStr::new("save"))
        .to_os_string();
    let mut backup_name = OsString::from(name);
    backup_name.push(format!(".{generation}"));
    backup_directory(target).join(backup_name)
}

fn temp_path_for(target: &Path) -> PathBuf {
    let parent = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "save".to_owned());
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.tmp-{}-{counter}", std::process::id()))
}

fn create_temp_file(target: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..32 {
        let path = temp_path_for(target);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        "could not create a unique temporary save file",
    ))
}

fn remove_excess_backups(target: &Path, retention: usize) -> Result<(), SaveError> {
    let backup_dir = backup_directory(target);
    if !backup_dir.is_dir() {
        return Ok(());
    }
    let Some(file_name) = target.file_name() else {
        return Ok(());
    };
    let mut prefix = file_name.to_os_string();
    prefix.push(".");
    let prefix = prefix.to_string_lossy().into_owned();
    let entries = match fs::read_dir(&backup_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_error(&backup_dir, error)),
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(suffix) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Ok(generation) = suffix.parse::<usize>() else {
            continue;
        };
        if generation > retention {
            let path = entry.path();
            if path.is_file() {
                fs::remove_file(&path).map_err(|error| io_error(&path, error))?;
            }
        }
    }
    Ok(())
}

/// Rotate existing backups and copy the current `target` into generation 1.
///
/// Does nothing when `target` does not exist or is not a regular file.
pub fn backup_existing(target: &Path, options: &WriteOptions) -> Result<(), SaveError> {
    if !options.backups || options.backup_retention == 0 {
        return Ok(());
    }
    match fs::metadata(target) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_error(target, error)),
    }

    let retention = options.backup_retention;
    let backup_dir = backup_directory(target);
    fs::create_dir_all(&backup_dir).map_err(|error| io_error(&backup_dir, error))?;
    remove_excess_backups(target, retention)?;

    let oldest = backup_file_path(target, retention);
    if oldest.is_file() {
        fs::remove_file(&oldest).map_err(|error| io_error(&oldest, error))?;
    }
    for generation in (1..retention).rev() {
        let from = backup_file_path(target, generation);
        let to = backup_file_path(target, generation + 1);
        if from.is_file() {
            if to.exists() {
                if to.is_file() {
                    fs::remove_file(&to).map_err(|error| io_error(&to, error))?;
                } else {
                    return Err(SaveError::Io {
                        path: to.clone(),
                        message: "backup destination is not a regular file".to_owned(),
                    });
                }
            }
            fs::rename(&from, &to).map_err(|error| io_error(&to, error))?;
        }
    }
    let newest = backup_file_path(target, 1);
    if newest.exists() {
        if newest.is_file() {
            fs::remove_file(&newest).map_err(|error| io_error(&newest, error))?;
        } else {
            return Err(SaveError::Io {
                path: newest,
                message: "backup destination is not a regular file".to_owned(),
            });
        }
    }
    fs::copy(target, &newest).map_err(|error| io_error(&newest, error))?;
    Ok(())
}

/// Write `target` through a caller-supplied temporary-file writer.
///
/// The writer closure receives the open temporary file in the same directory
/// as `target`. If it returns an error, the temporary file is removed and the
/// target is left unchanged. This is the seam used by tests to simulate an
/// interrupted write.
pub fn write_atomic_with<F>(
    target: &Path,
    options: &WriteOptions,
    write_temp: F,
) -> Result<(), SaveError>
where
    F: FnOnce(&mut File) -> io::Result<()>,
{
    if !options.atomic {
        if options.backups {
            backup_existing(target, options)?;
        }
        let mut file = File::create(target).map_err(|error| io_error(target, error))?;
        write_temp(&mut file).map_err(|error| io_error(target, error))?;
        file.flush().map_err(|error| io_error(target, error))?;
        return Ok(());
    }

    let (temp_path, mut file) =
        create_temp_file(target).map_err(|error| io_error(target, error))?;
    let write_result = (|| -> io::Result<()> {
        write_temp(&mut file)?;
        file.flush()?;
        file.sync_all()
    })();
    if let Err(error) = write_result {
        drop(file);
        let _ = fs::remove_file(&temp_path);
        return Err(io_error(target, error));
    }
    drop(file);

    let replace_result = (|| -> Result<(), SaveError> {
        if options.backups {
            backup_existing(target, options)?;
        }
        fs::rename(&temp_path, target).map_err(|error| io_error(target, error))?;
        Ok(())
    })();
    if let Err(error) = replace_result {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    Ok(())
}

/// Write `bytes` to `target` using the supplied options.
pub fn write_file_with_options(
    target: &Path,
    bytes: &[u8],
    options: &WriteOptions,
) -> Result<(), SaveError> {
    write_atomic_with(target, options, |file| file.write_all(bytes))
}
