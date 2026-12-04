//! The session server: owns the panes, survives detaching and lost SSH
//! connections, and renders a composed screen for every attached client.

mod draw;
mod input;
mod outbox;
pub mod pane;

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::Scroll;

use crate::cli::ServerArgs;
use crate::config::{Config, Resolved};
use crate::ipc::{self, AttachInfo, ClientMsg, Request, Response, ServerMsg, SessionInfo};
use crate::keys::Action;
use crate::layout::{Axis, Dir, LayoutDef, LeafSpec, Node, PaneId, neighbour};
use crate::render::{Frame, Rect, Writer};
use crate::{paths, session, sys};

use outbox::Outbox;
use pane::{Pane, Spawn};

pub type ClientId = u32;

pub enum Ev {
    Pty(PaneId, Vec<u8>),
    PtyClosed(PaneId),
    Control(Request, UnixStream),
    Attach(ClientId, AttachInfo, UnixStream),
    Client(ClientId, ClientMsg),
    ClientGone(ClientId),
    /// A session asked for in the "new session" prompt has started, or not.
    Created(ClientId, Prompt, Result<(), String>),
}

struct Client {
    id: ClientId,
    out: Arc<Outbox>,
    cols: u16,
    rows: u16,
    ssh: bool,
    /// Mouse state is per terminal: one must not finish another's drag.
    drag: Option<Drag>,
    last_click: Option<Click>,
}

/// The last click of a terminal, to notice double and triple clicks.
#[derive(Clone, Copy)]
struct Click {
    at: Instant,
    pane: PaneId,
    pos: (u16, u16),
    count: u8,
}

pub struct Tab {
    /// Stays the same while tabs come and go around it.
    pub id: u64,
    pub name: String,
    pub custom_name: bool,
    pub root: Node,
    pub active: PaneId,
    pub zoomed: bool,
    /// Most recently focused first.
    pub recent: Vec<PaneId>,
    pub activity: bool,
}

