//! Session management shared by the CLI and the menus: discover, create,
//! rename and end sessions by talking to their servers.

use std::fs;
use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::ipc::{self, Request, Response, SessionInfo};
use crate::paths;

/// Default session names: "Lazy" first, then one per letter, a to z.
pub const DEFAULT_NAMES: &[&str] = &[
    "Lazy", "Alice", "Bella", "Chloe", "Daisy", "Emma", "Flora", "Grace", "Hazel", "Iris", "Julia", "Kate", "Luna",
    "Mia", "Nora", "Olivia", "Poppy", "Quinn", "Rose", "Sophie", "Tina", "Uma", "Violet", "Wendy", "Xena", "Yuki",
    "Zoe",
];

pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("session name can't be empty".into());
    }
    if name.chars().count() > 32 {
        return Err("session name is too long (32 characters max)".into());
    }
    // Socket paths are limited in bytes (about 100); Japanese takes 3 each.
    if name.len() > 60 {
        return Err(format!(
            "session name is too long ({} bytes, 60 max — Japanese characters use 3 bytes each, so up to 20 of them)",
            name.len()
        ));
    }
    if name.starts_with('.') || name.starts_with('-') {
        return Err("session name can't start with '.' or '-'".into());
    }
    if let Some(c) = name.chars().find(|c| c.is_whitespace() || c.is_control() || "/\\:*?\"<>|".contains(*c)) {
        return Err(format!("session name can't contain {c:?}"));
    }
    if crate::cli::RESERVED.contains(&name) {
        return Err(format!("'{name}' is a lazy command; pick another name"));
    }
    Ok(())
}

fn connect(path: &Path) -> io::Result<UnixStream> {
    let s = UnixStream::connect(path)?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    Ok(s)
}

fn request(path: &Path, req: &Request) -> io::Result<Response> {
    let mut s = connect(path)?;
    ipc::send(&mut s, req)?;
    ipc::recv(&mut s)
}

/// The socket path for `name`, refusing names whose path would be too long
/// to connect to.
pub fn socket_of(name: &str) -> Result<PathBuf, String> {
    let p = paths::socket_path(name).map_err(|e| format!("cannot use the runtime directory: {e}"))?;
    // sun_path is 104 bytes on macOS, 108 on Linux.
    if p.as_os_str().len() >= 100 {
        return Err(format!(
            "session name '{name}' is too long for this system's socket path ({}); try a shorter one",
            p.display()
        ));
    }
    Ok(p)
}

pub fn exists(name: &str) -> bool {
    socket_of(name).ok().is_some_and(|p| info_at(&p).is_some())
}

fn info_at(path: &Path) -> Option<SessionInfo> {
    match request(path, &Request::Info) {
        Ok(Response::Info(i)) => Some(i),
        Ok(_) => None,
        Err(e) => {
            // Nobody listening: maybe a server that died. Only remove its
            // socket while holding the name's lock, so a server starting
            // right now (which binds only with the lock held) is never hit.
            if e.kind() == io::ErrorKind::ConnectionRefused {
                remove_stale(path);
            }
            None
        }
    }
}

fn remove_stale(sock: &Path) {
    let Some(name) = sock.file_stem().and_then(|s| s.to_str()) else { return };
    let Ok(lock) = paths::lock_path(name) else { return };
    if let Ok(_held) = crate::sys::try_lock(&lock) {
        // Still refused with the lock in hand: nobody can be serving it.
        if UnixStream::connect(sock).is_err() {
            let _ = fs::remove_file(sock);
        }
    }
}

