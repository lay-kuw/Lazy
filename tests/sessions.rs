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

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::term::{Config, Term, test::TermSize};
use alacritty_terminal::vte::ansi::Processor;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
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
    /// What the terminal shows; bigger than any size used here.
    term: Term<VoidListener>,
    parser: Processor,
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
        let term = Term::new(Config::default(), &TermSize::new(200, 60), VoidListener);
        Client { stream, rx, seen: Vec::new(), term, parser: Processor::new() }
    }

    fn output(&mut self, b: Vec<u8>) {
        self.parser.advance(&mut self.term, &b);
        self.seen.extend(b);
    }

    fn screen(&self) -> String {
        let mut text = String::new();
        for c in self.term.grid().display_iter() {
            if c.point.column.0 == 0 {
                text.push('\n');
            }
            text.push(c.c);
        }
        text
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

    fn mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) {
        let m = MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE };
        ipc::send(&mut self.stream, &ClientMsg::Event(Event::Mouse(m))).unwrap();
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
                Ok(ServerMsg::Output(b)) => self.output(b),
                Ok(m) => return Some(m),
                Err(_) => return None,
            }
        }
        None
    }

    /// Wait until `text` is on the screen, or (escape sequences) was sent.
    fn wait_text(&mut self, text: &str, secs: u64) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            if self.screen().contains(text) || String::from_utf8_lossy(&self.seen).contains(text) {
                return true;
            }
            let Some(left) = end.checked_duration_since(Instant::now()) else { return false };
            match self.rx.recv_timeout(left) {
                Ok(ServerMsg::Output(b)) => self.output(b),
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
    assert!(matches!(a.wait_msg(5), Some(ServerMsg::Detached(_))));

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
    assert!(matches!(a.wait_msg(5), Some(ServerMsg::Exited(_))));
    assert!(matches!(b.wait_msg(5), Some(ServerMsg::Exited(_))));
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

#[test]
fn closing_the_last_pane_ends_the_session_cleanly() {
    let w = World::new("last");
    for (name, by_key) in [("key", true), ("exit", false)] {
        assert!(w.run(&["new", name, "-d"]).status.success());
        let mut a = Client::attach(&w, name);
        assert!(a.wait_text("$", 10));
        // Typed at human speed, so the server has a frame due right after.
        std::thread::sleep(Duration::from_millis(300));
        if by_key {
            a.key(KeyCode::Char('a'), KeyModifiers::CONTROL);
            std::thread::sleep(Duration::from_millis(100));
            a.key(KeyCode::Char('x'), KeyModifiers::NONE);
        } else {
            a.type_str("exit\r");
        }
        let m = a.wait_msg(5);
        assert!(matches!(m, Some(ServerMsg::Exited(_))), "{name}: {m:?}");
        std::thread::sleep(Duration::from_millis(300));
        assert!(!w.sock(name).exists(), "{name}: the socket was left behind");
    }
}

#[test]
fn detaching_after_a_rename_tells_the_new_name() {
    let w = World::new("renamed");
    assert!(w.run(&["new", "before", "-d"]).status.success());
    let mut a = Client::attach(&w, "before");
    assert!(a.wait_text("$", 10));
    assert!(w.run(&["rename", "before", "after"]).status.success());
    a.prefix('d');
    let m = a.wait_msg(5);
    assert!(matches!(&m, Some(ServerMsg::Detached(n)) if n == "after"), "{m:?}");
}

#[test]
fn slow_terminals_still_hear_the_goodbye() {
    let w = World::new("slow");
    for kill in [false, true] {
        assert!(w.run(&["new", "s", "-d"]).status.success());
        // Attached, but not reading anything.
        let mut slow = UnixStream::connect(w.sock("s")).unwrap();
        let info = AttachInfo { version: ipc::PROTOCOL_VERSION, cols: 200, rows: 60, truecolor: true, ssh: true };
        ipc::send(&mut slow, &Request::Attach(info)).unwrap();
        let mut key = |code, mods| {
            ipc::send(&mut slow, &ClientMsg::Event(Event::Key(KeyEvent::new(code, mods)))).unwrap();
        };
        let cmd = "i=0; while :; do i=$((i+1)); echo $i-$i-$i-$i-$i-$i-$i-$i-$i-$i-$i-$i-$i-$i-$i-$i; done\r";
        for c in cmd.chars() {
            key(if c == '\r' { KeyCode::Enter } else { KeyCode::Char(c) }, KeyModifiers::NONE);
        }
        std::thread::sleep(Duration::from_secs(6));
        if kill {
            assert!(w.run(&["kill", "s"]).status.success());
        } else {
            key(KeyCode::Char('a'), KeyModifiers::CONTROL);
            key(KeyCode::Char('d'), KeyModifiers::NONE);
        }
        std::thread::sleep(Duration::from_millis(500));

        // Only what was already on its way comes before the goodbye.
        slow.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut frames = 0;
        let last = loop {
            match ipc::recv::<ServerMsg>(&mut slow) {
                Ok(ServerMsg::Output(_)) => frames += 1,
                other => break other,
            }
        };
        match last {
            Ok(ServerMsg::Exited(_)) if kill => {}
            Ok(ServerMsg::Detached(_)) if !kill => {}
            other => panic!("kill={kill}: {other:?} after {frames} frames"),
        }
        assert!(frames < 400, "{frames} old frames came first");
        let _ = w.run(&["kill", "s"]);
    }
}

#[test]
fn one_terminal_cannot_finish_anothers_drag() {
    let w = World::new("drag");
    assert!(w.run(&["new", "m", "-d"]).status.success());
    let mut a = Client::attach(&w, "m");
    let mut b = Client::attach(&w, "m");
    // Clear first: logins may greet with a few lines.
    a.type_str("clear; echo some-text-to-select\r");
    assert!(a.wait_text("some-text-to-select", 10));
    std::thread::sleep(Duration::from_millis(300));

    let left = MouseButton::Left;
    a.mouse(MouseEventKind::Down(left), 2, 1);
    a.mouse(MouseEventKind::Drag(left), 15, 1);
    std::thread::sleep(Duration::from_millis(200));
    b.mouse(MouseEventKind::Up(left), 15, 1);
    assert!(!b.wait_text("\x1b]52;c;", 1), "B copied what A was selecting");
    a.mouse(MouseEventKind::Up(left), 15, 1);
    assert!(a.wait_text("\x1b]52;c;", 5), "A's selection was lost");
}

#[test]
fn a_refused_reload_is_reported() {
    let w = World::new("reload");
    assert!(w.run(&["new", "r", "-d"]).status.success());
    let reload = || {
        let mut s = UnixStream::connect(w.sock("r")).unwrap();
        ipc::send(&mut s, &Request::Reload).unwrap();
        ipc::recv::<Response>(&mut s).unwrap()
    };
    assert!(matches!(reload(), Response::Ok));
    std::fs::write(w.root.join("config.toml"), "[theme]\nname = \"nope\"\n").unwrap();
    assert!(matches!(reload(), Response::Error(_)));
    assert!(w.alive("r"));
}

#[test]
fn typing_never_hides_output() {
    let w = World::new("echo");
    assert!(w.run(&["new", "s", "-d"]).status.success());
    let mut c = Client::attach(&w, "s");
    c.type_str("stty -echo; echo rea''dy; while read x; do echo \"<$x>\"; done\r");
    assert!(c.wait_text("ready", 10));
    // A silent key right around the time the answer comes out.
    for i in 100..180u64 {
        c.seen.clear();
        c.type_str(&format!("{i}\r"));
        std::thread::sleep(Duration::from_micros((i % 20) * 100));
        c.key(KeyCode::Char(' '), KeyModifiers::NONE);
        // Only the digits that changed are drawn again; the cursor moves anyway.
        let end = Instant::now() + Duration::from_secs(3);
        let mut drawn = false;
        while !drawn && Instant::now() < end {
            if let Ok(ServerMsg::Output(_)) = c.rx.recv_timeout(Duration::from_secs(3)) {
                drawn = true;
            }
        }
        assert!(drawn, "answer {i} was never drawn");
        while c.rx.recv_timeout(Duration::from_millis(15)).is_ok() {}
    }
}

#[test]
fn an_unfinished_synchronized_update_still_shows() {
    let w = World::new("sync");
    assert!(w.run(&["new", "s", "-d"]).status.success());
    let mut c = Client::attach(&w, "s");
    c.type_str("printf '\\033[?2026hst''uck'\r");
    assert!(c.wait_text("stuck", 10));
}

#[test]
fn programs_learn_the_final_size() {
    let w = World::new("size");
    assert!(w.run(&["new", "s", "-d"]).status.success());
    let mut c = Client::attach(&w, "s");
    for cols in (60..=100).rev() {
        ipc::send(&mut c.stream, &ClientMsg::Event(Event::Resize(cols, 30))).unwrap();
    }
    // 60x30 without the frame and the status bar.
    c.type_str("stty size | tr ' ' x\r");
    assert!(c.wait_text("27x58", 10), "{}", c.screen());
}
