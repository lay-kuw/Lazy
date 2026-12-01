//! End-to-end tests: real session servers with real PTYs, driven over the
//! same socket protocol the client uses.

#[allow(dead_code)]
#[path = "../src/ipc.rs"]
mod ipc;

use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ipc::{AttachInfo, ClientMsg, Request, Response, ServerMsg};

/// A private lazy world: its own sockets, config and logs.
struct World {
    root: PathBuf,
}

impl World {
    fn new(tag: &str) -> World {
        // Short path: socket paths are limited to ~100 bytes.
        let root = PathBuf::from(format!("/tmp/lzt-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("run")).unwrap();
        std::fs::write(root.join("config.toml"), "[general]\nshell = \"/bin/sh\"\n").unwrap();
        World { root }
    }

    fn lazy(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_lazy"));
        c.args(args)
            .env("LAZY_RUNTIME_DIR", self.root.join("run"))
            .env("LAZY_CONFIG", self.root.join("config.toml"))
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env("SHELL", "/bin/sh")
            .env_remove("LAZY")
            .env_remove("LAZY_SESSION");
        c
    }

    fn run(&self, args: &[&str]) -> Output {
        self.lazy(args).output().unwrap()
    }

    fn sock(&self, name: &str) -> PathBuf {
        self.root.join("run").join(format!("{name}.sock"))
    }

    fn info(&self, name: &str) -> Option<ipc::SessionInfo> {
        let mut s = UnixStream::connect(self.sock(name)).ok()?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        ipc::send(&mut s, &Request::Info).ok()?;
        match ipc::recv::<Response>(&mut s) {
            Ok(Response::Info(i)) => Some(i),
            _ => None,
        }
    }

    /// Poll until `ok` holds for the session's info.
    fn wait_info(&self, name: &str, secs: u64, ok: impl Fn(&ipc::SessionInfo) -> bool) -> Option<ipc::SessionInfo> {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            let i = self.info(name);
            if i.as_ref().is_some_and(&ok) || Instant::now() > end {
                return i;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn alive(&self, name: &str) -> bool {
        let Ok(mut s) = UnixStream::connect(self.sock(name)) else { return false };
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        ipc::send(&mut s, &Request::Info).is_ok() && matches!(ipc::recv::<Response>(&mut s), Ok(Response::Info(_)))
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = self.run(&["kill", "--all"]);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// An attached client: what the server sends arrives on `rx`.
struct Client {
    stream: UnixStream,
    rx: Receiver<ServerMsg>,
    seen: Vec<u8>,
}

impl Client {
    fn attach(w: &World, name: &str) -> Client {
        let mut stream = UnixStream::connect(w.sock(name)).expect("connect");
        ipc::send(
            &mut stream,
            &Request::Attach(AttachInfo {
                version: ipc::PROTOCOL_VERSION,
                cols: 80,
                rows: 24,
                truecolor: false,
                ssh: false,
            }),
        )
        .unwrap();
        let mut reader = stream.try_clone().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(m) = ipc::recv::<ServerMsg>(&mut reader) {
                if tx.send(m).is_err() {
                    break;
                }
            }
        });
        Client { stream, rx, seen: Vec::new() }
    }

    fn key(&mut self, code: KeyCode, mods: KeyModifiers) {
        ipc::send(&mut self.stream, &ClientMsg::Event(Event::Key(KeyEvent::new(code, mods)))).unwrap();
    }

    fn type_str(&mut self, s: &str) {
        for c in s.chars() {
            let code = if c == '\r' { KeyCode::Enter } else { KeyCode::Char(c) };
            self.key(code, KeyModifiers::NONE);
        }
    }

    fn prefix(&mut self, c: char) {
        self.key(KeyCode::Char('a'), KeyModifiers::CONTROL);
        self.key(KeyCode::Char(c), KeyModifiers::NONE);
    }

    /// Wait for a non-output message (Detached, Exited, ...), collecting output.
    fn wait_msg(&mut self, secs: u64) -> Option<ServerMsg> {
        let end = Instant::now() + Duration::from_secs(secs);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match self.rx.recv_timeout(left) {
                Ok(ServerMsg::Output(b)) => self.seen.extend(b),
                Ok(m) => return Some(m),
                Err(_) => return None,
            }
        }
        None
    }

    /// Wait until `text` has been drawn.
    fn wait_text(&mut self, text: &str, secs: u64) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            if String::from_utf8_lossy(&self.seen).contains(text) {
                return true;
            }
            let Some(left) = end.checked_duration_since(Instant::now()) else { return false };
            match self.rx.recv_timeout(left) {
                Ok(ServerMsg::Output(b)) => self.seen.extend(b),
                Ok(_) | Err(_) => return false,
            }
        }
    }
}

#[test]
fn detach_and_reattach_keeps_the_shell() {
    let w = World::new("reattach");
    assert!(w.run(&["new", "keep", "-d"]).status.success());
    assert!(w.alive("keep"));

    let mut a = Client::attach(&w, "keep");
    a.type_str("echo hello-$((40+2))\r");
    assert!(a.wait_text("hello-42", 10), "shell output never showed up");
    a.prefix('d');
    assert!(matches!(a.wait_msg(5), Some(ServerMsg::Detached)));

    // The session (and what was on screen) is still there.
    assert!(w.alive("keep"));
    let mut b = Client::attach(&w, "keep");
    assert!(b.wait_text("hello-42", 10), "reattach didn't redraw the screen");
}

#[test]
fn only_the_opener_answers_a_confirmation() {
    let w = World::new("confirm");
    assert!(w.run(&["new", "both", "-d"]).status.success());
    let mut a = Client::attach(&w, "both");
    let mut b = Client::attach(&w, "both");
    assert!(a.wait_text("$", 10));

    // A asks to end the session; B presses Enter and y — neither may count.
    a.prefix('q');
    assert!(a.wait_text("Are you sure", 5));
    b.key(KeyCode::Enter, KeyModifiers::NONE);
    b.type_str("y");
    std::thread::sleep(Duration::from_millis(500));
    assert!(w.alive("both"), "another client's keys ended the session");

    // A confirms: everyone is told the session ended.
    a.type_str("y");
    assert!(matches!(a.wait_msg(5), Some(ServerMsg::Exited)));
    assert!(matches!(b.wait_msg(5), Some(ServerMsg::Exited)));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!w.alive("both"));
}