/// All live sessions, most recently used first. `skip` lets a server list
/// the others without talking to itself.
pub fn list_except(skip: Option<&str>) -> Vec<SessionInfo> {
    let Ok(dir) = paths::runtime_dir() else { return Vec::new() };
    let Ok(entries) = fs::read_dir(&dir) else { return Vec::new() };
    let mut socks = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("sock") {
            continue;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        if Some(stem.as_str()) == skip {
            continue;
        }
        socks.push(p);
    }
    // All at once: sessions that don't answer cost one timeout, not one each.
    let mut out: Vec<SessionInfo> = std::thread::scope(|s| {
        let asked: Vec<_> = socks.iter().map(|p| s.spawn(move || info_at(p))).collect();
        asked.into_iter().filter_map(|t| t.join().ok().flatten()).collect()
    });
    out.sort_by(|a, b| b.last_attached.max(b.created).cmp(&a.last_attached.max(a.created)).then(a.name.cmp(&b.name)));
    out
}

pub fn list() -> Vec<SessionInfo> {
    list_except(None)
}

pub fn most_recent() -> Option<String> {
    let sessions = list();
    // Prefer one nobody is looking at.
    sessions.iter().find(|s| s.clients == 0).or(sessions.first()).map(|s| s.name.clone())
}

pub fn auto_name() -> String {
    let taken: Vec<String> = list().into_iter().map(|s| s.name).collect();
    suggest_name(&taken, &crate::config::Config::load_or_default().session_names())
}

/// A free, friendly session name.
pub fn suggest_name(taken: &[String], names: &[String]) -> String {
    // Case-insensitive: on macOS "alice" and "Alice" share a socket file.
    let free = |n: &str| !taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    if let Some(n) = names.iter().find(|n| free(n) && validate_name(n).is_ok()) {
        return n.to_string();
    }
    (1..).map(|i| format!("lazy-{i}")).find(|n| free(n)).unwrap()
}

