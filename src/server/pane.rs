//! A pane: a shell on a PTY plus its terminal emulator state.

use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::time::Instant;

use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::{Config as TermConfig, Term};
use alacritty_terminal::vte::ansi::Processor;

use super::Ev;
use crate::layout::PaneId;
use crate::sys;

#[derive(Clone, Default)]
pub struct Listener {
    pub events: Rc<RefCell<Vec<TermEvent>>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        self.events.borrow_mut().push(event);
    }
}

pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

pub struct Pane {
    pub term: Term<Listener>,
    parser: Processor,
    listener: Listener,
    master: OwnedFd,
    writer: Sender<Vec<u8>>,
    pub child: Option<Child>,
    pub pid: i32,
    pub cols: u16,
    pub rows: u16,
    /// Title set by the program (OSC 0/2).
    pub title: String,
    /// Name of the foreground process ("zsh", "vim", ...).
    pub process: String,
    pub exited: bool,
    /// Tells the reader thread that nobody looks at the output any more.
    closed: Arc<AtomicBool>,
}

pub struct Spawn<'a> {
    pub id: PaneId,
    pub shell: &'a str,
    pub cwd: &'a Path,
    pub cols: u16,
    pub rows: u16,
    pub scrollback: usize,
    pub session: &'a str,
}

impl Pane {
    pub fn spawn(s: Spawn<'_>, events: SyncSender<Ev>) -> std::io::Result<Pane> {
        let cols = s.cols.max(2);
        let rows = s.rows.max(1);
        let (master, slave) = sys::openpty(cols, rows)?;

        let shell_name = Path::new(s.shell).file_name().and_then(|n| n.to_str()).unwrap_or("sh").to_string();
        let mut cmd = Command::new(s.shell);
        {
            use std::os::unix::process::CommandExt;
            // Login shell, like a fresh terminal window: "-zsh".
            cmd.arg0(format!("-{shell_name}"));
        }
        let cwd = if s.cwd.is_dir() { s.cwd.to_path_buf() } else { sys::home_dir().unwrap_or_else(|| "/".into()) };
        cmd.current_dir(&cwd)
            .env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .env("LAZY", "1")
            .env("LAZY_SESSION", s.session)
            .env("LAZY_PANE", s.id.to_string())
            .env_remove("LINES")
            .env_remove("COLUMNS")
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        unsafe {
            use std::os::unix::process::CommandExt;
            cmd.pre_exec(|| {
                // New session with the PTY as controlling terminal.
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // Default signal handling for the shell.
                for sig in [
                    libc::SIGCHLD,
                    libc::SIGHUP,
                    libc::SIGINT,
                    libc::SIGQUIT,
                    libc::SIGTERM,
                    libc::SIGALRM,
                    libc::SIGPIPE,
                ] {
                    libc::signal(sig, libc::SIG_DFL);
                }
                Ok(())
            });
        }
        // lazy speaks UTF-8; give shells a UTF-8 locale when none is set, or
        // when the one passed in (often forwarded by SSH) isn't installed here.
        if !locale_usable() {
            cmd.env("LANG", "C.UTF-8").env_remove("LC_ALL").env_remove("LC_CTYPE");
        }
        let child = cmd.spawn()?;
        let pid = child.id() as i32;

        // Reader thread: PTY output → main loop.
        let mut reader = File::from(master.try_clone()?);
        let id = s.id;
        let closed = Arc::new(AtomicBool::new(false));
        let gone = closed.clone();
        std::thread::Builder::new().name(format!("pty-read-{id}")).spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    // Programs that outlive their pane can still write.
                    Ok(_) if gone.load(Ordering::Relaxed) => continue,
                    Ok(n) => {
                        if events.send(Ev::Pty(id, buf[..n].to_vec())).is_err() {
                            return;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            let _ = events.send(Ev::PtyClosed(id));
        })?;

        // Writer thread: keeps the main loop from blocking on a busy child.
        let (writer, rx) = mpsc::channel::<Vec<u8>>();
        let mut w = File::from(master.try_clone()?);
        std::thread::Builder::new().name(format!("pty-write-{id}")).spawn(move || {
            while let Ok(data) = rx.recv() {
                if w.write_all(&data).is_err() {
                    break;
                }
            }
        })?;

        let listener = Listener::default();
        let config = TermConfig { scrolling_history: s.scrollback, ..Default::default() };
        let term = Term::new(config, &Size { cols, rows }, listener.clone());

        Ok(Pane {
            term,
            parser: Processor::new(),
            listener,
            master,
            writer,
            child: Some(child),
            pid,
            cols,
            rows,
            title: String::new(),
            process: shell_name,
            exited: false,
            closed,
        })
    }

    pub fn write(&self, data: impl Into<Vec<u8>>) {
        let _ = self.writer.send(data.into());
    }

    /// Feed PTY output; returns terminal events to handle.
    pub fn feed(&mut self, data: &[u8]) -> Vec<TermEvent> {
        self.parser.advance(&mut self.term, data);
        std::mem::take(&mut *self.listener.events.borrow_mut())
    }

    /// When the synchronized update in progress, if any, has to end.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    /// End a synchronized update; returns terminal events like `feed`.
    pub fn end_sync(&mut self) -> Vec<TermEvent> {
        self.parser.stop_sync(&mut self.term);
        std::mem::take(&mut *self.listener.events.borrow_mut())
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(2);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.term.resize(Size { cols, rows });
        sys::set_winsize(&self.master, cols, rows);
    }

    pub fn window_size(&self) -> WindowSize {
        WindowSize { num_lines: self.rows, num_cols: self.cols, cell_width: 8, cell_height: 16 }
    }

    /// Refresh the foreground process name. Returns true when it changed.
    pub fn refresh_process(&mut self) -> bool {
        let name =
            sys::foreground_pgrp(&self.master).and_then(sys::process_name).unwrap_or_else(|| self.process.clone());
        if name != self.process {
            self.process = name;
            true
        } else {
            false
        }
    }

    /// Working directory of whatever runs in the foreground (for new panes).
    pub fn cwd(&self) -> Option<PathBuf> {
        sys::foreground_pgrp(&self.master).and_then(sys::process_cwd).or_else(|| sys::process_cwd(self.pid))
    }

    pub fn hangup(&mut self) {
        sys::kill_group(self.pid, libc::SIGHUP);
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        if !self.exited {
            self.hangup();
        }
        if let Some(c) = self.child.as_mut() {
            let _ = c.try_wait();
        }
    }
}

/// Whether the locale in our environment exists on this machine. A missing
/// one (say `ja_JP.UTF-8` sent by a Mac over SSH) makes shells fall back to
/// ASCII, which breaks line editing with any non-ASCII prompt.
fn locale_usable() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        let name = ["LC_ALL", "LC_CTYPE", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty());
        let Some(name) = name else { return false };
        let norm = |s: &str| s.trim().to_lowercase().replace("utf-8", "utf8");
        let want = norm(&name);
        if matches!(want.as_str(), "c" | "posix" | "c.utf8") {
            return true;
        }
        let Ok(out) = Command::new("locale").arg("-a").stderr(Stdio::null()).output() else { return true };
        if !out.status.success() {
            return true;
        }
        let found = String::from_utf8_lossy(&out.stdout).lines().any(|l| norm(l) == want);
        if !found {
            eprintln!("locale {name} is not installed here; panes use C.UTF-8");
        }
        found
    })
}