impl Tab {
    fn focus(&mut self, id: PaneId) {
        self.active = id;
        self.recent.retain(|p| *p != id);
        self.recent.insert(0, id);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PromptKind {
    RenameTab,
    RenameSession,
    NewSession,
    /// Search the scrollback (`up`: towards older lines).
    Search {
        up: bool,
        /// Opened straight from the shell (Ctrl+/, or / while scrolled back):
        /// cancelling goes back to the shell instead of scroll mode.
        direct: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Prompt {
    pub kind: PromptKind,
    pub title: String,
    pub input: String,
    /// Cursor position in chars.
    pub cursor: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConfirmKind {
    KillSession,
    /// Index of the tab the question was about.
    /// The tab's id, not its position: tabs may close while asking.
    CloseTab(u64),
    ClosePane(PaneId),
}

#[derive(Clone, Debug)]
pub struct Confirm {
    pub kind: ConfirmKind,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct Picker {
    pub sessions: Vec<SessionInfo>,
    /// 0 = "new session", 1.. = sessions
    pub selected: usize,
}

#[derive(Clone, Debug)]
pub enum Mode {
    Normal,
    /// Waiting for the key after the prefix; `sel` is the highlighted popup entry.
    Prefix {
        sel: usize,
    },
    /// Choosing a pane to focus (arrow keys + Enter).
    PickPane {
        sel: PaneId,
    },
    /// Choosing a tab to switch to (arrow keys + Enter).
    PickTab {
        sel: usize,
    },
    Resize,
    Scroll,
    Prompt(Prompt),
    Confirm(Confirm),
    Picker(Picker),
    Help {
        scroll: u16,
    },
}

/// Mouse drag in progress.
#[derive(Clone, Debug)]
enum Drag {
    Select(PaneId),
    Divider(crate::layout::Divider),
}

/// Things the status bar shows that cost a little to look up; refreshed
/// once a second and when focus moves.
#[derive(Default, Clone, PartialEq)]
pub struct Stats {
    pub load: Option<f64>,
    pub mem: Option<u8>,
    pub battery: Option<(u8, bool)>,
    pub cwd: Option<PathBuf>,
    pub git: Option<String>,
}

pub struct Server {
    name: String,
    /// Last tab id handed out.
    next_tab: u64,
    cfg: Config,
    res: Resolved,
    cwd: PathBuf,
    sock: PathBuf,
    /// Our claim on the session name (see `paths::lock_path`).
    lock: fs::File,
    tx: SyncSender<Ev>,

    panes: HashMap<PaneId, Pane>,
    next_pane: PaneId,
    tabs: Vec<Tab>,
    active_tab: usize,
    last_tab: usize,

    clients: Vec<Client>,
    cols: u16,
    rows: u16,

    mode: Mode,
    /// Client that opened the current popup (for "switch session").
    mode_client: Option<ClientId>,
    /// The client whose terminal size the session uses: whoever typed last.
    pub owner: Option<ClientId>,
    toast: Option<(String, Instant)>,
    /// Clickable regions of the status bar: (x0, x1, tab index or MENU_HIT).
    tab_hits: Vec<(u16, u16, usize)>,

    created: u64,
    last_attached: u64,
    host: String,
    user: String,
    zombies: Vec<Child>,
    dirty: bool,
    /// Panes still have to take their new sizes (see `relayout_soon`).
    resize_pending: bool,
    quit: bool,
    last_minute: u64,
    pub stats: Stats,
    /// Last scrollback search and its direction (for n / N).
    pub search: Option<(alacritty_terminal::term::search::RegexSearch, alacritty_terminal::index::Direction)>,
    /// Where the last search landed (pane, first and last cell), highlighted.
    pub search_hit: Option<(PaneId, alacritty_terminal::index::Point, alacritty_terminal::index::Point)>,
    /// Clickable parts of the popup drawn in the last frame.
    pub popup_hits: std::cell::RefCell<Vec<(Rect, PopupHit)>>,
}

/// Something clickable inside a popup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PopupHit {
    Yes,
    No,
    Item(usize),
}

static NEXT_CLIENT: AtomicU32 = AtomicU32::new(1);

/// Status bar region that opens the menu when clicked.
pub const MENU_HIT: usize = usize::MAX;

pub fn run(args: ServerArgs) {
    let _ = fs::create_dir_all(paths::state_dir());
    let log = fs::OpenOptions::new().create(true).append(true).open(paths::log_file(&args.name)).ok();
    sys::daemonize_stdio(log.as_ref());
    sys::ignore_signal(libc::SIGHUP);
    sys::ignore_signal(libc::SIGPIPE);
    eprintln!("[{}] lazy {} server '{}' starting", sys::strftime(sys::now(), "%F %T"), crate::VERSION, args.name);

    if let Err(e) = serve(args) {
        eprintln!("server error: {e}");
        std::process::exit(1);
    }
}

fn serve(args: ServerArgs) -> Result<(), String> {
    let sock = paths::socket_path(&args.name).map_err(|e| e.to_string())?;
    // Claim the name first: only one server can hold this lock, so a second
    // `lazy new` racing us can't remove our socket.
    let lock_path = paths::lock_path(&args.name).map_err(|e| e.to_string())?;
    let lock = sys::try_lock(&lock_path).map_err(|_| format!("session '{}' is already running", args.name))?;
    if UnixStream::connect(&sock).is_ok() {
        return Err(format!("session '{}' is already running", args.name));
    }
    let _ = fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).map_err(|e| format!("bind {}: {e}", sock.display()))?;
    let _ = fs::set_permissions(&sock, fs::Permissions::from_mode(0o600));

    let (tx, rx) = mpsc::sync_channel::<Ev>(EVENT_QUEUE);
    {
        let tx = tx.clone();
        std::thread::Builder::new()
            .name("accept".into())
            .spawn(move || accept_loop(listener, tx))
            .map_err(|e| e.to_string())?;
    }

    let cfg = Config::load().unwrap_or_else(|e| {
        eprintln!("config error, using defaults:\n{e}");
        Config::default()
    });
    let res = cfg.resolved();
    let mut srv = Server {
        name: args.name.clone(),
        res,
        cwd: args.cwd.clone(),
        sock,
        lock,
        tx,
        panes: HashMap::new(),
        next_pane: 1,
        tabs: Vec::new(),
        next_tab: 0,
        active_tab: 0,
        last_tab: 0,
        clients: Vec::new(),
        cols: args.cols.max(10),
        rows: args.rows.max(4),
        mode: Mode::Normal,
        mode_client: None,
        owner: None,
        toast: None,
        tab_hits: Vec::new(),
        created: sys::now(),
        last_attached: 0,
        host: sys::hostname(),
        user: sys::username(),
        zombies: Vec::new(),
        dirty: true,
        resize_pending: false,
        quit: false,
        last_minute: 0,
        stats: Stats::default(),
        search: None,
        search_hit: None,
        popup_hits: std::cell::RefCell::new(Vec::new()),
        cfg,
    };

    let layout = srv.cfg.find_layout(&args.layout).unwrap_or_else(|| crate::layout::builtin("single").unwrap());
    srv.new_tab_with_layout(&layout, None)?;

    srv.main_loop(rx);

    srv.shutdown();
    Ok(())
}

fn accept_loop(listener: UnixListener, tx: SyncSender<Ev>) {
    let me = sys::uid();
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        // Only our own user may talk to this session.
        if sys::peer_uid(&stream) != Some(me) {
            continue;
        }
        let tx = tx.clone();
        let _ = std::thread::Builder::new().name("conn".into()).spawn(move || connection(stream, tx));
    }
}

fn connection(mut s: UnixStream, tx: SyncSender<Ev>) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(req) = ipc::recv::<Request>(&mut s) else { return };
    match req {
        Request::Attach(info) => {
            let _ = s.set_read_timeout(None);
            let id = NEXT_CLIENT.fetch_add(1, Ordering::Relaxed);
            let Ok(w) = s.try_clone() else { return };
            if tx.send(Ev::Attach(id, info, w)).is_err() {
                return;
            }
            loop {
                match ipc::recv::<ClientMsg>(&mut s) {
                    Ok(m) => {
                        if tx.send(Ev::Client(id, m)).is_err() {
                            return;
                        }
                    }
                    Err(_) => {
                        let _ = tx.send(Ev::ClientGone(id));
                        return;
                    }
                }
            }
        }
        other => {
            let _ = tx.send(Ev::Control(other, s));
        }
    }
}

const FRAME_INTERVAL: Duration = Duration::from_millis(8);

/// Kept short: keys wait in line behind the output of busy programs.
const EVENT_QUEUE: usize = 128;

/// How long to sleep when only an event can bring something to do.
const IDLE: Duration = Duration::from_secs(3600);

impl Server {
    fn main_loop(&mut self, rx: Receiver<Ev>) {
        let mut last_render = Instant::now() - FRAME_INTERVAL;
        let mut next_tick = Instant::now() + Duration::from_secs(1);
        while !self.quit {
            let now = Instant::now();
            // Nobody watching: there is nothing to keep up to date.
            let ticking = !self.clients.is_empty() || !self.zombies.is_empty();
            let mut wait = if ticking { next_tick.saturating_duration_since(now) } else { IDLE };
            if let Some(end) = self.panes.values().filter_map(|p| p.sync_deadline()).min() {
                wait = wait.min(end.saturating_duration_since(now));
            }
            if self.dirty {
                wait = wait.min((last_render + FRAME_INTERVAL).saturating_duration_since(now));
            }
            let mut drained = true;
            match rx.recv_timeout(wait) {
                Ok(ev) => {
                    drained = false;
                    self.handle(ev);
                    // Drain whatever else is queued, within a small budget.
                    let start = Instant::now();
                    while !self.quit && start.elapsed() < Duration::from_millis(12) {
                        match rx.try_recv() {
                            Ok(ev) => self.handle(ev),
                            Err(_) => {
                                drained = true;
                                break;
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            // There may be no tab left to update or draw.
            if self.quit {
                break;
            }
            let now = Instant::now();
            // With output still queued, the end of the update may be in there.
            if drained {
                self.end_stuck_syncs(now);
            }
            if ticking && now >= next_tick {
                self.tick();
                next_tick = now + Duration::from_secs(1);
            }
            if self.dirty && now >= last_render + FRAME_INTERVAL {
                self.render();
                last_render = now;
            }
        }
    }

    fn handle(&mut self, ev: Ev) {
        match ev {
            Ev::Pty(id, data) => self.on_pty(id, &data),
            Ev::PtyClosed(id) => self.remove_pane(id),
            Ev::Control(req, stream) => self.on_control(req, stream),
            Ev::Attach(id, info, stream) => self.on_attach(id, info, stream),
            Ev::Client(id, ClientMsg::Event(e)) => input::handle(self, id, e),
            Ev::Created(id, mut prompt, result) => match result {
                Ok(()) => self.dismiss(id, ServerMsg::Switch(prompt.input.trim().to_string())),
                // Back to the prompt, unless something else is open by now.
                Err(e) if matches!(self.mode, Mode::Normal) && self.clients.iter().any(|c| c.id == id) => {
                    prompt.error = Some(e);
                    self.mode = Mode::Prompt(prompt);
                    self.mode_client = Some(id);
                    self.dirty = true;
                }
                Err(e) => self.toast(e),
            },
            Ev::ClientGone(id) => {
                if let Some(i) = self.clients.iter().position(|c| c.id == id) {
                    let c = self.clients.remove(i);
                    c.out.close();
                    // Nobody will finish this selection.
                    if let Some(Drag::Select(pane)) = c.drag {
                        if let Some(p) = self.panes.get_mut(&pane) {
                            p.term.selection = None;
                        }
                    }
                }
                if self.mode_client == Some(id) {
                    self.mode = Mode::Normal;
                    self.mode_client = None;
                }
                // Follow the size of whoever is still here.
                if self.owner == Some(id) || self.owner.is_none() {
                    self.owner = self.clients.last().map(|c| c.id);
                    if let Some(c) = self.clients.last() {
                        let (c, r) = (c.cols, c.rows);
                        self.resize(c, r);
                    }
                }
                self.dirty = true;
            }
        }
    }

    // ───────────────────────────── clients ─────────────────────────────

    fn on_attach(&mut self, id: ClientId, info: AttachInfo, stream: UnixStream) {
        let out = Outbox::start(stream, Writer { truecolor: info.truecolor }, info.ssh);
        if info.version != ipc::PROTOCOL_VERSION {
            out.finish(ServerMsg::Error(format!(
                "this session runs a different lazy version (protocol {} vs {}); end it with 'lazy kill {}'",
                ipc::PROTOCOL_VERSION,
                info.version,
                self.name
            )));
            return;
        }
        self.clients.push(Client {
            id,
            out,
            cols: info.cols.max(10),
            rows: info.rows.max(4),
            ssh: info.ssh,
            drag: None,
            last_click: None,
        });
        self.last_attached = sys::now();
        self.owner = Some(id);
        self.resize(info.cols, info.rows);
        // Nothing was kept up to date while nobody was attached.
        self.tick();
        self.dirty = true;
    }

    fn client_mut(&mut self, id: ClientId) -> Option<&mut Client> {
        self.clients.iter_mut().find(|c| c.id == id)
    }

    /// Send a client off (detach, switch, ...).
    fn dismiss(&self, id: ClientId, msg: ServerMsg) {
        if let Some(c) = self.clients.iter().find(|c| c.id == id) {
            c.out.finish(msg);
        }
    }

    /// Whether the client using the session came over SSH.
    pub fn owner_ssh(&self) -> bool {
        self.clients.iter().find(|c| Some(c.id) == self.owner).or(self.clients.last()).is_some_and(|c| c.ssh)
    }

    /// Put text on the clipboard of one terminal (the one that copied), via
    /// OSC 52. `None`: the terminal in use.
    pub fn copy_to_clipboard(&mut self, text: &str, client: Option<ClientId>) {
        let seq = format!("\x1b]52;c;{}\x07", base64(text.as_bytes()));
        let target = client.or(self.owner);
        for c in &self.clients {
            if target.is_none() || Some(c.id) == target {
                c.out.clipboard(seq.clone().into_bytes());
            }
        }
    }

    fn render(&mut self) {
        if self.resize_pending {
            self.relayout();
        }
        self.dirty = false;
        if self.clients.is_empty() {
            return;
        }
        let frame = Arc::new(self.compose());
        for c in &self.clients {
            let target = if c.cols == frame.w && c.rows == frame.h {
                frame.clone()
            } else {
                let mut f = Frame::new(c.cols, c.rows);
                f.blit(&frame);
                // Space this terminal has but the session doesn't use.
                let dots = crate::render::Style::fg(self.res.theme.border_inactive);
                for y in 0..c.rows {
                    for x in 0..c.cols {
                        if (x >= frame.w || y >= frame.h) && (x + y) % 2 == 0 {
                            f.put(x, y, '·', dots);
                        }
                    }
                }
                Arc::new(f)
            };
            c.out.frame(target);
        }
    }

    // ───────────────────────────── control ─────────────────────────────

    fn info(&self) -> SessionInfo {
        SessionInfo {
            name: self.name.clone(),
            version: ipc::PROTOCOL_VERSION,
            pid: std::process::id(),
            clients: self.clients.len() as u32,
            created: self.created,
            last_attached: self.last_attached,
            tabs: self.tabs.len() as u32,
            panes: self.panes.len() as u32,
        }
    }

    fn on_control(&mut self, req: Request, mut s: UnixStream) {
        let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
        let resp = match req {
            Request::Info => Response::Info(self.info()),
            Request::Rename(new) => match self.rename_session(&new) {
                Ok(()) => Response::Ok,
                Err(e) => Response::Error(e),
            },
            Request::Kill => {
                let _ = ipc::send(&mut s, &Response::Ok);
                self.quit = true;
                return;
            }
            Request::Reload => match self.reload_config() {
                Ok(()) => Response::Ok,
                Err(e) => Response::Error(e),
            },
            Request::Attach(_) => Response::Error("unexpected attach".into()),
        };
        let _ = ipc::send(&mut s, &resp);
    }

    fn rename_session(&mut self, new: &str) -> Result<(), String> {
        session::validate_name(new)?;
        if new == self.name {
            return Ok(());
        }
        let target = session::socket_of(new)?;
        // Claim the new name with the same lock new sessions use.
        let new_lock_path = paths::lock_path(new).map_err(|e| e.to_string())?;
        let new_lock = sys::try_lock(&new_lock_path).map_err(|_| format!("a session named '{new}' already exists"))?;
        if UnixStream::connect(&target).is_ok() {
            return Err(format!("a session named '{new}' already exists"));
        }
        fs::rename(&self.sock, &target).map_err(|e| format!("rename failed: {e}"))?;
        let _ = fs::rename(paths::log_file(&self.name), paths::log_file(new));
        // The old lock file stays: removing it would let two processes lock
        // two different files for the same name. Dropping it just unlocks.
        self.lock = new_lock;
        self.sock = target;
        self.name = new.to_string();
        self.dirty = true;
        Ok(())
    }

    /// Re-read the config. A broken one is refused and the old one stays.
    fn reload_config(&mut self) -> Result<(), String> {
        let cfg = Config::load().inspect_err(|_| self.toast("config has errors — run 'lazy config check'"))?;
        self.res = cfg.resolved();
        self.cfg = cfg;
        self.toast("config reloaded ✿");
        self.relayout();
        for c in &self.clients {
            c.out.redraw();
        }
        Ok(())
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        self.dirty = true;
    }

    fn tick(&mut self) {
        self.zombies.retain_mut(|c| !matches!(c.try_wait(), Ok(Some(_))));
        if self.clients.is_empty() {
            return;
        }
        let mut changed = false;
        for p in self.panes.values_mut() {
            changed |= p.refresh_process();
        }
        for t in &mut self.tabs {
            if !t.custom_name {
                if let Some(p) = self.panes.get(&t.active) {
                    if t.name != p.process {
                        t.name = p.process.clone();
                        changed = true;
                    }
                }
            }
        }
        let minute = sys::now() / 60;
        if minute != self.last_minute {
            self.last_minute = minute;
            changed = true;
        }
        if let Some((_, at)) = &self.toast {
            if at.elapsed() > Duration::from_secs(3) {
                self.toast = None;
                changed = true;
            }
        }
        changed |= self.refresh_stats();
        if changed {
            self.dirty = true;
        }
    }

    /// Update [`Stats`] for the modules that are switched on. Returns true
    /// when something changed.
    pub fn refresh_stats(&mut self) -> bool {
        let sb = &self.cfg.status_bar;
        let on = |m: &str| sb.show && sb.left.iter().chain(&sb.center).chain(&sb.right).any(|x| x == m);
        let mut st = Stats::default();
        if on("load") {
            st.load = sys::load_average();
        }
        if on("mem") {
            st.mem = sys::memory_used_percent();
        }
        if on("battery") {
            st.battery = sys::battery();
        }
        if on("cwd") || on("git") {
            st.cwd = self.tabs.get(self.active_tab).and_then(|t| self.panes.get(&t.active)).and_then(|p| p.cwd());
            if on("git") {
                st.git = st.cwd.as_deref().and_then(sys::git_branch);
            }
        }
        let changed = st != self.stats;
        self.stats = st;
        changed
    }

    fn shutdown(mut self) {
        for c in &self.clients {
            c.out.finish(ServerMsg::Exited(self.name.clone()));
        }
        for p in self.panes.values_mut() {
            p.hangup();
        }
        // Remove the socket while still holding the lock, then give up the
        // name. The lock file itself stays (see `paths::lock_path`).
        let _ = fs::remove_file(&self.sock);
        drop(self.lock);
        // Let slow terminals hear the goodbye too, within reason.
        let deadline = Instant::now() + Duration::from_secs(2);
        for c in &self.clients {
            c.out.wait_done(deadline);
        }
        eprintln!("[{}] server '{}' exiting", sys::strftime(sys::now(), "%F %T"), self.name);
    }

    // ───────────────────────────── geometry ─────────────────────────────

    pub fn status_row(&self) -> Option<u16> {
        if !self.cfg.status_bar.show || self.rows < 3 {
            return None;
        }
        Some(if self.cfg.status_bar.position == "top" { 0 } else { self.rows - 1 })
    }

    pub fn main_area(&self) -> Rect {
        match self.status_row() {
            Some(0) => Rect::new(0, 1, self.cols, self.rows - 1),
            Some(_) => Rect::new(0, 0, self.cols, self.rows - 1),
            None => Rect::new(0, 0, self.cols, self.rows),
        }
    }

    /// Whether the visible panes of a tab are drawn with frames.
    pub fn framed(&self) -> bool {
        self.cfg.ui.pane_frames
    }

    /// Outer rectangles of the visible panes of a tab.
    pub fn visible_rects(&self, tab: &Tab) -> Vec<(PaneId, Rect)> {
        let area = self.main_area();
        if tab.zoomed {
            return vec![(tab.active, area)];
        }
        let gap = if self.framed() { 0 } else { 1 };
        tab.root.rects(area, gap)
    }

    pub fn inner(&self, r: Rect) -> Rect {
        if self.framed() { r.inner(1) } else { r }
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.cols = cols.max(10);
        self.rows = rows.max(4);
        self.relayout();
    }

    /// Like `resize`, for sizes that may change again right away.
    fn resize_soon(&mut self, cols: u16, rows: u16) {
        self.cols = cols.max(10);
        self.rows = rows.max(4);
        self.relayout_soon();
    }

    /// Resize the panes just before the next frame. Rewrapping a long
    /// history takes a while; a drag should do it once per frame at most.
    fn relayout_soon(&mut self) {
        self.resize_pending = true;
        self.dirty = true;
    }

    pub fn relayout(&mut self) {
        self.resize_pending = false;
        let mut sizes = Vec::new();
        for tab in &self.tabs {
            let area = self.main_area();
            let ui = &self.cfg.ui;
            let framed = ui.pane_frames;
            let gap = if framed { 0 } else { 1 };
            let zoom_rect = if framed { area.inner(1) } else { area };
            for (id, r) in tab.root.rects(area, gap) {
                let r = if tab.zoomed && id == tab.active {
                    zoom_rect
                } else if framed {
                    r.inner(1)
                } else {
                    r
                };
                sizes.push((id, r.w, r.h));
            }
        }
        for (id, w, h) in sizes {
            if let Some(p) = self.panes.get_mut(&id) {
                p.resize(w, h);
            }
        }
        self.dirty = true;
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active_tab]
    }

    pub fn active_pane(&self) -> Option<&Pane> {
        self.panes.get(&self.tab().active)
    }

    pub fn active_pane_mut(&mut self) -> Option<&mut Pane> {
        let id = self.tab().active;
        self.panes.get_mut(&id)
    }

    // ───────────────────────────── panes ─────────────────────────────

    fn on_pty(&mut self, id: PaneId, data: &[u8]) {
        let Some(p) = self.panes.get_mut(&id) else { return };
        let events = p.feed(data);
        self.on_output(id, events);
    }

    /// Show what programs left in a synchronized update they never finished.
    fn end_stuck_syncs(&mut self, now: Instant) {
        let late = |p: &Pane| p.sync_deadline().is_some_and(|end| end <= now);
        let ids: Vec<PaneId> = self.panes.iter().filter(|(_, p)| late(p)).map(|(id, _)| *id).collect();
        for id in ids {
            if let Some(p) = self.panes.get_mut(&id) {
                let events = p.end_sync();
                self.on_output(id, events);
            }
        }
    }

    fn on_output(&mut self, id: PaneId, events: Vec<TermEvent>) {
        self.handle_term_events(id, events);
        let visible = {
            let tab = self.tab();
            if tab.zoomed { tab.active == id } else { tab.root.contains(id) }
        };
        if visible {
            self.dirty = true;
        } else if let Some(t) = self.tabs.iter_mut().find(|t| t.root.contains(id)) {
            if !t.activity {
                t.activity = true;
                self.dirty = true;
            }
        }
    }

    fn handle_term_events(&mut self, id: PaneId, events: Vec<TermEvent>) {
        for e in events {
            match e {
                TermEvent::PtyWrite(s) => {
                    if let Some(p) = self.panes.get(&id) {
                        p.write(s.into_bytes());
                    }
                }
                TermEvent::TextAreaSizeRequest(f) => {
                    if let Some(p) = self.panes.get(&id) {
                        let s = f(p.window_size());
                        p.write(s.into_bytes());
                    }
                }
                TermEvent::Title(t) => {
                    if let Some(p) = self.panes.get_mut(&id) {
                        p.title = t;
                        self.dirty = true;
                    }
                }
                TermEvent::ResetTitle => {
                    if let Some(p) = self.panes.get_mut(&id) {
                        p.title.clear();
                        self.dirty = true;
                    }
                }
                TermEvent::ClipboardStore(_, text) => self.copy_to_clipboard(&text, None),
                TermEvent::Bell => self.clients.iter().for_each(|c| c.out.bell()),
                _ => {}
            }
        }
    }

    fn shell(&self) -> String {
        if self.cfg.general.shell.trim().is_empty() { sys::user_shell() } else { self.cfg.general.shell.clone() }
    }

    fn spawn_pane(&mut self, cwd: PathBuf, cols: u16, rows: u16) -> Result<PaneId, String> {
        let id = self.next_pane;
        self.next_pane += 1;
        let shell = self.shell();
        let pane = Pane::spawn(
            Spawn {
                id,
                shell: &shell,
                cwd: &cwd,
                cols,
                rows,
                scrollback: self.cfg.general.scrollback,
                session: &self.name,
            },
            self.tx.clone(),
        )
        .map_err(|e| format!("cannot start {shell}: {e}"))?;
        self.panes.insert(id, pane);
        Ok(id)
    }

    /// Directory for a new pane: wherever the active pane currently is.
    fn current_cwd(&self) -> PathBuf {
        self.tabs
            .get(self.active_tab)
            .and_then(|t| self.panes.get(&t.active))
            .and_then(|p| p.cwd())
            .unwrap_or_else(|| self.cwd.clone())
    }

    fn new_tab_with_layout(&mut self, layout: &LayoutDef, cwd: Option<PathBuf>) -> Result<(), String> {
        let base = cwd.unwrap_or_else(|| self.cwd.clone());
        let mut specs = Vec::new();
        let mut n = 0;
        let tree = layout.build(&mut |spec: LeafSpec| {
            n += 1;
            specs.push(spec);
            n
        });
        // Allocate real panes in the same order.
        let mut ids = HashMap::new();
        let area = self.main_area();
        for (i, spec) in specs.iter().enumerate() {
            let dir = match &spec.cwd {
                Some(c) => {
                    let p = PathBuf::from(shellexpand(c));
                    if p.is_absolute() { p } else { base.join(p) }
                }
                None => base.clone(),
            };
            let id = self.spawn_pane(dir, area.w, area.h)?;
            ids.insert(i as PaneId + 1, id);
            if let Some(cmd) = &spec.command {
                if let Some(p) = self.panes.get(&id) {
                    p.write(format!("{cmd}\r").into_bytes());
                }
            }
        }
        let root = remap(tree, &ids);
        let first = root.panes()[0];
        let name = self.panes.get(&first).map(|p| p.process.clone()).unwrap_or_else(|| "shell".into());
        self.next_tab += 1;
        let tab = Tab {
            id: self.next_tab,
            name,
            custom_name: false,
            root,
            active: first,
            zoomed: false,
            recent: vec![first],
            activity: false,
        };
        let at = if self.tabs.is_empty() { 0 } else { self.active_tab + 1 };
        self.tabs.insert(at, tab);
        self.switch_tab(at);
        self.relayout();
        Ok(())
    }

    fn split(&mut self, axis: Option<Axis>) {
        let cwd = self.current_cwd();
        let active = self.tab().active;
        let axis = axis.unwrap_or_else(|| {
            let rects = self.visible_rects(self.tab());
            let r = rects.iter().find(|(id, _)| *id == active).map(|(_, r)| *r).unwrap_or_default();
            if r.w >= r.h * 2 { Axis::LeftRight } else { Axis::TopBottom }
        });
        let id = match self.spawn_pane(cwd, 10, 5) {
            Ok(id) => id,
            Err(e) => return self.toast(e),
        };
        let tab = self.tab_mut();
        tab.zoomed = false;
        tab.root.split(active, axis, id);
        tab.focus(id);
        self.relayout();
    }

    /// Remove a pane right away (its process gets SIGHUP).
    pub fn remove_pane(&mut self, id: PaneId) {
        if let Some(mut p) = self.panes.remove(&id) {
            if !p.exited {
                p.hangup();
            }
            p.exited = true;
            if let Some(c) = p.child.take() {
                self.zombies.push(c);
            }
        }
        let Some(ti) = self.tabs.iter().position(|t| t.root.contains(id)) else { return };
        let tab = &mut self.tabs[ti];
        match tab.root.clone().remove(id) {
            Some(root) => {
                tab.root = root;
                tab.recent.retain(|p| *p != id);
                if tab.active == id {
                    let next = tab.recent.first().copied().unwrap_or_else(|| tab.root.panes()[0]);
                    tab.focus(next);
                }
                if tab.root.panes().len() == 1 {
                    tab.zoomed = false;
                }
            }
            None => {
                self.tabs.remove(ti);
                if self.tabs.is_empty() {
                    self.quit = true;
                    return;
                }
                let shift = |i: usize| if i > ti { i - 1 } else { i };
                let last = shift(self.last_tab).min(self.tabs.len() - 1);
                self.active_tab = if self.active_tab == ti { last } else { shift(self.active_tab) };
                self.active_tab = self.active_tab.min(self.tabs.len() - 1);
                self.last_tab = last;
                self.tabs[self.active_tab].activity = false;
            }
        }
        if matches!(self.mode, Mode::Scroll) {
            self.mode = Mode::Normal;
        }
        // Dividers moved, and this pane has nothing left to select.
        for c in &mut self.clients {
            if matches!(&c.drag, Some(Drag::Divider(_))) || matches!(&c.drag, Some(Drag::Select(p)) if *p == id) {
                c.drag = None;
            }
        }
        self.relayout();
    }

    fn close_tab(&mut self) {
        for id in self.tab().root.panes() {
            self.remove_pane(id);
        }
    }

    pub fn switch_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if i != self.active_tab {
            self.last_tab = self.active_tab;
        }
        self.active_tab = i;
        self.tabs[i].activity = false;
        self.refresh_stats();
        if matches!(self.mode, Mode::Scroll) {
            self.exit_scroll();
        }
        self.dirty = true;
    }

    pub fn focus_pane(&mut self, id: PaneId) {
        if self.tab().active != id && matches!(self.mode, Mode::Scroll) {
            self.exit_scroll();
        }
        self.tab_mut().focus(id);
        self.refresh_stats();
        self.dirty = true;
    }

    fn focus_dir(&mut self, dir: Dir) {
        if self.tab().zoomed {
            self.tab_mut().zoomed = false;
            self.relayout();
        }
        let rects = self.visible_rects(self.tab());
        let tab = self.tab();
        if let Some(id) = neighbour(&rects, tab.active, dir, &tab.recent) {
            self.focus_pane(id);
        }
    }

    fn resize_active(&mut self, dir: Dir) {
        let active = self.tab().active;
        let (axis, delta) = match dir {
            Dir::Left => (Axis::LeftRight, -0.05),
            Dir::Right => (Axis::LeftRight, 0.05),
            Dir::Up => (Axis::TopBottom, -0.05),
            Dir::Down => (Axis::TopBottom, 0.05),
        };
        if self.tab_mut().root.resize(active, axis, delta) {
            self.relayout();
        }
    }

    /// Enter scroll mode and open the search box (`direct`: from the shell).
    pub fn open_search(&mut self, client: ClientId, up: bool, direct: bool) {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        let Some(p) = self.active_pane_mut() else { return };
        let t = &mut p.term;
        if !t.mode().contains(alacritty_terminal::term::TermMode::VI) {
            t.toggle_vi_mode();
            // Looking back in history: search from what's on screen, so
            // matches in view come first.
            let off = t.grid().display_offset() as i32;
            if off > 0 {
                let rows = t.screen_lines() as i32;
                let cols = t.columns();
                t.vi_mode_cursor.point = if up {
                    Point::new(Line(rows - 1 - off), Column(cols.saturating_sub(1)))
                } else {
                    Point::new(Line(-off), Column(0))
                };
            }
        }
        self.mode = Mode::Prompt(Prompt {
            kind: PromptKind::Search { up, direct },
            title: if up { "Search ↑".into() } else { "Search ↓".into() },
            input: String::new(),
            cursor: 0,
            error: None,
        });
        self.mode_client = Some(client);
        self.dirty = true;
    }

    /// Close a search box opened from the shell, leaving the view where it is.
    pub fn cancel_search(&mut self) {
        if let Some(p) = self.active_pane_mut() {
            if p.term.mode().contains(alacritty_terminal::term::TermMode::VI) {
                p.term.toggle_vi_mode();
            }
            p.term.selection = None;
        }
        self.search_hit = None;
        self.mode = Mode::Normal;
        self.dirty = true;
    }

    pub fn exit_scroll(&mut self) {
        if let Some(p) = self.active_pane_mut() {
            if p.term.mode().contains(alacritty_terminal::term::TermMode::VI) {
                p.term.toggle_vi_mode();
            }
            p.term.selection = None;
            p.term.scroll_display(Scroll::Bottom);
        }
        self.search_hit = None;
        self.mode = Mode::Normal;
        self.dirty = true;
    }

    fn is_busy(&self, id: PaneId) -> bool {
        let shell = self.shell();
        let shell_name = std::path::Path::new(&shell).file_name().and_then(|s| s.to_str()).unwrap_or("sh").to_string();
        // /bin/sh is another shell in disguise on some systems (bash on macOS).
        let idle = |p: &str| p == shell_name || (shell_name == "sh" && matches!(p, "bash" | "dash" | "zsh"));
        self.panes.get(&id).is_some_and(|p| !p.process.is_empty() && !idle(&p.process))
    }

    // ───────────────────────────── actions ─────────────────────────────

    pub fn act(&mut self, client: ClientId, a: Action) {
        use Action::*;
        self.mode = Mode::Normal;
        // Popups and modes belong to the client that opened them.
        self.mode_client = Some(client);
        let tab_action = matches!(a, NewTab | RenameTab | CloseTab | NextTab | PrevTab | GoToTab(_) | PickTab);
        if !self.cfg.general.tabs && tab_action && (matches!(a, NewTab | RenameTab) || self.tabs.len() <= 1) {
            self.toast("tabs are off — turn them on in lazy config");
            return;
        }
        match a {
            NewPane => self.split(None),
            SplitRight => self.split(Some(Axis::LeftRight)),
            SplitDown => self.split(Some(Axis::TopBottom)),
            ClosePane => {
                let id = self.tab().active;
                if self.is_busy(id) {
                    let what = self.panes.get(&id).map(|p| p.process.clone()).unwrap_or_default();
                    self.mode = Mode::Confirm(Confirm {
                        kind: ConfirmKind::ClosePane(id),
                        message: format!("'{what}' is still running. Close this pane?"),
                    });
                } else {
                    self.remove_pane(id);
                }
            }
            FocusLeft => self.focus_dir(Dir::Left),
            FocusRight => self.focus_dir(Dir::Right),
            FocusUp => self.focus_dir(Dir::Up),
            FocusDown => self.focus_dir(Dir::Down),
            PickPane => {
                if self.tab().root.panes().len() > 1 {
                    if self.tab().zoomed {
                        self.tab_mut().zoomed = false;
                        self.relayout();
                    }
                    self.mode = Mode::PickPane { sel: self.tab().active };
                } else {
                    self.toast("only one pane here — split first");
                }
            }
            PickTab => {
                if self.tabs.len() > 1 {
                    self.mode = Mode::PickTab { sel: self.active_tab };
                } else {
                    self.toast("only one tab — make another with new tab");
                }
            }
            FocusNext => {
                let panes = self.tab().root.panes();
                let i = panes.iter().position(|p| *p == self.tab().active).unwrap_or(0);
                let next = panes[(i + 1) % panes.len()];
                if self.tab().zoomed {
                    self.tab_mut().zoomed = false;
                    self.relayout();
                }
                self.focus_pane(next);
            }
            ResizeLeft => self.resize_active(Dir::Left),
            ResizeRight => self.resize_active(Dir::Right),
            ResizeUp => self.resize_active(Dir::Up),
            ResizeDown => self.resize_active(Dir::Down),
            ResizeMode => {
                if self.tab().root.panes().len() > 1 {
                    self.mode = Mode::Resize;
                } else {
                    self.toast("only one pane here — split first");
                }
            }
            Zoom => {
                if self.tab().root.panes().len() > 1 {
                    let t = self.tab_mut();
                    t.zoomed = !t.zoomed;
                    self.relayout();
                }
            }
            NewTab => {
                let cwd = self.current_cwd();
                let single = crate::layout::builtin("single").unwrap();
                if let Err(e) = self.new_tab_with_layout(&single, Some(cwd)) {
                    self.toast(e);
                }
            }
            CloseTab => {
                let n = self.tab().root.panes().len();
                let busy = self.tab().root.panes().iter().any(|p| self.is_busy(*p));
                if n > 1 || busy {
                    self.mode = Mode::Confirm(Confirm {
                        kind: ConfirmKind::CloseTab(self.tab().id),
                        message: format!("Close tab '{}' and its {} pane(s)?", self.tab().name, n),
                    });
                } else {
                    self.close_tab();
                }
            }
            NextTab => {
                let i = (self.active_tab + 1) % self.tabs.len();
                self.switch_tab(i);
            }
            PrevTab => {
                let i = (self.active_tab + self.tabs.len() - 1) % self.tabs.len();
                self.switch_tab(i);
            }
            GoToTab(n) => {
                let i = n as usize - 1;
                if i < self.tabs.len() {
                    self.switch_tab(i);
                }
            }
            RenameTab => {
                let cur = self.tab().name.clone();
                self.mode = Mode::Prompt(Prompt {
                    kind: PromptKind::RenameTab,
                    title: "Rename tab".into(),
                    cursor: cur.chars().count(),
                    input: cur,
                    error: None,
                });
            }
            RenameSession => {
                let cur = self.name.clone();
                self.mode = Mode::Prompt(Prompt {
                    kind: PromptKind::RenameSession,
                    title: "Rename session".into(),
                    cursor: cur.chars().count(),
                    input: cur,
                    error: None,
                });
            }
            ScrollMode => {
                if let Some(p) = self.active_pane_mut() {
                    if !p.term.mode().contains(alacritty_terminal::term::TermMode::VI) {
                        p.term.toggle_vi_mode();
                    }
                    self.mode = Mode::Scroll;
                }
            }
            Sessions => {
                let sessions = session::list_except(Some(&self.name));
                self.mode = Mode::Picker(Picker { selected: if sessions.is_empty() { 0 } else { 1 }, sessions });
                self.mode_client = Some(client);
            }
            Detach => self.dismiss(client, ServerMsg::Detached(self.name.clone())),
            KillSession => {
                self.mode = Mode::Confirm(Confirm {
                    kind: ConfirmKind::KillSession,
                    message: format!("End session '{}'? All its programs will be stopped.", self.name),
                });
            }
            Help => self.mode = Mode::Help { scroll: 0 },
            SendPrefix => {
                let ev = crossterm::event::KeyEvent::new(self.res.keymap.prefix.code, self.res.keymap.prefix.mods);
                if let Some(p) = self.active_pane() {
                    let bytes = crate::keys::encode_key(&ev, *p.term.mode());
                    p.write(bytes);
                }
            }
            // A problem is shown as a toast.
            ReloadConfig => drop(self.reload_config()),
            Search => self.open_search(client, true, true),
        }
        self.dirty = true;
    }

    pub fn confirm(&mut self, kind: ConfirmKind) {
        self.mode = Mode::Normal;
        match kind {
            ConfirmKind::KillSession => self.quit = true,
            ConfirmKind::CloseTab(id) => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.switch_tab(i);
                    self.close_tab();
                }
            }
            ConfirmKind::ClosePane(id) => self.remove_pane(id),
        }
        self.dirty = true;
    }

    /// Apply a prompt. Returns an error to show in the prompt.
    pub fn submit_prompt(&mut self, client: ClientId, p: &Prompt) -> Result<(), String> {
        let text = p.input.trim().to_string();
        match p.kind {
            PromptKind::RenameTab => {
                let t = self.tab_mut();
                if text.is_empty() {
                    t.custom_name = false;
                } else {
                    t.name = text;
                    t.custom_name = true;
                }
            }
            PromptKind::RenameSession => {
                self.rename_session(&text)?;
                self.toast(format!("session renamed to '{text}' ✿"));
            }
            PromptKind::Search { up, direct } => {
                use alacritty_terminal::index::Direction;
                // Spaces count in a search (" error "); nothing typed just closes.
                let text = p.input.clone();
                if text.is_empty() {
                    if direct {
                        self.cancel_search();
                    } else {
                        self.mode = Mode::Scroll;
                    }
                    return Ok(());
                }
                // Plain text, not a regex: `(`, `.` and friends mean themselves.
                let re = alacritty_terminal::term::search::RegexSearch::new(&literal(&text))
                    .map_err(|_| "that search doesn't work".to_string())?;
                self.search = Some((re, if up { Direction::Left } else { Direction::Right }));
                self.mode = Mode::Scroll;
                if !self.search_step(false) {
                    self.toast(format!("“{text}” not found"));
                }
            }
            PromptKind::NewSession => {
                session::validate_name(&text)?;
                if text == self.name || session::exists(&text) {
                    return Err(format!("'{text}' already exists"));
                }
                let cwd = self.current_cwd();
                // Starting a session takes a moment; the panes here go on meanwhile.
                let (tx, layout, prompt) = (self.tx.clone(), self.cfg.general.default_layout.clone(), p.clone());
                std::thread::Builder::new()
                    .name("create".into())
                    .spawn(move || {
                        let result = session::create(&text, &layout, Some(&cwd));
                        let _ = tx.send(Ev::Created(client, prompt, result));
                    })
                    .map_err(|e| e.to_string())?;
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// Jump to the next match of the last search (`reverse`: the other way)
    /// and highlight it. Returns false when there is none; tells the user
    /// when the search wrapped around.
    pub fn search_step(&mut self, reverse: bool) -> bool {
        use alacritty_terminal::index::{Boundary, Direction, Side};
        let Some((mut re, dir)) = self.search.take() else { return false };
        let dir2 = match (dir, reverse) {
            (d, false) => d,
            (Direction::Left, true) => Direction::Right,
            (Direction::Right, true) => Direction::Left,
        };
        let id = self.tab().active;
        let mut wrapped = false;
        let found = match self.active_pane_mut() {
            Some(p) => {
                let t = &mut p.term;
                let cur = t.vi_mode_cursor.point;
                // Start one cell past the cursor so we don't find the same match again.
                let origin = match dir2 {
                    Direction::Left => cur.sub(t, Boundary::Grid, 1),
                    Direction::Right => cur.add(t, Boundary::Grid, 1),
                };
                t.search_next(&mut re, origin, dir2, Side::Left, None).map(|m| {
                    let (start, end) = (*m.start(), *m.end());
                    wrapped = match dir2 {
                        Direction::Left => start > cur,
                        Direction::Right => start < cur,
                    };
                    // Drop any selection first, or moving would stretch it.
                    t.selection = None;
                    t.vi_goto_point(start);
                    (start, end)
                })
            }
            None => None,
        };
        self.search = Some((re, dir));
        self.search_hit = found.map(|(a, b)| (id, a, b));
        if wrapped {
            self.toast(match dir2 {
                Direction::Left => "reached the top, continuing from the bottom",
                Direction::Right => "reached the bottom, continuing from the top",
            });
        }
        self.dirty = true;
        found.is_some()
    }

    pub fn switch_client(&mut self, client: ClientId, name: String) {
        self.dismiss(client, ServerMsg::Switch(name));
    }
}

/// `text` as a regex that matches exactly that text.
fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn remap(n: Node, ids: &HashMap<PaneId, PaneId>) -> Node {
    match n {
        Node::Leaf(i) => Node::Leaf(ids[&i]),
        Node::Split { axis, ratio, a, b } => {
            Node::Split { axis, ratio, a: Box::new(remap(*a, ids)), b: Box::new(remap(*b, ids)) }
        }
    }
}

fn shellexpand(s: &str) -> String {
    if let Some(rest) = s.strip_prefix("~/") {
        if let Some(h) = sys::home_dir() {
            return h.join(rest).to_string_lossy().into_owned();
        }
    }
    if s == "~" {
        if let Some(h) = sys::home_dir() {
            return h.to_string_lossy().into_owned();
        }
    }
    s.to_string()
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_works() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64("あ".as_bytes()), "44GC");
    }

    #[test]
    fn search_text_is_literal() {
        assert_eq!(super::literal("a.b(c)"), "a\\.b\\(c\\)");
        for t in ["line-1(", "[x]", "a.*b", "日本語", "$HOME", "C:\\dir"] {
            assert!(alacritty_terminal::term::search::RegexSearch::new(&super::literal(t)).is_ok(), "{t}");
        }
    }
}