/// Start a session server in the background and wait until it listens.
pub fn create(name: &str, layout: &str, cwd: Option<&Path>) -> Result<(), String> {
    validate_name(name)?;
    let sock = socket_of(name)?;
    if info_at(&sock).is_some() {
        return Err(format!("session '{name}' already exists"));
    }
    let cwd = match cwd {
        Some(p) => {
            let p = if p.is_absolute() {
                p.to_path_buf()
            } else {
                std::env::current_dir().map_err(|e| e.to_string())?.join(p)
            };
            if !p.is_dir() {
                return Err(format!("{} is not a directory", p.display()));
            }
            p
        }
        None => std::env::current_dir().unwrap_or_else(|_| crate::sys::home_dir().unwrap_or_else(|| "/".into())),
    };
    let (cols, rows) = crate::sys::term_size();
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the lazy binary: {e}"))?;

    let mut cmd = Command::new(exe);
    cmd.arg("__server")
        .arg(name)
        .arg("--layout")
        .arg(layout)
        .arg("--cwd")
        .arg(&cwd)
        .arg("--cols")
        .arg(cols.to_string())
        .arg("--rows")
        .arg(rows.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Own session: survives the terminal (and the SSH connection) going away.
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start the session server: {e}"))?;

    let start = Instant::now();
    let pid = child.id();
    while start.elapsed() < Duration::from_secs(5) {
        // Only our own server counts: another `lazy new` may have won the name.
        if info_at(&sock).is_some_and(|i| i.pid == pid) {
            // The server double-forks? No: it stays our child until we exit,
            // and is reparented to init afterwards. Reap it if it dies early.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            if exists(name) {
                return Err(format!("session '{name}' already exists"));
            }
            let log = paths::log_file(name);
            return Err(format!("the session server stopped right away ({status}); see {}", log.display()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(format!("the session server did not start in time; see {}", paths::log_file(name).display()))
}

fn simple(name: &str, req: Request) -> Result<(), String> {
    let sock = socket_of(name)?;
    match request(&sock, &req) {
        Ok(Response::Ok) => Ok(()),
        Ok(Response::Error(e)) => Err(e),
        Ok(_) => Err("unexpected reply from the session".into()),
        Err(_) => {
            if info_at(&sock).is_none() {
                Err(format!("no session named '{name}' (see 'lazy ls')"))
            } else {
                Err(format!("session '{name}' did not answer"))
            }
        }
    }
}

pub fn kill(name: &str) -> Result<(), String> {
    simple(name, Request::Kill)
}

pub fn rename(old: &str, new: &str) -> Result<(), String> {
    validate_name(new)?;
    socket_of(new)?;
    if old == new {
        return Ok(());
    }
    if exists(new) {
        return Err(format!("a session named '{new}' already exists"));
    }
    if !exists(old) {
        return Err(format!("no session named '{old}' (see 'lazy ls')"));
    }
    simple(old, Request::Rename(new.to_string()))
}

/// Ask every running session to re-read the config. Returns how many did,
/// and the names of those that didn't.
pub fn reload_all() -> (usize, Vec<String>) {
    let (ok, failed): (Vec<_>, Vec<_>) =
        list().into_iter().map(|s| s.name).partition(|n| simple(n, Request::Reload).is_ok());
    (ok.len(), failed)
}

pub fn kill_cmd(name: Option<&str>, all: bool) -> Result<(), String> {
    if all {
        let sessions = list();
        if sessions.is_empty() {
            println!("✿ no sessions to end");
        }
        for s in sessions {
            kill(&s.name)?;
            println!("✿ ended '{}'", s.name);
        }
        return Ok(());
    }
    let name = name.unwrap_or_default();
    kill(name)?;
    println!("✿ ended '{name}'");
    Ok(())
}

pub fn ago(ts: u64) -> String {
    let now = crate::sys::now();
    let d = now.saturating_sub(ts);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{}m ago", d / 60),
        3600..=86_399 => format!("{}h ago", d / 3600),
        _ => crate::sys::strftime(ts, "%Y-%m-%d %H:%M"),
    }
}

pub fn print_list() -> Result<(), String> {
    let sessions = list();
    if sessions.is_empty() {
        println!("✿ no sessions yet — start one with 'lazy' or 'lazy new <name>'");
        return Ok(());
    }
    let w = sessions.iter().map(|s| s.name.chars().count()).max().unwrap_or(4).max(4);
    println!("  {:<w$}  {:<9}  {:>4}  {:>5}  LAST ATTACHED", "NAME", "STATUS", "TABS", "PANES");
    for s in &sessions {
        let status = if s.clients > 0 { "attached" } else { "detached" };
        let dot = if s.clients > 0 { "●" } else { "○" };
        let when =
            if s.last_attached == 0 { "never".into() } else { crate::sys::strftime(s.last_attached, "%Y-%m-%d %H:%M") };
        let warn = if s.version != ipc::PROTOCOL_VERSION { "  (older lazy version)" } else { "" };
        println!("{dot} {:<w$}  {:<9}  {:>4}  {:>5}  {when}{warn}", s.name, status, s.tabs, s.panes);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_go_in_order() {
        let names: Vec<String> = DEFAULT_NAMES.iter().map(|s| s.to_string()).collect();
        assert_eq!(suggest_name(&[], &names), "Lazy");
        assert_eq!(suggest_name(&["Lazy".into()], &names), "Alice");
        assert_eq!(suggest_name(&["Lazy".into(), "Alice".into(), "Chloe".into()], &names), "Bella");
        assert_eq!(suggest_name(&["lazy".into()], &names), "Alice");
        let all: Vec<String> = names.clone();
        assert_eq!(suggest_name(&all, &names), "lazy-1");
        assert_eq!(suggest_name(&["LAZY-1".into()], &[]), "lazy-2");
        for (i, n) in DEFAULT_NAMES[1..].iter().enumerate() {
            assert_eq!(n.as_bytes()[0], b'A' + i as u8, "{n}");
        }
    }

    #[test]
    fn names() {
        assert!(validate_name("work").is_ok());
        assert!(validate_name("さくら").is_ok());
        assert!(validate_name("my-proj.2").is_ok());
        assert!(validate_name("").is_err());
        assert!(validate_name("a b").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name(".hidden").is_err());
        assert!(validate_name("ls").is_err());
        assert!(validate_name(&"x".repeat(40)).is_err());
        assert!(validate_name(&"あ".repeat(20)).is_ok());
        assert!(validate_name(&"あ".repeat(21)).is_err());
    }
}
