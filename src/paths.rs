//! Where lazy keeps its files. Everything is per user.
//!
//! * sockets: `$XDG_RUNTIME_DIR/lazy/` or `/tmp/lazy-<uid>/` (mode 0700)
//! * config:  `$XDG_CONFIG_HOME/lazy/config.toml` or `~/.config/lazy/config.toml`
//! * state:   `$XDG_STATE_HOME/lazy/` or `~/.local/state/lazy/` (logs)

use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::PathBuf;

use crate::sys;

fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() && PathBuf::from(&v).is_absolute() => PathBuf::from(v),
        _ => sys::home_dir().unwrap_or_else(|| PathBuf::from("/tmp")).join(fallback),
    }
}

pub fn config_dir() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("lazy")
}

pub fn config_file() -> PathBuf {
    if let Some(p) = std::env::var_os("LAZY_CONFIG") {
        return PathBuf::from(p);
    }
    config_dir().join("config.toml")
}

pub fn state_dir() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state").join("lazy")
}

/// Directory holding the session sockets. Created on demand with 0700 and
/// verified to be owned by us so other users can never reach our sessions.
pub fn runtime_dir() -> io::Result<PathBuf> {
    let dir = if let Some(p) = std::env::var_os("LAZY_RUNTIME_DIR") {
        PathBuf::from(p)
    } else {
        match std::env::var_os("XDG_RUNTIME_DIR") {
            Some(v) if !v.is_empty() && PathBuf::from(&v).is_dir() => PathBuf::from(v).join("lazy"),
            _ => PathBuf::from(format!("/tmp/lazy-{}", sys::uid())),
        }
    };

    match fs::DirBuilder::new().mode(0o700).recursive(true).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }

    let meta = fs::symlink_metadata(&dir)?;
    if !meta.is_dir() || meta.uid() != sys::uid() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is not a directory owned by you; refusing to use it", dir.display()),
        ));
    }
    if meta.mode() & 0o077 != 0 {
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir)
}

pub fn socket_path(name: &str) -> io::Result<PathBuf> {
    Ok(runtime_dir()?.join(format!("{name}.sock")))
}

/// Held (flock) by the server that owns the name, so two servers can never
/// claim the same session name at once. Lock files are never deleted: a
/// process could otherwise lock a file that was just replaced by a new one.
pub fn lock_path(name: &str) -> io::Result<PathBuf> {
    Ok(runtime_dir()?.join(format!("{name}.lock")))
}

pub fn log_file(name: &str) -> PathBuf {
    state_dir().join(format!("{name}.log"))
}
