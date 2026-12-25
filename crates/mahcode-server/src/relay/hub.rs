//! In-memory routing: machine → tunnel, stream table, pairing windows.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::limits::{
    MAX_CONNECT_STREAMS, MAX_PAIR_ATTEMPTS, MAX_PAIR_STREAMS, MAX_WINDOWS, QueueLimits,
};
use super::stream_queue::{self, ITEM_OVERHEAD, StreamSender};
pub use super::stream_queue::{StreamEvent, StreamReceiver};
use crate::byte_queue::{self, ByteReceiver, ByteSender};
use crate::relay_proto::frame::{Frame, OpenPayload};
use crate::relay_proto::ids::{constant_time_eq, unix_now};

/// Outbound item for a tunnel socket.
#[derive(Debug)]
pub enum TunnelOut {
    /// Encoded frame.
    Frame(Vec<u8>),
    /// Close the tunnel.
    Close(u16, String),
}

/// Identifies one client stream.
#[derive(Clone, Debug)]
pub struct StreamHandle {
    /// Machine id.
    pub machine_id: String,
    generation: u64,
    /// Stream id on the tunnel.
    pub stream_id: u32,
}

enum StreamKind {
    Connect { token_id: String },
    Pair { pairing_id: String },
}

/// Receiving end of a tunnel's outbound queue.
pub(crate) type TunnelReceiver = ByteReceiver<TunnelOut>;
/// Sending end of a tunnel's outbound queue.
pub(crate) type TunnelSender = ByteSender<TunnelOut>;

/// A stream that wrote nothing for this long is preferred when bytes run out.
const STALLED_AFTER: Duration = Duration::from_secs(5);

struct Tunnel {
    generation: u64,
    tx: TunnelSender,
    next_stream: u32,
    streams: HashMap<u32, (StreamSender, StreamKind)>,
}

impl Tunnel {
    /// Queue a relay-originated frame. A daemon that lets these pile up is
    /// not reading: its queue overflows and the tunnel writer closes it.
    fn send(&self, frame: &Frame) {
        let bytes = frame.encode();
        let cost = bytes.len() + ITEM_OVERHEAD;
        let _ = self.tx.control(TunnelOut::Frame(bytes), cost);
    }

    /// Drop `stream_id` at once and tell both sides.
    fn abort_stream(&mut self, stream_id: u32, code: u16, reason: &str) {
        if let Some((stream, _)) = self.streams.remove(&stream_id) {
            stream.abort(code, reason);
            self.send(&Frame::close(stream_id, code, reason));
        }
    }

    fn close_all(&mut self, code: u16, reason: &str) {
        for (_, (stream, _)) in self.streams.drain() {
            stream.abort(code, reason);
        }
    }
}

struct Window {
    gate_hash: String,
    expires_at: i64,
    attempts: u32,
}

#[derive(Default)]
struct Machine {
    tunnel: Option<Tunnel>,
    pairings: HashMap<String, Window>,
    /// Bytes queued for this machine's clients.
    queued: Arc<AtomicUsize>,
}

/// Shared routing state of the relay.
#[derive(Default)]
pub struct Hub {
    machines: Mutex<HashMap<String, Machine>>,
    generations: AtomicU64,
    limits: QueueLimits,
    /// Bytes queued for all clients.
    queued: Arc<AtomicUsize>,
}

