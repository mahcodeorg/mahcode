//! The live connection to `/api/ws`, on its own thread. It reconnects with backoff, watches the
//! same chat again after every reconnect, and hands incoming messages over in small batches so a
//! fast stream does not redraw the window once per token.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use polling::{Event as Ready, Events, Poller};
use tungstenite::{Message, WebSocket};

use super::wire::{self, Command, ServerMessage};

/// How long incoming messages are collected before they are handed over.
const BATCH: Duration = Duration::from_millis(24);
/// How often an idle connection is pinged.
const PING: Duration = Duration::from_secs(25);
/// A connection that delivers nothing for this long, not even a pong, is dead.
const STALE: Duration = Duration::from_secs(60);
const BACKOFF_MS: [u64; 6] = [500, 1_000, 2_000, 4_000, 8_000, 15_000];
const KEY: usize = 1;

/// What the thread reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Up,
    Down,
    Messages(Vec<ServerMessage>),
}

/// The handle the app keeps. Dropping it ends the thread.
pub struct Socket {
    commands: Sender<Command>,
    poller: Arc<Poller>,
}

impl Socket {
    /// Connects to the daemon at `base` (`http://host:port`).
    pub fn start(
        base: &str,
        deliver: impl Fn(Incoming) + Send + 'static,
    ) -> std::io::Result<Socket> {
        let (commands, inbox) = channel();
        let poller = Arc::new(Poller::new()?);
        let waker = poller.clone();
        let address = base
            .trim_end_matches('/')
            .trim_start_matches("http://")
            .to_owned();
        std::thread::Builder::new()
            .name("mahcode-ws".into())
            .spawn(move || run(&address, &inbox, &waker, &deliver))?;
        Ok(Socket { commands, poller })
    }

    /// Queues a command. While the connection is down it is dropped: the app keeps what has to
    /// survive and offers it again.
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
        let _ = self.poller.notify();
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // Closes the channel first, so the woken thread sees it is over.
        let (closed, _) = channel();
        self.commands = closed;
        let _ = self.poller.notify();
    }
}

fn connect(address: &str) -> Option<WebSocket<TcpStream>> {
    let target = address.split('/').next()?;
    let resolved = if target.contains(':') {
        target.to_socket_addrs()
    } else {
        format!("{target}:80").to_socket_addrs()
    };
    let stream = resolved
        .ok()?
        .find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(4)).ok())?;
    stream.set_nodelay(true).ok()?;
    // The handshake may not hang forever on a peer that accepts and says nothing.
    stream.set_read_timeout(Some(Duration::from_secs(8))).ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(8)))
        .ok()?;
    let (socket, _) = tungstenite::client(format!("ws://{address}/api/ws"), stream).ok()?;
    socket.get_ref().set_nonblocking(true).ok()?;
    Some(socket)
}

/// Commands waiting in the channel; `None` once the handle is gone.
fn drain(inbox: &Receiver<Command>) -> Option<Vec<Command>> {
    let mut out = Vec::new();
    loop {
        match inbox.try_recv() {
            Ok(command) => out.push(command),
            Err(TryRecvError::Empty) => return Some(out),
            Err(TryRecvError::Disconnected) => return None,
        }
    }
}

fn run(address: &str, inbox: &Receiver<Command>, poller: &Poller, deliver: &dyn Fn(Incoming)) {
    let mut watch: Option<Command> = None;
    let mut failures = 0;
    loop {
        match connect(address) {
            Some(socket) => {
                failures = 0;
                deliver(Incoming::Up);
                if session(socket, inbox, poller, deliver, &mut watch).is_none() {
                    return;
                }
                deliver(Incoming::Down);
            }
            None if failures == 0 => deliver(Incoming::Down),
            None => {}
        }
        let wait = Duration::from_millis(BACKOFF_MS[failures.min(BACKOFF_MS.len() - 1)]);
        failures += 1;
        let until = Instant::now() + wait;
        // Sleeps out the backoff; only the chat to watch is kept from what arrives.
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let _ = poller.wait(&mut Events::new(), Some(left));
            let Some(commands) = drain(inbox) else {
                return;
            };
            for command in commands {
                if matches!(command, Command::Watch { .. }) {
                    watch = Some(command);
                }
            }
        }
    }
}

