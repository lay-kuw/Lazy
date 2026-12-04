//! Client ⇄ server protocol over a Unix domain socket.
//!
//! Every message is a little-endian `u32` length followed by a postcard
//! encoded body. A connection starts with one [`Request`]. Control requests
//! get one [`Response`]; an `Attach` turns the connection into a stream of
//! [`ClientMsg`] (client → server) and [`ServerMsg`] (server → client).

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
const MAX_FRAME: usize = 64 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub enum Request {
    Attach(AttachInfo),
    Info,
    Rename(String),
    Kill,
    Reload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachInfo {
    pub version: u32,
    pub cols: u16,
    pub rows: u16,
    pub truecolor: bool,
    pub ssh: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Response {
    Info(SessionInfo),
    Ok,
    Error(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInfo {
    pub name: String,
    pub version: u32,
    pub pid: u32,
    pub clients: u32,
    pub created: u64,
    pub last_attached: u64,
    pub tabs: u32,
    pub panes: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum ClientMsg {
    Event(crossterm::event::Event),
}

#[derive(Debug, Serialize, Deserialize)]
pub enum ServerMsg {
    /// Raw bytes to write to the client terminal.
    Output(Vec<u8>),
    /// The client should detach cleanly. Carries the session's name, which
    /// may have changed since attaching (empty from older servers).
    Detached(String),
    /// The session ended (last pane closed or killed). Its name, as above.
    Exited(String),
    /// The client should detach and attach to another session.
    Switch(String),
    /// Something went wrong; message for the user.
    Error(String),
}

pub fn send<T: Serialize>(w: &mut impl Write, msg: &T) -> io::Result<()> {
    let body = postcard::to_stdvec(msg).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut buf = Vec::with_capacity(body.len() + 4);
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    buf.extend_from_slice(&body);
    w.write_all(&buf)?;
    w.flush()
}

pub fn recv<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    // The extra zero lets a string added at the end of a message later on
    // read as empty when an older lazy didn't send it.
    let mut body = vec![0u8; len + 1];
    r.read_exact(&mut body[..len])?;
    postcard::from_bytes(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

    /// Sessions started by lazy 0.1.0 keep running after an update.
    #[test]
    fn talks_to_the_previous_release() {
        #[derive(Debug, Serialize, Deserialize)]
        enum Old {
            Output(Vec<u8>),
            Detached,
            Exited,
        }
        let mut buf = Vec::new();
        send(&mut buf, &Old::Detached).unwrap();
        send(&mut buf, &Old::Exited).unwrap();
        let mut r = &buf[..];
        assert!(matches!(recv(&mut r).unwrap(), ServerMsg::Detached(n) if n.is_empty()));
        assert!(matches!(recv(&mut r).unwrap(), ServerMsg::Exited(n) if n.is_empty()));

        let mut buf = Vec::new();
        send(&mut buf, &ServerMsg::Detached("work".into())).unwrap();
        // What 0.1.0 does with it.
        assert!(matches!(postcard::from_bytes(&buf[4..]).unwrap(), Old::Detached));
    }

    #[test]
    fn roundtrip() {
        let mut buf = Vec::new();
        let ev = Event::Key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        send(&mut buf, &ClientMsg::Event(ev.clone())).unwrap();
        send(&mut buf, &ServerMsg::Output(b"hello".to_vec())).unwrap();
        let mut r = &buf[..];
        let ClientMsg::Event(got) = recv::<ClientMsg>(&mut r).unwrap();
        assert_eq!(got, ev);
        match recv::<ServerMsg>(&mut r).unwrap() {
            ServerMsg::Output(b) => assert_eq!(b, b"hello"),
            other => panic!("{other:?}"),
        }
    }
}
