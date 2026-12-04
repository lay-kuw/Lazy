//! The attaching client: puts the terminal in raw mode, forwards input
//! events to the session server and paints whatever the server sends back.

use std::io::{self, Write};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste, EnableFocusChange,
    EnableMouseCapture,
};
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{execute, terminal};

use crate::config::Config;
use crate::ipc::{self, AttachInfo, ClientMsg, Request, ServerMsg};
use crate::paths;

/// Raw mode + alternate screen for as long as it lives.
pub struct TermGuard {
    mouse: bool,
}

impl TermGuard {
    pub fn enter(mouse: bool) -> Result<TermGuard, String> {
        terminal::enable_raw_mode().map_err(|e| format!("cannot set up the terminal: {e}"))?;
        let mut out = io::stdout();
        let _ = execute!(out, EnterAlternateScreen, EnableBracketedPaste, EnableFocusChange);
        if mouse {
            let _ = execute!(out, EnableMouseCapture);
        }
        // No auto-wrap: we place every cell ourselves.
        let _ = out.write_all(b"\x1b[?7l\x1b[?25l");
        let _ = out.flush();
        install_panic_hook();
        Ok(TermGuard { mouse })
    }
}

pub fn restore_terminal(mouse: bool) {
    let mut out = io::stdout();
    let _ = out.write_all(b"\x1b[0m\x1b[0 q\x1b[?7h\x1b[?25h");
    if mouse {
        let _ = execute!(out, DisableMouseCapture);
    }
    let _ = execute!(out, DisableBracketedPaste, DisableFocusChange, LeaveAlternateScreen);
    let _ = out.flush();
    let _ = terminal::disable_raw_mode();
}

impl Drop for TermGuard {
    fn drop(&mut self) {
        restore_terminal(self.mouse);
    }
}

fn install_panic_hook() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_terminal(true);
            prev(info);
        }));
    });
}

enum Outcome {
    Detached(String),
    Exited(String),
    Switch(String),
    Lost,
}

type Target = Arc<Mutex<Option<UnixStream>>>;

/// Attach to `name` and print the goodbye line afterwards (CLI use).
pub fn attach_loop(name: &str) -> Result<ExitCode, String> {
    let end = attach(name)?;
    println!("{}", end.message);
    Ok(ExitCode::SUCCESS)
}

/// How an attach ended.
pub struct Ending {
    pub message: String,
    /// The session itself ended (its last shell exited), not just detached.
    pub session_over: bool,
}

/// Attach to `name`, following session switches, until detached or ended.
pub fn attach(name: &str) -> Result<Ending, String> {
    let cfg = Config::load_or_default();
    let truecolor = cfg.truecolor();
    let ssh = std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some();
    let guard = TermGuard::enter(cfg.general.mouse)?;

    // Sets up the signal handler that `sys::wake_input` relies on.
    let _ = crossterm::event::poll(Duration::ZERO);
    let target: Target = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let input = {
        let (target, stop) = (target.clone(), stop.clone());
        std::thread::Builder::new()
            .name("input".into())
            .spawn(move || input_loop(target, stop))
            .map_err(|e| e.to_string())?
    };

    let mut name = name.to_string();
    let result = loop {
        match attach_once(&name, &target, truecolor, ssh) {
            Ok(Outcome::Switch(next)) => name = next,
            Ok(Outcome::Detached(name)) => {
                break Ok(Ending {
                    message: format!("✿ detached from '{name}' — come back with: lazy {name}"),
                    session_over: false,
                });
            }
            Ok(Outcome::Exited(name)) => {
                break Ok(Ending { message: format!("✿ session '{name}' ended. See you! ✿"), session_over: true });
            }
            Ok(Outcome::Lost) => break Err(format!("lost the connection to session '{name}'")),
            Err(e) => break Err(e),
        }
    };
    // Stop reading the keyboard so a menu can take over again.
    stop.store(true, Ordering::Relaxed);
    crate::sys::wake_input();
    let _ = input.join();
    drop(guard);
    result
}

fn input_loop(target: Target, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        match crossterm::event::poll(Duration::from_secs(1)) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(_) => return,
        }
        let ev = match crossterm::event::read() {
            Ok(ev) => ev,
            Err(_) => return,
        };
        let mut t = target.lock().unwrap();
        if let Some(s) = t.as_mut() {
            if ipc::send(s, &ClientMsg::Event(ev)).is_err() {
                *t = None;
            }
        }
    }
}

fn attach_once(name: &str, target: &Target, truecolor: bool, ssh: bool) -> Result<Outcome, String> {
    let sock = paths::socket_path(name).map_err(|e| e.to_string())?;
    let mut s = UnixStream::connect(&sock).map_err(|_| format!("no session named '{name}' (see 'lazy ls')"))?;
    let (cols, rows) = crate::sys::term_size();
    ipc::send(&mut s, &Request::Attach(AttachInfo { version: ipc::PROTOCOL_VERSION, cols, rows, truecolor, ssh }))
        .map_err(|e| format!("cannot talk to session '{name}': {e}"))?;
    let mut reader = s.try_clone().map_err(|e| e.to_string())?;
    *target.lock().unwrap() = Some(s);

    let mut out = io::stdout().lock();
    let _ = out.write_all(b"\x1b[0m\x1b[H\x1b[2J");
    // The session may have been renamed since; older servers don't say.
    let current = |now: String| if now.is_empty() { name.to_string() } else { now };
    let outcome = loop {
        match ipc::recv::<ServerMsg>(&mut reader) {
            Ok(ServerMsg::Output(bytes)) => {
                if out.write_all(&bytes).and_then(|_| out.flush()).is_err() {
                    break Outcome::Lost;
                }
            }
            Ok(ServerMsg::Detached(now)) => break Outcome::Detached(current(now)),
            Ok(ServerMsg::Exited(now)) => break Outcome::Exited(current(now)),
            Ok(ServerMsg::Switch(n)) => break Outcome::Switch(n),
            Ok(ServerMsg::Error(e)) => {
                *target.lock().unwrap() = None;
                return Err(e);
            }
            Err(_) => {
                // The server closes the socket when it exits.
                break if crate::session::exists(name) { Outcome::Lost } else { Outcome::Exited(name.to_string()) };
            }
        }
    };
    *target.lock().unwrap() = None;
    Ok(outcome)
}