/// Close streams until `queued` is within `limit`: the one with the most bytes
/// among those not draining, else the one with the most bytes.
fn shed<'a>(
    mut machines: impl Iterator<Item = &'a mut Machine>,
    queued: &AtomicUsize,
    limit: usize,
) {
    if queued.load(Ordering::Acquire) <= limit {
        return;
    }
    let mut tunnels: Vec<&mut Tunnel> = machines
        .by_ref()
        .filter_map(|machine| machine.tunnel.as_mut())
        .collect();
    while queued.load(Ordering::Acquire) > limit {
        let victim = tunnels
            .iter()
            .enumerate()
            .flat_map(|(index, tunnel)| {
                tunnel.streams.iter().map(move |(id, (stream, _))| {
                    let stalled = stream.waiting() >= STALLED_AFTER;
                    ((stalled, stream.queued_bytes()), index, *id)
                })
            })
            .filter(|((_, bytes), ..)| *bytes > 0)
            .max();
        let Some((_, index, id)) = victim else {
            return;
        };
        tracing::warn!(
            stream_id = id,
            "relay: queue memory full; closing a slow client"
        );
        tunnels[index].abort_stream(id, 1001, "client_too_slow");
    }
}

impl Hub {
    /// A hub with non-default queue limits.
    pub fn with_limits(limits: QueueLimits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    /// The queue limits in force.
    pub fn limits(&self) -> QueueLimits {
        self.limits
    }

    /// Bytes currently queued for client sockets.
    pub fn queued_bytes(&self) -> usize {
        self.queued.load(Ordering::Acquire)
    }

    /// Open client streams of a machine.
    pub fn stream_count(&self, machine_id: &str) -> usize {
        self.lock()
            .get(machine_id)
            .and_then(|m| m.tunnel.as_ref())
            .map_or(0, |tunnel| tunnel.streams.len())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Machine>> {
        self.machines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Attach a new tunnel for `machine_id`, replacing (and closing) any old one.
    pub(crate) fn attach_tunnel(&self, machine_id: &str) -> (u64, TunnelSender, TunnelReceiver) {
        let generation = self.generations.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = byte_queue::channel(self.limits.tunnel_bytes, self.limits.control_bytes);
        let mut machines = self.lock();
        let machine = machines.entry(machine_id.to_string()).or_default();
        if let Some(mut old) = machine.tunnel.take() {
            old.close_all(4503, "machine_offline");
            old.tx
                .abort(Some(TunnelOut::Close(4409, "replaced".into())));
        }
        machine.tunnel = Some(Tunnel {
            generation,
            tx: tx.clone(),
            next_stream: 1,
            streams: HashMap::new(),
        });
        (generation, tx, rx)
    }

    /// Detach a tunnel if it is still the current one; its streams close `4503`.
    pub fn detach_tunnel(&self, machine_id: &str, generation: u64) {
        let mut machines = self.lock();
        let Some(machine) = machines.get_mut(machine_id) else {
            return;
        };
        if machine
            .tunnel
            .as_ref()
            .is_some_and(|tunnel| tunnel.generation == generation)
        {
            if let Some(mut tunnel) = machine.tunnel.take() {
                tunnel.close_all(4503, "machine_offline");
            }
        }
    }

    /// Send a control/ack frame on the current tunnel.
    pub fn send_control(&self, machine_id: &str, frame: &Frame) {
        if let Some(tunnel) = self.lock().get(machine_id).and_then(|m| m.tunnel.as_ref()) {
            tunnel.send(frame);
        }
    }

    fn open(
        tunnel: &mut Tunnel,
        machine_id: &str,
        kind: StreamKind,
        open: OpenPayload,
        limit: usize,
    ) -> Result<(StreamHandle, StreamReceiver), u16> {
        let stream_id = tunnel.next_stream;
        tunnel.next_stream = stream_id.checked_add(1).ok_or(4409_u16)?;
        let (tx, rx) = stream_queue::channel(limit);
        tunnel.streams.insert(stream_id, (tx, kind));
        tunnel.send(&Frame::open(stream_id, &open));
        let handle = StreamHandle {
            machine_id: machine_id.to_string(),
            generation: tunnel.generation,
            stream_id,
        };
        Ok((handle, rx))
    }

    /// Open a connect stream (`4503` offline, `4409` over limit).
    pub fn open_connect(
        &self,
        machine_id: &str,
        token_id: &str,
        client_ip: &str,
    ) -> Result<(StreamHandle, StreamReceiver), u16> {
        let mut machines = self.lock();
        let tunnel = machines
            .get_mut(machine_id)
            .and_then(|m| m.tunnel.as_mut())
            .ok_or(4503_u16)?;
        let active = tunnel
            .streams
            .values()
            .filter(|(_, kind)| matches!(kind, StreamKind::Connect { .. }))
            .count();
        if active >= MAX_CONNECT_STREAMS {
            return Err(4409);
        }
        let kind = StreamKind::Connect {
            token_id: token_id.to_string(),
        };
        let open = OpenPayload::Connect {
            token_id: token_id.to_string(),
            client_ip: client_ip.to_string(),
        };
        Self::open(tunnel, machine_id, kind, open, self.limits.stream_bytes)
    }

    /// Admit a pair stream by gate hash (`4408` no window, `4503`, `4409`).
    pub fn open_pair(
        &self,
        machine_id: &str,
        gate_hash: &str,
        client_ip: &str,
    ) -> Result<(StreamHandle, StreamReceiver), u16> {
        let now = unix_now();
        let mut machines = self.lock();
        let machine = machines.get_mut(machine_id).ok_or(4408_u16)?;
        machine.pairings.retain(|_, window| window.expires_at > now);
        let pairing_id = machine
            .pairings
            .iter()
            .find(|(_, window)| constant_time_eq(window.gate_hash.as_bytes(), gate_hash.as_bytes()))
            .map(|(id, _)| id.clone())
            .ok_or(4408_u16)?;
        let tunnel = machine.tunnel.as_mut().ok_or(4503_u16)?;
        let active = tunnel
            .streams
            .values()
            .filter(|(_, kind)| matches!(kind, StreamKind::Pair { .. }))
            .count();
        if active >= MAX_PAIR_STREAMS {
            return Err(4409);
        }
        let window = machine.pairings.get_mut(&pairing_id).ok_or(4408_u16)?;
        if window.attempts >= MAX_PAIR_ATTEMPTS {
            return Err(4408);
        }
        window.attempts += 1;
        let kind = StreamKind::Pair {
            pairing_id: pairing_id.clone(),
        };
        let open = OpenPayload::Pair {
            pairing_id,
            client_ip: client_ip.to_string(),
        };
        Self::open(tunnel, machine_id, kind, open, self.limits.stream_bytes)
    }

    /// Forward one client message to the daemon, waiting while the tunnel is
    /// behind so a fast client is slowed down instead of buffered.
    pub(crate) async fn client_data(&self, handle: &StreamHandle, bytes: Vec<u8>) {
        let tx = {
            let machines = self.lock();
            let Some(tunnel) = machines
                .get(&handle.machine_id)
                .and_then(|m| m.tunnel.as_ref())
            else {
                return;
            };
            if tunnel.generation != handle.generation
                || !tunnel.streams.contains_key(&handle.stream_id)
            {
                return;
            }
            tunnel.tx.clone()
        };
        let frame = Frame::data(handle.stream_id, bytes).encode();
        let cost = frame.len() + ITEM_OVERHEAD;
        let _ = tx.send(TunnelOut::Frame(frame), cost).await;
    }

    /// The client socket ended: drop the stream and tell the daemon (if still open).
    pub fn client_closed(&self, handle: &StreamHandle, code: u16, reason: &str) {
        let mut machines = self.lock();
        let Some(tunnel) = machines
            .get_mut(&handle.machine_id)
            .and_then(|m| m.tunnel.as_mut())
        else {
            return;
        };
        if tunnel.generation == handle.generation
            && tunnel.streams.remove(&handle.stream_id).is_some()
        {
            tunnel.send(&Frame::close(handle.stream_id, code, reason));
        }
    }

    /// Route a DATA or CLOSE frame from the daemon to its client.
    pub fn daemon_frame(
        &self,
        machine_id: &str,
        generation: u64,
        stream_id: u32,
        event: StreamEvent,
    ) {
        let mut machines = self.lock();
        let Some(machine) = machines.get_mut(machine_id) else {
            return;
        };
        let queued = Arc::clone(&machine.queued);
        let Some(tunnel) = machine
            .tunnel
            .as_mut()
            .filter(|tunnel| tunnel.generation == generation)
        else {
            return;
        };
        match event {
            StreamEvent::Data(bytes) => {
                let Some((stream, _)) = tunnel.streams.get(&stream_id) else {
                    return;
                };
                if stream.data(bytes, &queued, &self.queued).is_err() {
                    tracing::warn!(%machine_id, stream_id, "relay: client is not reading; closing it");
                    tunnel.abort_stream(stream_id, 1001, "client_too_slow");
                }
                shed(std::iter::once(machine), &queued, self.limits.machine_bytes);
                shed(machines.values_mut(), &self.queued, self.limits.total_bytes);
            }
            StreamEvent::Close(code, reason) => {
                if let Some((stream, _)) = tunnel.streams.remove(&stream_id) {
                    // Lost access takes effect at once, whatever is queued.
                    if matches!(code, 4401 | 4403) {
                        stream.abort(code, &reason);
                    } else {
                        stream.finish(code, &reason);
                    }
                }
            }
        }
    }

    fn close_matching(
        &self,
        machine_id: &str,
        code: u16,
        reason: &str,
        f: impl Fn(&StreamKind) -> bool,
    ) {
        let mut machines = self.lock();
        let Some(tunnel) = machines.get_mut(machine_id).and_then(|m| m.tunnel.as_mut()) else {
            return;
        };
        let ids: Vec<u32> = tunnel
            .streams
            .iter()
            .filter(|(_, (_, kind))| f(kind))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            tunnel.abort_stream(id, code, reason);
        }
    }

    /// Close live streams opened with a revoked token.
    pub fn close_token_streams(&self, machine_id: &str, token_id: &str) {
        self.close_matching(
            machine_id,
            4401,
            "revoked",
            |kind| matches!(kind, StreamKind::Connect { token_id: id } if id == token_id),
        );
    }

    /// Open a pairing window (`false` when too many are open).
    pub fn open_pairing(
        &self,
        machine_id: &str,
        pairing_id: &str,
        gate_hash: &str,
        expires_at: i64,
    ) -> bool {
        let now = unix_now();
        let mut machines = self.lock();
        let machine = machines.entry(machine_id.to_string()).or_default();
        machine.pairings.retain(|_, window| window.expires_at > now);
        if machine.pairings.len() >= MAX_WINDOWS && !machine.pairings.contains_key(pairing_id) {
            return false;
        }
        let expires_at = expires_at.min(now + crate::relay_proto::pairing::PAIRING_TTL_SECS);
        machine.pairings.insert(
            pairing_id.to_string(),
            Window {
                gate_hash: gate_hash.to_string(),
                expires_at,
                attempts: 0,
            },
        );
        true
    }

    /// Close a pairing window and its streams (`4408`).
    pub fn close_pairing(&self, machine_id: &str, pairing_id: &str) {
        if let Some(machine) = self.lock().get_mut(machine_id) {
            machine.pairings.remove(pairing_id);
        }
        self.close_matching(
            machine_id,
            4408,
            "pairing_closed",
            |kind| matches!(kind, StreamKind::Pair { pairing_id: id } if id == pairing_id),
        );
    }

    /// Forget a machine entirely (unregistered).
    pub fn remove_machine(&self, machine_id: &str) {
        if let Some(mut machine) = self.lock().remove(machine_id) {
            if let Some(mut tunnel) = machine.tunnel.take() {
                tunnel.close_all(4503, "machine_offline");
                tunnel
                    .tx
                    .finish(TunnelOut::Close(1000, "unregistered".into()));
            }
        }
    }
}