fn write(socket: &mut WebSocket<TcpStream>, command: &Command) -> Result<(), ()> {
    let text = serde_json::to_string(command).map_err(|_| ())?;
    match socket.send(Message::text(text)) {
        Ok(()) => Ok(()),
        // Queued inside the socket; the next flush sends the rest.
        Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(()),
        Err(_) => Err(()),
    }
}

/// Serves one connection. `Some` when it broke, `None` when the app is done.
fn session(
    mut socket: WebSocket<TcpStream>,
    inbox: &Receiver<Command>,
    poller: &Poller,
    deliver: &dyn Fn(Incoming),
    watch: &mut Option<Command>,
) -> Option<()> {
    let stream = socket.get_ref().try_clone().ok();
    let Some(stream) = stream else {
        return Some(());
    };
    // SAFETY: the stream is deleted from the poller below, before it is closed.
    if unsafe { poller.add(&stream, Ready::readable(KEY)) }.is_err() {
        return Some(());
    }
    let done = serve(&mut socket, &stream, inbox, poller, deliver, watch);
    let _ = poller.delete(&stream);
    done
}

fn serve(
    socket: &mut WebSocket<TcpStream>,
    stream: &TcpStream,
    inbox: &Receiver<Command>,
    poller: &Poller,
    deliver: &dyn Fn(Incoming),
    watch: &mut Option<Command>,
) -> Option<()> {
    if let Some(command) = watch.as_ref()
        && write(socket, command).is_err()
    {
        return Some(());
    }
    let mut events = Events::new();
    let mut batch: Vec<ServerMessage> = Vec::new();
    let mut batch_due: Option<Instant> = None;
    let mut heard = Instant::now();
    let mut pinged = Instant::now();
    loop {
        // Everything already received, including what the handshake buffered.
        let broken = loop {
            match socket.read() {
                Ok(Message::Text(text)) => {
                    heard = Instant::now();
                    match wire::parse(&text) {
                        Some(ServerMessage::Pong | ServerMessage::Other) | None => {}
                        Some(message) => batch.push(message),
                    }
                }
                Ok(Message::Close(_)) => break true,
                Ok(_) => heard = Instant::now(),
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => break false,
                Err(_) => break true,
            }
        };
        if !batch.is_empty() {
            let due = *batch_due.get_or_insert_with(|| Instant::now() + BATCH);
            if broken || Instant::now() >= due {
                deliver(Incoming::Messages(std::mem::take(&mut batch)));
                batch_due = None;
            }
        }
        if broken || heard.elapsed() > STALE {
            return Some(());
        }
        if pinged.elapsed() >= PING {
            pinged = Instant::now();
            if write(socket, &Command::Ping).is_err() {
                return Some(());
            }
        }
        let flushed = match socket.flush() {
            Ok(()) => true,
            Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => false,
            Err(_) => return Some(()),
        };
        let timeout = match batch_due {
            Some(due) => due.saturating_duration_since(Instant::now()),
            None => PING.saturating_sub(pinged.elapsed()),
        };
        let interest = if flushed {
            Ready::readable(KEY)
        } else {
            Ready::all(KEY)
        };
        if poller.modify(stream, interest).is_err() {
            return Some(());
        }
        events.clear();
        let _ = poller.wait(&mut events, Some(timeout));
        for command in drain(inbox)? {
            if matches!(command, Command::Watch { .. }) {
                *watch = Some(command.clone());
            }
            if write(socket, &command).is_err() {
                return Some(());
            }
        }
    }
}