#[test]
fn same_name_started_twice_gives_one_session() {
    let w = World::new("race");
    let mut kids: Vec<_> = (0..2).map(|_| w.lazy(&["new", "race", "-d"]).spawn().unwrap()).collect();
    let ok = kids.iter_mut().map(|k| k.wait().unwrap().success()).filter(|s| *s).count();
    assert_eq!(ok, 1, "exactly one start should win");
    assert!(w.alive("race"));

    // And the winner keeps working after the loser gave up.
    let mut c = Client::attach(&w, "race");
    c.type_str("echo still-$((1+1))\r");
    assert!(c.wait_text("still-2", 10));
}

#[test]
fn closing_a_tab_after_another_one_went_away_closes_the_right_tab() {
    let w = World::new("tabs");
    assert!(w.run(&["new", "t", "-d"]).status.success());
    let mut a = Client::attach(&w, "t");
    assert!(a.wait_text("$", 10));

    // Tab A goes away by itself in a moment; B has two panes; C has one.
    a.type_str("sleep 3; exit\r");
    a.prefix('t');
    a.prefix('|');
    a.prefix('t');
    assert!(w.wait_info("t", 5, |i| i.tabs == 3 && i.panes == 4).is_some_and(|i| i.tabs == 3));

    // Ask to close B, then let A disappear while the question is open.
    a.prefix('p');
    a.prefix('w');
    assert!(a.wait_text("Close tab", 5));
    let i = w.wait_info("t", 10, |i| i.tabs == 2).unwrap();
    assert_eq!((i.tabs, i.panes), (2, 3));

    // Confirming closes B (two panes), leaving C (one pane).
    a.type_str("y");
    let i = w.wait_info("t", 5, |i| i.tabs == 1).unwrap();
    assert_eq!((i.tabs, i.panes), (1, 1), "the wrong tab was closed");
}

#[test]
fn renaming_to_a_name_too_long_for_a_socket_is_refused() {
    // A long runtime directory leaves little room for the name.
    let w = World::new("rename-with-a-rather-long-runtime-directory-for-this");
    assert!(w.run(&["new", "s", "-d"]).status.success());
    // A fine name (30 characters), but its socket path would pass ~100 bytes.
    let long = "n".repeat(30);
    assert!(w.sock(&long).as_os_str().len() >= 100);
    assert!(!w.run(&["new", &long, "-d"]).status.success(), "the CLI should refuse it too");

    let mut a = Client::attach(&w, "s");
    assert!(a.wait_text("$", 10));
    a.prefix('$');
    a.key(KeyCode::Backspace, KeyModifiers::NONE);
    a.type_str(&long);
    a.key(KeyCode::Enter, KeyModifiers::NONE);
    std::thread::sleep(Duration::from_millis(800));

    // Still reachable under its old name; nothing moved.
    assert!(w.alive("s"), "the session lost its socket");
    assert!(!w.sock(&long).exists());
    let out = String::from_utf8_lossy(&w.run(&["ls"]).stdout).to_string();
    assert!(out.contains('s'), "{out}");
}
