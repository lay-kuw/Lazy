//! Thin, safe wrappers around the few libc calls we need.

use std::ffi::CStr;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn is_tty() -> bool {
    unsafe { libc::isatty(0) == 1 && libc::isatty(1) == 1 }
}

pub fn uid() -> u32 {
    unsafe { libc::getuid() }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    let ok = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } == 0;
    if !ok {
        return "localhost".into();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let s = String::from_utf8_lossy(&buf[..end]).into_owned();
    // Short host name only: compact status bars are nicer.
    s.split('.').next().unwrap_or(&s).to_string()
}

pub fn username() -> String {
    if let Ok(u) = std::env::var("USER") {
        if !u.is_empty() {
            return u;
        }
    }
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if !pw.is_null() && !(*pw).pw_name.is_null() {
            return CStr::from_ptr((*pw).pw_name).to_string_lossy().into_owned();
        }
    }
    "user".into()
}

pub fn home_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("HOME") {
        if !h.is_empty() {
            return Some(PathBuf::from(h));
        }
    }
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if !pw.is_null() && !(*pw).pw_dir.is_null() {
            let s = CStr::from_ptr((*pw).pw_dir).to_string_lossy().into_owned();
            return Some(PathBuf::from(s));
        }
    }
    None
}

/// Login shell of the user: $SHELL, then passwd, then /bin/sh.
pub fn user_shell() -> String {
    if let Ok(s) = std::env::var("SHELL") {
        if !s.is_empty() {
            return s;
        }
    }
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if !pw.is_null() && !(*pw).pw_shell.is_null() {
            let s = CStr::from_ptr((*pw).pw_shell).to_string_lossy().into_owned();
            if !s.is_empty() {
                return s;
            }
        }
    }
    "/bin/sh".into()
}

/// Format a unix timestamp in local time with a strftime pattern.
#[allow(deprecated)] // libc::time_t on musl
pub fn strftime(ts: u64, fmt: &str) -> String {
    let Ok(cfmt) = std::ffi::CString::new(fmt) else { return String::new() };
    unsafe {
        let t = ts as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return String::new();
        }
        let mut buf = [0u8; 128];
        let n = libc::strftime(buf.as_mut_ptr().cast(), buf.len(), cfmt.as_ptr(), &tm);
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }
}

pub fn set_cloexec(fd: RawFd) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        if flags >= 0 {
            libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
        }
    }
}

pub fn winsize(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 }
}

/// Open a new pseudo terminal pair (master, slave).
pub fn openpty(cols: u16, rows: u16) -> io::Result<(OwnedFd, OwnedFd)> {
    let mut master: libc::c_int = -1;
    let mut slave: libc::c_int = -1;
    let mut ws = winsize(cols, rows);
    // `*mut` on macOS, `*const` on Linux.
    #[allow(clippy::unnecessary_mut_passed)]
    let r = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &mut ws) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    set_cloexec(master);
    set_cloexec(slave);
    unsafe { Ok((OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave))) }
}

pub fn set_winsize(fd: &impl AsRawFd, cols: u16, rows: u16) {
    let ws = winsize(cols, rows);
    unsafe {
        libc::ioctl(fd.as_raw_fd(), libc::TIOCSWINSZ, &ws);
    }
}

/// Process group currently in the foreground of the terminal.
pub fn foreground_pgrp(fd: &impl AsRawFd) -> Option<i32> {
    let pg = unsafe { libc::tcgetpgrp(fd.as_raw_fd()) };
    (pg > 0).then_some(pg)
}

/// Short command name of a process ("zsh", "vim", ...).
pub fn process_name(pid: i32) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let s = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        let s = s.trim().to_string();
        (!s.is_empty()).then_some(s)
    }
    #[cfg(target_os = "macos")]
    {
        let mut buf = [0u8; 256];
        let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        if n <= 0 {
            return None;
        }
        Some(String::from_utf8_lossy(&buf[..n as usize]).into_owned())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        None
    }
}

/// Working directory of a process, where the platform lets us see it.
pub fn process_cwd(pid: i32) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
    }
    #[cfg(target_os = "macos")]
    {
        unsafe {
            let mut info: libc::proc_vnodepathinfo = std::mem::zeroed();
            let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
            let n = libc::proc_pidinfo(
                pid,
                libc::PROC_PIDVNODEPATHINFO,
                0,
                (&mut info as *mut libc::proc_vnodepathinfo).cast(),
                size,
            );
            if n != size {
                return None;
            }
            let path = CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast());
            Some(PathBuf::from(path.to_string_lossy().into_owned()))
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        None
    }
}

