//! What is waiting to be sent to one client.
//!
//! A slow terminal must never hold up the session, nor bury a goodbye under
//! old frames. So there is no queue: only the newest frame is kept, and the
//! final message (detached, ended, switch, ...) has a slot of its own.

use std::os::unix::net::UnixStream;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::ipc::{self, ServerMsg};
use crate::render::{Frame, Writer};

/// Shortest time between frames sent over SSH (about 60 a second).
const SSH_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Default)]
struct State {
    frame: Option<Arc<Frame>>,
    /// Draw the next frame from scratch.
    redraw: bool,
    bell: bool,
    clipboard: Option<Vec<u8>>,
    last: Option<ServerMsg>,
    /// The client is gone; stop.
    closed: bool,
    /// The sending thread has finished.
    done: bool,
}

#[derive(Default)]
pub struct Outbox {
    state: Mutex<State>,
    changed: Condvar,
}

impl Outbox {
    /// Start sending to `stream` from a thread of its own.
    pub fn start(stream: UnixStream, writer: Writer, ssh: bool) -> Arc<Outbox> {
        let out = Arc::new(Outbox::default());
        let me = out.clone();
        let spawned = std::thread::Builder::new().name("client".into()).spawn(move || {
            me.run(&stream, &writer, ssh);
            let _ = stream.shutdown(std::net::Shutdown::Both);
            me.update(|s| s.done = true);
        });
        if spawned.is_err() {
            out.update(|s| s.done = true);
        }
        out
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn update(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.lock());
        self.changed.notify_all();
    }

    /// Show this frame, instead of any older one still waiting.
    pub fn frame(&self, f: Arc<Frame>) {
        self.update(|s| s.frame = Some(f));
    }

    pub fn redraw(&self) {
        self.update(|s| s.redraw = true);
    }

    pub fn bell(&self) {
        self.update(|s| s.bell = true);
    }

    /// Escape sequence that sets the clipboard; the latest one wins.
    pub fn clipboard(&self, seq: Vec<u8>) {
        self.update(|s| s.clipboard = Some(seq));
    }

    /// Say goodbye: sent before any waiting frame, and nothing follows it.
    pub fn finish(&self, msg: ServerMsg) {
        self.update(|s| {
            s.last.get_or_insert(msg);
        });
    }

    pub fn close(&self) {
        self.update(|s| s.closed = true);
    }

    /// Wait until everything is sent, but not past `deadline`.
    pub fn wait_done(&self, deadline: Instant) {
        let mut s = self.lock();
        while !s.done {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            s = self.changed.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    fn run(&self, mut stream: &UnixStream, writer: &Writer, ssh: bool) {
        let mut prev: Option<Arc<Frame>> = None;
        // The first frame after a pause always goes out at once.
        let mut next_frame = Instant::now();
        loop {
            let mut s = self.lock();
            while !s.closed && s.last.is_none() && !s.bell && s.clipboard.is_none() {
                if s.frame.is_none() {
                    s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                let left = next_frame.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                s = self.changed.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
            }
            if s.closed {
                return;
            }
            let last = s.last.take();
            let mut bytes = s.clipboard.take().unwrap_or_default();
            let mut frame = None;
            if last.is_none() {
                if std::mem::take(&mut s.bell) {
                    bytes.push(0x07);
                }
                frame = s.frame.take();
                if frame.is_some() && std::mem::take(&mut s.redraw) {
                    prev = None;
                }
            }
            drop(s);

            if let Some(f) = frame {
                writer.diff(prev.as_deref(), &f, &mut bytes);
                prev = Some(f);
                if ssh {
                    next_frame = Instant::now() + SSH_INTERVAL;
                }
            }
            if !bytes.is_empty() && ipc::send(&mut stream, &ServerMsg::Output(bytes)).is_err() {
                return;
            }
            if let Some(m) = last {
                let _ = ipc::send(&mut stream, &m);
                return;
            }
        }
    }
}