pub fn kill_group(pid: i32, sig: libc::c_int) {
    unsafe {
        libc::kill(-pid, sig);
        libc::kill(pid, sig);
    }
}

pub fn ignore_signal(sig: libc::c_int) {
    unsafe {
        libc::signal(sig, libc::SIG_IGN);
    }
}

/// Wake a thread waiting for terminal input: it sees a window size change.
pub fn wake_input() {
    unsafe {
        libc::kill(libc::getpid(), libc::SIGWINCH);
    }
}

/// uid of the process on the other end of a unix socket.
pub fn peer_uid(fd: &impl AsRawFd) -> Option<u32> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    unsafe {
        let mut cred: libc::ucred = std::mem::zeroed();
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let r = libc::getsockopt(
            fd.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        );
        (r == 0).then_some(cred.uid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        let mut uid: libc::uid_t = 0;
        let mut gid: libc::gid_t = 0;
        let r = unsafe { libc::getpeereid(fd.as_raw_fd(), &mut uid, &mut gid) };
        (r == 0).then_some(uid)
    }
}

/// Detach from the controlling terminal and redirect stdio.
pub fn daemonize_stdio(log: Option<&std::fs::File>) {
    unsafe {
        let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
        if null >= 0 {
            libc::dup2(null, 0);
            libc::dup2(null, 1);
            match log {
                Some(f) => {
                    libc::dup2(f.as_raw_fd(), 2);
                }
                None => {
                    libc::dup2(null, 2);
                }
            }
            if null > 2 {
                libc::close(null);
            }
        }
    }
}

/// Terminal size, never zero (some PTYs report 0x0 until resized).
pub fn term_size() -> (u16, u16) {
    match crossterm::terminal::size() {
        Ok((c, r)) if c > 0 && r > 0 => (c, r),
        _ => (80, 24),
    }
}

/// 1-minute load average.
pub fn load_average() -> Option<f64> {
    let mut v = [0f64; 3];
    let n = unsafe { libc::getloadavg(v.as_mut_ptr(), 3) };
    (n >= 1).then_some(v[0])
}

/// Memory in use, in percent.
pub fn memory_used_percent() -> Option<u8> {
    #[cfg(target_os = "macos")]
    {
        macos_memory_used_percent()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let field = |name: &str| -> Option<f64> {
            text.lines().find(|l| l.starts_with(name))?.split_whitespace().nth(1)?.parse().ok()
        };
        let total = field("MemTotal:")?;
        let avail = field("MemAvailable:")?;
        (total > 0.0).then(|| (((total - avail) / total) * 100.0).round().clamp(0.0, 100.0) as u8)
    }
}

/// Like Activity Monitor's "Memory Used": app memory + wired + compressed.
#[cfg(target_os = "macos")]
#[allow(deprecated)] // libc's mach bindings point to the mach2 crate
fn macos_memory_used_percent() -> Option<u8> {
    unsafe {
        let mut total: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        if libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut total as *mut u64).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        ) != 0
            || total == 0
        {
            return None;
        }
        let mut vm: libc::vm_statistics64 = std::mem::zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let r = libc::host_statistics64(
            libc::mach_host_self(),
            libc::HOST_VM_INFO64,
            (&mut vm as *mut libc::vm_statistics64).cast(),
            &mut count,
        );
        if r != 0 {
            return None;
        }
        let page = libc::sysconf(libc::_SC_PAGESIZE) as u64;
        let app = (vm.internal_page_count as u64).saturating_sub(vm.purgeable_count as u64);
        let used = (app + vm.wire_count as u64 + vm.compressor_page_count as u64) * page;
        Some(((used as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8)
    }
}

/// Battery level in percent and whether it is charging.
pub fn battery() -> Option<(u8, bool)> {
    #[cfg(target_os = "macos")]
    {
        // `pmset` is a process launch; ask at most once a minute, and don't
        // wait for it: the answer shows up with the next refresh.
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        type Reading = Option<(u8, bool)>;
        static CACHE: Mutex<Option<(Instant, Reading)>> = Mutex::new(None);
        let mut c = CACHE.lock().ok()?;
        if let Some((at, v)) = *c {
            if at.elapsed() < Duration::from_secs(60) {
                return v;
            }
        }
        let last = c.and_then(|(_, v)| v);
        *c = Some((Instant::now(), last));
        let _ = std::thread::Builder::new().name("battery".into()).spawn(|| {
            let v = std::process::Command::new("pmset")
                .args(["-g", "batt"])
                .output()
                .ok()
                .and_then(|o| parse_pmset(&String::from_utf8_lossy(&o.stdout)));
            if let Ok(mut c) = CACHE.lock() {
                *c = Some((Instant::now(), v));
            }
        });
        last
    }
    #[cfg(not(target_os = "macos"))]
    {
        let dir = std::fs::read_dir("/sys/class/power_supply").ok()?;
        for e in dir.flatten() {
            let p = e.path();
            let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
            if kind.trim() != "Battery" {
                continue;
            }
            let cap: u8 = std::fs::read_to_string(p.join("capacity")).ok()?.trim().parse().ok()?;
            let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
            return Some((cap.min(100), status.trim() == "Charging"));
        }
        None
    }
}

/// `pmset -g batt` → (percent, charging).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_pmset(out: &str) -> Option<(u8, bool)> {
    let line = out.lines().find(|l| l.contains("InternalBattery"))?;
    let pct = line.split('\t').nth(1)?.split('%').next()?.trim().parse::<u8>().ok()?;
    let charging = line.contains("; charging") || line.contains("; charged") || line.contains("finishing charge");
    Some((pct.min(100), charging))
}

/// Current git branch (or short commit) of the repository containing `dir`.
pub fn git_branch(dir: &std::path::Path) -> Option<String> {
    let mut cur = Some(dir);
    while let Some(d) = cur {
        let git = d.join(".git");
        let git_dir = if git.is_dir() {
            Some(git)
        } else if git.is_file() {
            // Worktrees and submodules: "gitdir: <path>"
            let t = std::fs::read_to_string(&git).ok()?;
            let p = std::path::PathBuf::from(t.trim().strip_prefix("gitdir:")?.trim());
            Some(if p.is_absolute() { p } else { d.join(p) })
        } else {
            None
        };
        if let Some(g) = git_dir {
            let head = std::fs::read_to_string(g.join("HEAD")).ok()?;
            let head = head.trim();
            return Some(match head.strip_prefix("ref: refs/heads/") {
                Some(b) => b.to_string(),
                None => head.chars().take(7).collect(),
            });
        }
        cur = d.parent();
    }
    None
}

/// `/home/me/src/app` → `~/src/app`.
pub fn tilde(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if let Some(h) = home_dir() {
        let h = h.to_string_lossy().into_owned();
        if s == h {
            return "~".into();
        }
        if let Some(rest) = s.strip_prefix(&format!("{h}/")) {
            return format!("~/{rest}");
        }
    }
    s
}

/// Replace the contents of `path` in one step: after a crash or a full disk
/// it holds either the old or the new text, never half of it. Keeps the
/// file's permissions, and follows symlinks (dotfiles often are).
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let (target, perms) = match fs::symlink_metadata(path) {
        Ok(_) => {
            let target = fs::canonicalize(path)?;
            // Renaming over a write-protected file would work; don't.
            let f = fs::OpenOptions::new().write(true).open(&target)?;
            (target, Some(f.metadata()?.permissions()))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (path.to_path_buf(), None),
        Err(e) => return Err(e),
    };
    let mut name = std::ffi::OsString::from(".");
    name.push(target.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    name.push(format!(".lazy-{}", std::process::id()));
    let tmp = target.with_file_name(name);
    let mode = if perms.is_some() { 0o600 } else { 0o666 };
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&tmp)?;
    let done = (|| {
        f.write_all(data)?;
        if let Some(p) = perms {
            f.set_permissions(p)?;
        }
        f.sync_all()?;
        fs::rename(&tmp, &target)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// Open `path` and take an exclusive, non-blocking lock on it. The lock
/// lasts as long as the returned file is open.
pub fn try_lock(path: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(path)?;
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_readable() {
        let m = memory_used_percent();
        assert!(m.is_some_and(|p| p <= 100), "{m:?}");
    }

    #[test]
    fn pmset_output_parses() {
        let out =
            "Now drawing from 'AC Power'\n -InternalBattery-0 (id=123)\t85%; charging; 0:42 remaining present: true\n";
        assert_eq!(parse_pmset(out), Some((85, true)));
        let out = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t17%; discharging; 1:02 remaining\n";
        assert_eq!(parse_pmset(out), Some((17, false)));
        assert_eq!(parse_pmset("Now drawing from 'AC Power'\n"), None);
    }
}
