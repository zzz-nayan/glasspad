use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::backend::FeedbackEvent;
use crate::discovery::{spawn_discovery_responder_with_mode, DISCOVERY_PORT};
use crate::protocol::{
    encode_auth_frame, encode_rumble, ext_payload_len, parse_auth_frame, AuthControlMsg,
    ControlPacket, InputPacket, SequenceGuard, WirePacket, EXT_KIND_AUTH, EXT_MAGIC, EXT_VERSION,
    INPUT_MAGIC, INPUT_PACKET_LEN, MAX_AUTH_JSON_LEN,
};
use crate::security::{
    now_unix_secs, parse_encrypted_header, SecurityMode, SessionCipher, AES_GCM_TAG_LEN,
    DIR_PC_TO_PHONE, DIR_PHONE_TO_PC, ENC_HEADER_LEN, ENC_MAGIC,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransportKind {
    Udp,
    Tcp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClientAddr {
    pub addr: SocketAddr,
    pub transport: TransportKind,
}

#[derive(Debug, Clone)]
pub struct NetConfig {
    pub udp_bind: SocketAddr,
    pub tcp_bind: SocketAddr,
    pub discovery_port: Option<u16>,
    pub idle_timeout: Duration,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            udp_bind: SocketAddr::from(([0, 0, 0, 0], 5555)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], 5555)),
            discovery_port: Some(DISCOVERY_PORT),
            idle_timeout: Duration::from_millis(750),
        }
    }
}

impl NetConfig {
    pub fn on_port(port: u16) -> Self {
        Self {
            udp_bind: SocketAddr::from(([0, 0, 0, 0], port)),
            tcp_bind: SocketAddr::from(([127, 0, 0, 1], port)),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone)]
pub enum NetEvent {
    Input {
        packet: InputPacket,
        client: ClientAddr,
    },
    Control {
        packet: ControlPacket,
        client: ClientAddr,
    },
    AuthControl {
        msg: AuthControlMsg,
        client: ClientAddr,
    },
    ClientAuthenticated {
        session_id: u32,
        client: ClientAddr,
    },
    ClientConnected(ClientAddr),
    ClientTimedOut(ClientAddr),
    ClientDisconnected,
}

const REVOKED_TOMBSTONE_TTL: Duration = Duration::from_secs(5);
const MAX_REVOKED_TOMBSTONES: usize = 16;

struct SessionEntry {
    cipher: SessionCipher,
    last_client: Option<ClientAddr>,
}

struct RevokedSessionNotice {
    cipher: SessionCipher,
    mode: SecurityMode,
    reason: String,
    revoked_at: Instant,
    last_notified_at: Option<Instant>,
}

#[derive(Default)]
struct SessionTable {
    by_id: HashMap<u32, SessionEntry>,
    active_session_id: Option<u32>,
    revoked: HashMap<u32, RevokedSessionNotice>,
}

impl SessionTable {
    fn prune_revoked(&mut self, now: Instant) {
        self.revoked
            .retain(|_, r| now.saturating_duration_since(r.revoked_at) <= REVOKED_TOMBSTONE_TTL);
    }

    fn insert_revoked(&mut self, sid: u32, notice: RevokedSessionNotice) {
        self.prune_revoked(notice.revoked_at);
        if self.revoked.len() >= MAX_REVOKED_TOMBSTONES && !self.revoked.contains_key(&sid) {
            if let Some(oldest) = self
                .revoked
                .iter()
                .min_by_key(|(_, r)| r.revoked_at)
                .map(|(k, _)| *k)
            {
                self.revoked.remove(&oldest);
            }
        }
        self.revoked.insert(sid, notice);
    }
}

struct TcpClientEntry {
    stream: TcpStream,
    closed: Arc<AtomicBool>,
}

/// Handle to the background UDP + TCP (`adb reverse`) listeners and feedback sender.
pub struct NetHandle {
    running: Arc<AtomicBool>,
    encrypted_mode: Arc<AtomicBool>,
    session_epoch: Arc<AtomicU64>,
    sessions: Arc<Mutex<SessionTable>>,
    event_tx: Sender<NetEvent>,
    feedback_tx: Sender<FeedbackEvent>,
    active_client: Arc<Mutex<Option<ClientAddr>>>,
    last_seen: Arc<Mutex<Option<Instant>>>,
    tcp_streams: Arc<Mutex<HashMap<SocketAddr, TcpClientEntry>>>,
    udp_send_socket: UdpSocket,
    dropped_packets: Arc<AtomicU64>,
    last_lightbar: Arc<Mutex<Option<[u8; 3]>>>,
    udp_local_addr: SocketAddr,
    tcp_local_addr: SocketAddr,
    threads: Vec<JoinHandle<()>>,
}

impl NetHandle {
    /// Starts the UDP and `TCP_NODELAY` listeners.
    pub fn start(config: NetConfig) -> io::Result<(Self, Receiver<NetEvent>)> {
        let running = Arc::new(AtomicBool::new(true));
        let encrypted_mode = Arc::new(AtomicBool::new(false));
        let session_epoch = Arc::new(AtomicU64::new(0));
        let sessions = Arc::new(Mutex::new(SessionTable::default()));
        let (event_tx, event_rx) = mpsc::channel::<NetEvent>();
        let (feedback_tx, feedback_rx) = mpsc::channel::<FeedbackEvent>();
        let active_client: Arc<Mutex<Option<ClientAddr>>> = Arc::new(Mutex::new(None));
        let tcp_streams: Arc<Mutex<HashMap<SocketAddr, TcpClientEntry>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let last_seen: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
        let dropped_packets = Arc::new(AtomicU64::new(0));
        let last_lightbar: Arc<Mutex<Option<[u8; 3]>>> = Arc::new(Mutex::new(None));

        let udp_socket = UdpSocket::bind(config.udp_bind)?;
        udp_socket.set_read_timeout(Some(Duration::from_millis(50)))?;
        let udp_local_addr = udp_socket.local_addr()?;
        let udp_send_socket = udp_socket.try_clone()?;
        let udp_feedback_socket = udp_socket.try_clone()?;

        let tcp_listener = TcpListener::bind(config.tcp_bind)?;
        tcp_listener.set_nonblocking(true)?;
        let tcp_local_addr = tcp_listener.local_addr()?;

        let mut threads = Vec::with_capacity(4);

        // UDP receive thread
        {
            let running = Arc::clone(&running);
            let encrypted_mode = Arc::clone(&encrypted_mode);
            let session_epoch = Arc::clone(&session_epoch);
            let sessions = Arc::clone(&sessions);
            let event_tx = event_tx.clone();
            let active_client = Arc::clone(&active_client);
            let tcp_streams = Arc::clone(&tcp_streams);
            let last_seen = Arc::clone(&last_seen);
            let dropped_packets = Arc::clone(&dropped_packets);
            let udp_notify_socket = udp_socket.try_clone()?;
            let udp_tombstone_socket = udp_socket.try_clone()?;
            let idle_reset = config.idle_timeout.max(Duration::from_secs(2));
            threads.push(thread::spawn(move || {
                let mut buf = [0u8; 4608];
                let mut guard = SequenceGuard::with_idle_reset(idle_reset);
                let mut prev_src: Option<SocketAddr> = None;
                let mut prev_epoch: u64 = session_epoch.load(Ordering::SeqCst);
                let mut prev_session_id: Option<u32> = None;
                let mut unauth_notice_cooldown: HashMap<SocketAddr, Instant> = HashMap::new();

                while running.load(Ordering::Relaxed) {
                    match udp_socket.recv_from(&mut buf) {
                        Ok((len, src)) => {
                            let cur_epoch = session_epoch.load(Ordering::SeqCst);
                            if prev_src != Some(src) || prev_epoch != cur_epoch {
                                guard.reset();
                                prev_src = Some(src);
                                prev_epoch = cur_epoch;
                                prev_session_id = None;
                            }

                            let client = ClientAddr {
                                addr: src,
                                transport: TransportKind::Udp,
                            };
                            let slice = &buf[..len];

                            if is_auth_control_packet(slice) {
                                if let Ok(msg) = parse_auth_frame(slice) {
                                    let _ = event_tx.send(NetEvent::AuthControl { msg, client });
                                }
                                continue;
                            }

                            if len >= 2 && slice[0..2] == ENC_MAGIC {
                                handle_encrypted_payload(
                                    slice,
                                    client,
                                    &sessions,
                                    &session_epoch,
                                    &mut guard,
                                    &mut prev_session_id,
                                    &active_client,
                                    &last_seen,
                                    &event_tx,
                                    &dropped_packets,
                                    &udp_tombstone_socket,
                                    &tcp_streams,
                                );
                                continue;
                            }

                            let expected_epoch = session_epoch.load(Ordering::SeqCst);
                            // In Encrypted mode, drop all unencrypted gameplay/control packets and
                            // notify streaming Free-mode clients (rate-limited) so they disconnect.
                            if encrypted_mode.load(Ordering::SeqCst) {
                                if WirePacket::parse(slice).is_ok() {
                                    let now = Instant::now();
                                    if unauth_notice_cooldown.len() >= 64 {
                                        unauth_notice_cooldown.retain(|_, ts| {
                                            now.saturating_duration_since(*ts)
                                                < Duration::from_millis(500)
                                        });
                                        if unauth_notice_cooldown.len() >= 64 {
                                            unauth_notice_cooldown.clear();
                                        }
                                    }
                                    let should_notify = unauth_notice_cooldown
                                        .get(&src)
                                        .map(|ts| {
                                            now.saturating_duration_since(*ts)
                                                >= Duration::from_millis(500)
                                        })
                                        .unwrap_or(true);
                                    if should_notify {
                                        unauth_notice_cooldown.insert(src, now);
                                        if let Ok(frame) = encode_auth_frame(&disconnect_auth_msg(
                                            SecurityMode::Encrypted,
                                            "PC switched to Encrypted mode — pairing required",
                                        )) {
                                            let _ = udp_notify_socket.send_to(&frame, src);
                                        }
                                    }
                                }
                                continue;
                            }

                            dispatch_plain_payload(
                                slice,
                                client,
                                &mut guard,
                                &encrypted_mode,
                                &session_epoch,
                                expected_epoch,
                                &active_client,
                                &last_seen,
                                &event_tx,
                                &dropped_packets,
                            );
                        }
                        Err(e) if is_transient_udp_recv_error(&e) => continue,
                        Err(_) => break,
                    }
                }
            }));
        }

        // TCP (adb reverse) accept thread — spawns a worker per stream so reconnects are never blocked
        {
            let running = Arc::clone(&running);
            let encrypted_mode = Arc::clone(&encrypted_mode);
            let session_epoch = Arc::clone(&session_epoch);
            let sessions = Arc::clone(&sessions);
            let event_tx = event_tx.clone();
            let active_client = Arc::clone(&active_client);
            let tcp_streams = Arc::clone(&tcp_streams);
            let last_seen = Arc::clone(&last_seen);
            let dropped_packets = Arc::clone(&dropped_packets);
            let udp_tombstone_socket = udp_send_socket.try_clone()?;
            threads.push(thread::spawn(move || {
                let mut client_threads: Vec<JoinHandle<()>> = Vec::new();
                while running.load(Ordering::Relaxed) {
                    client_threads.retain(|h| !h.is_finished());
                    match tcp_listener.accept() {
                        Ok((stream, src)) => {
                            let running = Arc::clone(&running);
                            let encrypted_mode = Arc::clone(&encrypted_mode);
                            let session_epoch = Arc::clone(&session_epoch);
                            let sessions = Arc::clone(&sessions);
                            let event_tx = event_tx.clone();
                            let active_client = Arc::clone(&active_client);
                            let tcp_streams = Arc::clone(&tcp_streams);
                            let last_seen = Arc::clone(&last_seen);
                            let dropped_packets = Arc::clone(&dropped_packets);
                            let udp_tombstone_socket = udp_tombstone_socket.try_clone();
                            client_threads.push(thread::spawn(move || {
                                if let Ok(udp_sock) = udp_tombstone_socket {
                                    handle_tcp_client(
                                        stream,
                                        src,
                                        running,
                                        encrypted_mode,
                                        session_epoch,
                                        sessions,
                                        event_tx,
                                        active_client,
                                        tcp_streams,
                                        last_seen,
                                        dropped_packets,
                                        udp_sock,
                                    );
                                }
                            }));
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(20));
                        }
                        Err(_) => break,
                    }
                }
                for handle in client_threads {
                    let _ = handle.join();
                }
            }));
        }

        // Idle timeout watchdog thread
        {
            let running = Arc::clone(&running);
            let active_client = Arc::clone(&active_client);
            let last_seen = Arc::clone(&last_seen);
            let event_tx = event_tx.clone();
            let timeout = config.idle_timeout;
            threads.push(thread::spawn(move || {
                while running.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(100));
                    let timed_out_client = {
                        let seen = last_seen.lock().ok().and_then(|g| *g);
                        let client = active_client.lock().ok().and_then(|g| *g);
                        match (client, seen) {
                            (Some(c), Some(ts)) if ts.elapsed() >= timeout => Some(c),
                            _ => None,
                        }
                    };
                    if let Some(c) = timed_out_client {
                        clear_if_matches(&active_client, &last_seen, &event_tx, c);
                    }
                }
            }));
        }

        // Feedback forwarder thread (rumble -> active phone client)
        {
            let running = Arc::clone(&running);
            let encrypted_mode = Arc::clone(&encrypted_mode);
            let sessions = Arc::clone(&sessions);
            let active_client = Arc::clone(&active_client);
            let tcp_streams = Arc::clone(&tcp_streams);
            let last_lightbar = Arc::clone(&last_lightbar);
            threads.push(thread::spawn(move || {
                while running.load(Ordering::Relaxed) {
                    match feedback_rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(FeedbackEvent::Rumble {
                            large_motor,
                            small_motor,
                        }) => {
                            let plain = encode_rumble(large_motor, small_motor);
                            let client = active_client.lock().ok().and_then(|g| *g);
                            let Some(c) = client else {
                                continue;
                            };

                            let wire_bytes: Vec<u8> = if encrypted_mode.load(Ordering::Relaxed) {
                                let encrypted = sessions.lock().ok().and_then(|mut table| {
                                    let sid = table.active_session_id?;
                                    let entry = table.by_id.get_mut(&sid)?;
                                    entry.cipher.encrypt_frame(DIR_PC_TO_PHONE, &plain).ok()
                                });
                                let Some(frame) = encrypted else {
                                    continue;
                                };
                                frame
                            } else {
                                plain.to_vec()
                            };

                            send_raw_bytes(&udp_feedback_socket, &tcp_streams, c, &wire_bytes);
                        }
                        Ok(FeedbackEvent::Lightbar { r, g, b }) => {
                            if let Ok(mut lb) = last_lightbar.lock() {
                                *lb = Some([r, g, b]);
                            }
                        }
                        Ok(FeedbackEvent::Led { .. }) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            }));
        }

        // Optional LAN discovery responder (best-effort if port already bound by another instance)
        if let Some(disc_port) = config.discovery_port {
            if let Ok((_, handle)) = spawn_discovery_responder_with_mode(
                disc_port,
                udp_local_addr.port(),
                Arc::clone(&running),
                Arc::clone(&encrypted_mode),
            ) {
                threads.push(handle);
            }
        }

        Ok((
            Self {
                running,
                encrypted_mode,
                session_epoch,
                sessions,
                event_tx,
                feedback_tx,
                active_client,
                last_seen,
                tcp_streams,
                udp_send_socket,
                dropped_packets,
                last_lightbar,
                udp_local_addr,
                tcp_local_addr,
                threads,
            },
            event_rx,
        ))
    }

    pub fn set_encrypted_mode(&self, enabled: bool) {
        let prev = self.encrypted_mode.swap(enabled, Ordering::SeqCst);
        if prev != enabled {
            if enabled {
                self.disconnect_all_clients(
                    "PC switched to Encrypted mode — pairing required",
                    SecurityMode::Encrypted,
                    false,
                );
            } else {
                self.disconnect_all_clients(
                    "PC switched to Free mode",
                    SecurityMode::Free,
                    true,
                );
            }
        }
    }

    /// Disconnects any active UDP or TCP client, notifies them cleanly (using encrypted
    /// framing if `was_encrypted`), shuts down open TCP streams via `Shutdown::Write`,
    /// and clears active sessions.
    pub fn disconnect_all_clients(
        &self,
        reason: &str,
        next_mode: SecurityMode,
        was_encrypted: bool,
    ) {
        let mono_now = Instant::now();
        self.session_epoch.fetch_add(1, Ordering::SeqCst);
        let plain_notice = encode_auth_frame(&disconnect_auth_msg(next_mode, reason)).ok();

        let mut per_tcp_notices: HashMap<SocketAddr, Vec<u8>> = HashMap::new();
        let mut udp_notices: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
        let mut fallback_encrypted_notice: Option<Vec<u8>> = None;

        if let Ok(mut table) = self.sessions.lock() {
            let active_sid = table.active_session_id;
            let drained_sessions: Vec<(u32, SessionEntry)> = table.by_id.drain().collect();
            table.active_session_id = None;
            if was_encrypted {
                for (sid, mut entry) in drained_sessions {
                    if let Some(plain) = plain_notice.as_deref() {
                        if let Ok(frame) = entry.cipher.encrypt_frame(DIR_PC_TO_PHONE, plain) {
                            if Some(sid) == active_sid {
                                fallback_encrypted_notice = Some(frame.clone());
                            }
                            if let Some(c) = entry.last_client {
                                match c.transport {
                                    TransportKind::Udp => udp_notices.push((c.addr, frame)),
                                    TransportKind::Tcp => {
                                        per_tcp_notices.insert(c.addr, frame);
                                    }
                                }
                            }
                        }
                    }
                    table.insert_revoked(
                        sid,
                        RevokedSessionNotice {
                            cipher: entry.cipher,
                            mode: next_mode,
                            reason: reason.to_string(),
                            revoked_at: mono_now,
                            last_notified_at: Some(mono_now),
                        },
                    );
                }
            } else {
                table.revoked.clear();
            }
        }

        let prev_active = if let Ok(mut g) = self.active_client.lock() {
            let taken = g.take();
            if let Ok(mut ts) = self.last_seen.lock() {
                *ts = None;
            }
            if taken.is_some() {
                let _ = self.event_tx.send(NetEvent::ClientDisconnected);
            }
            taken
        } else {
            None
        };

        if was_encrypted {
            for (addr, bytes) in &udp_notices {
                let _ = self.udp_send_socket.send_to(bytes, *addr);
                let _ = self.udp_send_socket.send_to(bytes, *addr);
            }
            if let Some(c) = prev_active {
                if c.transport == TransportKind::Udp
                    && !udp_notices.iter().any(|(addr, _)| *addr == c.addr)
                {
                    if let Some(bytes) = fallback_encrypted_notice.as_deref() {
                        let _ = self.udp_send_socket.send_to(bytes, c.addr);
                        let _ = self.udp_send_socket.send_to(bytes, c.addr);
                    }
                }
            }
        } else if let (Some(c), Some(bytes)) = (prev_active, plain_notice.as_deref()) {
            if c.transport == TransportKind::Udp {
                let _ = self.udp_send_socket.send_to(bytes, c.addr);
                let _ = self.udp_send_socket.send_to(bytes, c.addr);
            }
        }

        // Notify and cleanly half-close (Shutdown::Write) open TCP streams so buffered
        // disconnect frames are delivered before EOF without triggering an immediate TCP RST.
        let drained_tcp: Vec<(SocketAddr, TcpClientEntry)> = self
            .tcp_streams
            .lock()
            .map(|mut streams| streams.drain().collect())
            .unwrap_or_default();
        for (peer, mut entry) in drained_tcp {
            entry.closed.store(true, Ordering::Release);
            let notice_bytes: Option<&[u8]> = if was_encrypted {
                per_tcp_notices.get(&peer).map(|v| v.as_slice()).or_else(|| {
                    if prev_active
                        .map(|c| c.transport == TransportKind::Tcp && c.addr == peer)
                        .unwrap_or(false)
                    {
                        fallback_encrypted_notice.as_deref()
                    } else {
                        None
                    }
                })
            } else {
                plain_notice.as_deref()
            };
            if let Some(bytes) = notice_bytes {
                let _ = entry.stream.write_all(bytes);
                let _ = entry.stream.flush();
            }
            let _ = entry.stream.shutdown(Shutdown::Write);
        }
    }

    pub fn is_encrypted_mode(&self) -> bool {
        self.encrypted_mode.load(Ordering::Relaxed)
    }

    pub fn install_session(&self, cipher: SessionCipher) {
        self.install_session_for_client(cipher, None);
    }

    pub fn install_session_for_client(&self, cipher: SessionCipher, client: Option<ClientAddr>) {
        if let Ok(mut table) = self.sessions.lock() {
            let sid = cipher.session_id;
            // Remove any prior session for the same device_id so old session IDs stop immediately.
            let dev_id = cipher.device_id.clone();
            table
                .by_id
                .retain(|_, existing| existing.cipher.device_id != dev_id);
            table.revoked.remove(&sid);
            table.by_id.insert(
                sid,
                SessionEntry {
                    cipher,
                    last_client: client,
                },
            );
        }
    }

    pub fn remove_sessions_for_device(&self, device_id: &str) -> bool {
        let mono_now = Instant::now();
        self.session_epoch.fetch_add(1, Ordering::SeqCst);
        let plain_notice = encode_auth_frame(&disconnect_auth_msg(
            SecurityMode::Encrypted,
            "Device trust disabled or revoked on PC",
        ))
        .ok();

        let mut removed_active = false;
        let mut removed_clients: Vec<ClientAddr> = Vec::new();
        let mut udp_notices: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
        let mut tcp_notices: HashMap<SocketAddr, Vec<u8>> = HashMap::new();

        if let Ok(mut table) = self.sessions.lock() {
            let active_sid = table.active_session_id;
            let matching_sids: Vec<u32> = table
                .by_id
                .iter()
                .filter(|(_, entry)| entry.cipher.device_id == device_id)
                .map(|(sid, _)| *sid)
                .collect();

            for sid in matching_sids {
                let Some(mut entry) = table.by_id.remove(&sid) else {
                    continue;
                };
                if Some(sid) == active_sid {
                    removed_active = true;
                }
                if let Some(c) = entry.last_client {
                    removed_clients.push(c);
                }
                if let Some(plain) = plain_notice.as_deref() {
                    if let Ok(frame) = entry.cipher.encrypt_frame(DIR_PC_TO_PHONE, plain) {
                        if let Some(c) = entry.last_client {
                            match c.transport {
                                TransportKind::Udp => udp_notices.push((c.addr, frame)),
                                TransportKind::Tcp => {
                                    tcp_notices.insert(c.addr, frame);
                                }
                            }
                        }
                    }
                }
                table.insert_revoked(
                    sid,
                    RevokedSessionNotice {
                        cipher: entry.cipher,
                        mode: SecurityMode::Encrypted,
                        reason: "Device trust disabled or revoked on PC".to_string(),
                        revoked_at: mono_now,
                        last_notified_at: Some(mono_now),
                    },
                );
            }
            if removed_active {
                table.active_session_id = None;
            }
        }

        let prev_active_matched = if let Ok(mut g) = self.active_client.lock() {
            let matches = removed_active
                || g.map(|c| removed_clients.contains(&c)).unwrap_or(false);
            if matches {
                *g = None;
                if let Ok(mut ts) = self.last_seen.lock() {
                    *ts = None;
                }
                let _ = self.event_tx.send(NetEvent::ClientDisconnected);
            }
            matches
        } else {
            false
        };

        for (addr, bytes) in &udp_notices {
            let _ = self.udp_send_socket.send_to(bytes, *addr);
            let _ = self.udp_send_socket.send_to(bytes, *addr);
        }

        for (peer, bytes) in tcp_notices {
            let removed_entry = self
                .tcp_streams
                .lock()
                .ok()
                .and_then(|mut streams| streams.remove(&peer));
            if let Some(mut entry) = removed_entry {
                entry.closed.store(true, Ordering::Release);
                let _ = entry.stream.write_all(&bytes);
                let _ = entry.stream.flush();
                let _ = entry.stream.shutdown(Shutdown::Write);
            }
        }

        removed_active || prev_active_matched
    }

    pub fn clear_active_session(&self) -> Option<String> {
        let active_device_id = self.active_session_device_id();
        if let Ok(mut table) = self.sessions.lock() {
            if let Some(sid) = table.active_session_id.take() {
                if let Some(entry) = table.by_id.get(&sid) {
                    let dev = entry.cipher.device_id.clone();
                    if entry.cipher.duration == crate::security::TrustDuration::Once {
                        table.by_id.remove(&sid);
                    }
                    return Some(dev);
                }
            }
        }
        active_device_id
    }

    pub fn active_session_device_id(&self) -> Option<String> {
        let table = self.sessions.lock().ok()?;
        let sid = table.active_session_id?;
        table.by_id.get(&sid).map(|e| e.cipher.device_id.clone())
    }

    pub fn active_device_ids(&self) -> Vec<String> {
        let Ok(table) = self.sessions.lock() else {
            return Vec::new();
        };
        let Some(sid) = table.active_session_id else {
            return Vec::new();
        };
        table
            .by_id
            .get(&sid)
            .map(|e| vec![e.cipher.device_id.clone()])
            .unwrap_or_default()
    }

    pub fn send_to_client(&self, client: ClientAddr, bytes: &[u8]) {
        send_raw_bytes(&self.udp_send_socket, &self.tcp_streams, client, bytes);
    }

    pub fn feedback_sender(&self) -> Sender<FeedbackEvent> {
        self.feedback_tx.clone()
    }

    pub fn send_rumble(&self, large_motor: u8, small_motor: u8) {
        let _ = self.feedback_tx.send(FeedbackEvent::Rumble {
            large_motor,
            small_motor,
        });
    }

    pub fn active_client(&self) -> Option<ClientAddr> {
        self.active_client.lock().ok().and_then(|g| *g)
    }

    pub fn dropped_packets(&self) -> u64 {
        self.dropped_packets.load(Ordering::Relaxed)
    }

    pub fn last_lightbar(&self) -> Option<[u8; 3]> {
        self.last_lightbar.lock().ok().and_then(|g| *g)
    }

    pub fn udp_local_addr(&self) -> SocketAddr {
        self.udp_local_addr
    }

    pub fn tcp_local_addr(&self) -> SocketAddr {
        self.tcp_local_addr
    }

    pub fn request_stop(&self) {
        self.running.store(false, Ordering::Relaxed);
    }

    pub fn shutdown(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for NetHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn disconnect_auth_msg(mode: SecurityMode, reason: &str) -> AuthControlMsg {
    AuthControlMsg::AuthResult {
        status: "disconnected".to_string(),
        mode: match mode {
            SecurityMode::Free => "free".to_string(),
            SecurityMode::Encrypted => "encrypted".to_string(),
        },
        session_id: None,
        duration_label: None,
        expires_at_unix: None,
        reason: Some(reason.to_string()),
    }
}

fn is_auth_control_packet(buf: &[u8]) -> bool {
    buf.len() >= 6 && buf[0..2] == EXT_MAGIC && buf[2] == EXT_VERSION && buf[3] == EXT_KIND_AUTH
}

fn send_raw_bytes(
    udp_socket: &UdpSocket,
    tcp_streams: &Arc<Mutex<HashMap<SocketAddr, TcpClientEntry>>>,
    client: ClientAddr,
    bytes: &[u8],
) {
    match client.transport {
        TransportKind::Udp => {
            let _ = udp_socket.send_to(bytes, client.addr);
        }
        TransportKind::Tcp => {
            if let Ok(mut map) = tcp_streams.lock() {
                if let Some(entry) = map.get_mut(&client.addr) {
                    let _ = entry.stream.write_all(bytes);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_plain_payload(
    slice: &[u8],
    client: ClientAddr,
    guard: &mut SequenceGuard,
    encrypted_mode: &Arc<AtomicBool>,
    session_epoch: &Arc<AtomicU64>,
    expected_epoch: u64,
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    dropped_packets: &Arc<AtomicU64>,
) {
    match WirePacket::parse(slice) {
        Ok(WirePacket::Input(pkt)) => {
            if guard.accept(pkt.sequence) {
                record_plain_activity(
                    encrypted_mode,
                    session_epoch,
                    expected_epoch,
                    active_client,
                    last_seen,
                    event_tx,
                    client,
                    NetEvent::Input {
                        packet: pkt,
                        client,
                    },
                );
            } else {
                dropped_packets.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(WirePacket::Control(ctrl)) => {
            record_plain_activity(
                encrypted_mode,
                session_epoch,
                expected_epoch,
                active_client,
                last_seen,
                event_tx,
                client,
                NetEvent::Control {
                    packet: ctrl,
                    client,
                },
            );
        }
        Err(_) => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_encrypted_payload(
    frame: &[u8],
    client: ClientAddr,
    sessions: &Arc<Mutex<SessionTable>>,
    session_epoch: &Arc<AtomicU64>,
    guard: &mut SequenceGuard,
    prev_session_id: &mut Option<u32>,
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    dropped_packets: &Arc<AtomicU64>,
    udp_socket: &UdpSocket,
    tcp_streams: &Arc<Mutex<HashMap<SocketAddr, TcpClientEntry>>>,
) {
    let Ok(header) = parse_encrypted_header(frame) else {
        return;
    };
    let now = now_unix_secs();
    let mono_now = Instant::now();
    let mut tombstone_reply: Option<Vec<u8>> = None;
    let decrypted = {
        let Ok(mut table) = sessions.lock() else {
            return;
        };
        let expired = table
            .by_id
            .get(&header.session_id)
            .map(|s| s.cipher.is_expired_at(now))
            .unwrap_or(false);
        if expired {
            if let Some(mut entry) = table.by_id.remove(&header.session_id) {
                if let Ok(plain) = encode_auth_frame(&disconnect_auth_msg(
                    SecurityMode::Encrypted,
                    "Session trust expired on PC",
                )) {
                    tombstone_reply = entry.cipher.encrypt_frame(DIR_PC_TO_PHONE, &plain).ok();
                }
                table.insert_revoked(
                    header.session_id,
                    RevokedSessionNotice {
                        cipher: entry.cipher,
                        mode: SecurityMode::Encrypted,
                        reason: "Session trust expired on PC".to_string(),
                        revoked_at: mono_now,
                        last_notified_at: Some(mono_now),
                    },
                );
            }
            if table.active_session_id == Some(header.session_id) {
                table.active_session_id = None;
            }
            None
        } else if let Some(entry) = table.by_id.get_mut(&header.session_id) {
            match entry.cipher.decrypt_frame(DIR_PHONE_TO_PC, frame) {
                Ok(pt) => {
                    entry.last_client = Some(client);
                    table.active_session_id = Some(header.session_id);
                    Some((pt, session_epoch.load(Ordering::SeqCst)))
                }
                Err(_) => {
                    dropped_packets.fetch_add(1, Ordering::Relaxed);
                    return;
                }
            }
        } else {
            table.prune_revoked(mono_now);
            if let Some(revoked) = table.revoked.get_mut(&header.session_id) {
                let due = revoked
                    .last_notified_at
                    .map(|ts| mono_now.saturating_duration_since(ts) >= Duration::from_millis(500))
                    .unwrap_or(true);
                if due {
                    revoked.last_notified_at = Some(mono_now);
                    if let Ok(plain) = encode_auth_frame(&disconnect_auth_msg(
                        revoked.mode,
                        &revoked.reason,
                    )) {
                        tombstone_reply = revoked.cipher.encrypt_frame(DIR_PC_TO_PHONE, &plain).ok();
                    }
                }
            }
            None
        }
    };

    if let Some(reply_bytes) = tombstone_reply {
        send_raw_bytes(udp_socket, tcp_streams, client, &reply_bytes);
        return;
    }

    let Some((plaintext, expected_epoch)) = decrypted else {
        return;
    };
    if *prev_session_id != Some(header.session_id) {
        guard.reset();
        *prev_session_id = Some(header.session_id);
    }

    match WirePacket::parse(&plaintext) {
        Ok(WirePacket::Input(pkt)) => {
            if guard.accept(pkt.sequence) {
                record_encrypted_activity(
                    session_epoch,
                    expected_epoch,
                    header.session_id,
                    active_client,
                    last_seen,
                    event_tx,
                    client,
                    NetEvent::Input {
                        packet: pkt,
                        client,
                    },
                );
            } else {
                dropped_packets.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(WirePacket::Control(ctrl)) => {
            record_encrypted_activity(
                session_epoch,
                expected_epoch,
                header.session_id,
                active_client,
                last_seen,
                event_tx,
                client,
                NetEvent::Control {
                    packet: ctrl,
                    client,
                },
            );
        }
        Err(_) => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn record_plain_activity(
    encrypted_mode: &Arc<AtomicBool>,
    session_epoch: &Arc<AtomicU64>,
    expected_epoch: u64,
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    client: ClientAddr,
    event: NetEvent,
) {
    let Ok(mut lock) = active_client.lock() else {
        return;
    };
    if encrypted_mode.load(Ordering::SeqCst)
        || session_epoch.load(Ordering::SeqCst) != expected_epoch
    {
        return;
    }
    if let Ok(mut ts) = last_seen.lock() {
        *ts = Some(Instant::now());
    }
    if *lock != Some(client) {
        *lock = Some(client);
        let _ = event_tx.send(NetEvent::ClientConnected(client));
    }
    let _ = event_tx.send(event);
}

#[allow(clippy::too_many_arguments)]
fn record_encrypted_activity(
    session_epoch: &Arc<AtomicU64>,
    expected_epoch: u64,
    session_id: u32,
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    client: ClientAddr,
    event: NetEvent,
) {
    let Ok(mut lock) = active_client.lock() else {
        return;
    };
    if session_epoch.load(Ordering::SeqCst) != expected_epoch {
        return;
    }
    if let Ok(mut ts) = last_seen.lock() {
        *ts = Some(Instant::now());
    }
    if *lock != Some(client) {
        *lock = Some(client);
        let _ = event_tx.send(NetEvent::ClientConnected(client));
    }
    let _ = event_tx.send(NetEvent::ClientAuthenticated { session_id, client });
    let _ = event_tx.send(event);
}

fn record_activity(
    encrypted_mode: &Arc<AtomicBool>,
    session_epoch: &Arc<AtomicU64>,
    expected_epoch: u64,
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    client: ClientAddr,
) {
    let Ok(mut lock) = active_client.lock() else {
        return;
    };
    if encrypted_mode.load(Ordering::SeqCst)
        || session_epoch.load(Ordering::SeqCst) != expected_epoch
    {
        return;
    }
    if let Ok(mut ts) = last_seen.lock() {
        *ts = Some(Instant::now());
    }
    if *lock != Some(client) {
        *lock = Some(client);
        let _ = event_tx.send(NetEvent::ClientConnected(client));
    }
}

fn clear_if_matches(
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    client: ClientAddr,
) {
    if let Ok(mut lock) = active_client.lock() {
        if *lock == Some(client) {
            *lock = None;
            if let Ok(mut ts) = last_seen.lock() {
                *ts = None;
            }
            let _ = event_tx.send(NetEvent::ClientTimedOut(client));
        }
    }
}

fn is_transient_udp_recv_error(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::TimedOut
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::Interrupted
    )
}

#[allow(clippy::too_many_arguments)]
fn handle_tcp_client(
    mut stream: TcpStream,
    src: SocketAddr,
    running: Arc<AtomicBool>,
    encrypted_mode: Arc<AtomicBool>,
    session_epoch: Arc<AtomicU64>,
    sessions: Arc<Mutex<SessionTable>>,
    event_tx: Sender<NetEvent>,
    active_client: Arc<Mutex<Option<ClientAddr>>>,
    tcp_streams: Arc<Mutex<HashMap<SocketAddr, TcpClientEntry>>>,
    last_seen: Arc<Mutex<Option<Instant>>>,
    dropped_packets: Arc<AtomicU64>,
    udp_socket: UdpSocket,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let expected_epoch = session_epoch.load(Ordering::SeqCst);
    let stream_closed = Arc::new(AtomicBool::new(false));
    if let Ok(writer) = stream.try_clone() {
        if let Ok(mut map) = tcp_streams.lock() {
            map.insert(
                src,
                TcpClientEntry {
                    stream: writer,
                    closed: Arc::clone(&stream_closed),
                },
            );
        }
    }
    let client = ClientAddr {
        addr: src,
        transport: TransportKind::Tcp,
    };
    if !encrypted_mode.load(Ordering::SeqCst) {
        record_activity(
            &encrypted_mode,
            &session_epoch,
            expected_epoch,
            &active_client,
            &last_seen,
            &event_tx,
            client,
        );
    }

    let mut guard = SequenceGuard::new();
    let mut prev_session_id: Option<u32> = None;
    let mut hdr = [0u8; 2];
    let mut pkt_buf = vec![0u8; 4608];
    while running.load(Ordering::Relaxed) && !stream_closed.load(Ordering::Acquire) {
        match read_exact_or_timeout(&mut stream, &mut hdr, &running, &stream_closed) {
            Ok(true) => {
                if hdr == INPUT_MAGIC {
                    pkt_buf[0..2].copy_from_slice(&hdr);
                    match read_exact_or_timeout(
                        &mut stream,
                        &mut pkt_buf[2..INPUT_PACKET_LEN],
                        &running,
                        &stream_closed,
                    ) {
                        Ok(true) => {
                            let expected_epoch = session_epoch.load(Ordering::SeqCst);
                            if encrypted_mode.load(Ordering::SeqCst) {
                                if let Ok(frame) = encode_auth_frame(&disconnect_auth_msg(
                                    SecurityMode::Encrypted,
                                    "PC switched to Encrypted mode — pairing required",
                                )) {
                                    let _ = stream.write_all(&frame);
                                    let _ = stream.flush();
                                    let _ = stream.shutdown(Shutdown::Write);
                                }
                                break;
                            }
                            if let Ok(pkt) = InputPacket::parse(&pkt_buf[..INPUT_PACKET_LEN]) {
                                if guard.accept(pkt.sequence) {
                                    record_plain_activity(
                                        &encrypted_mode,
                                        &session_epoch,
                                        expected_epoch,
                                        &active_client,
                                        &last_seen,
                                        &event_tx,
                                        client,
                                        NetEvent::Input { packet: pkt, client },
                                    );
                                } else {
                                    dropped_packets.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                        _ => break,
                    }
                } else if hdr == EXT_MAGIC {
                    let mut ext_hdr = [0u8; 2];
                    if !matches!(
                        read_exact_or_timeout(&mut stream, &mut ext_hdr, &running, &stream_closed),
                        Ok(true)
                    ) {
                        break;
                    }
                    if ext_hdr[0] != EXT_VERSION {
                        break;
                    }
                    if ext_hdr[1] == EXT_KIND_AUTH {
                        let mut len_bytes = [0u8; 2];
                        if !matches!(
                            read_exact_or_timeout(&mut stream, &mut len_bytes, &running, &stream_closed),
                            Ok(true)
                        ) {
                            break;
                        }
                        let json_len = u16::from_le_bytes(len_bytes) as usize;
                        if json_len > MAX_AUTH_JSON_LEN {
                            break;
                        }
                        let total = 6 + json_len;
                        pkt_buf[0..2].copy_from_slice(&hdr);
                        pkt_buf[2..4].copy_from_slice(&ext_hdr);
                        pkt_buf[4..6].copy_from_slice(&len_bytes);
                        if !matches!(
                            read_exact_or_timeout(
                                &mut stream,
                                &mut pkt_buf[6..total],
                                &running,
                                &stream_closed,
                            ),
                            Ok(true)
                        ) {
                            break;
                        }
                        if let Ok(msg) = parse_auth_frame(&pkt_buf[..total]) {
                            let _ = event_tx.send(NetEvent::AuthControl { msg, client });
                        }
                    } else {
                        let Some(payload_len) = ext_payload_len(ext_hdr[1]) else {
                            break;
                        };
                        let total = 4 + payload_len;
                        if total > pkt_buf.len() {
                            break;
                        }
                        pkt_buf[0..2].copy_from_slice(&hdr);
                        pkt_buf[2..4].copy_from_slice(&ext_hdr);
                        if !matches!(
                            read_exact_or_timeout(
                                &mut stream,
                                &mut pkt_buf[4..total],
                                &running,
                                &stream_closed,
                            ),
                            Ok(true)
                        ) {
                            break;
                        }
                        let expected_epoch = session_epoch.load(Ordering::SeqCst);
                        if encrypted_mode.load(Ordering::SeqCst) {
                            if let Ok(frame) = encode_auth_frame(&disconnect_auth_msg(
                                SecurityMode::Encrypted,
                                "PC switched to Encrypted mode — pairing required",
                            )) {
                                let _ = stream.write_all(&frame);
                                let _ = stream.flush();
                                let _ = stream.shutdown(Shutdown::Write);
                            }
                            break;
                        }
                        if let Ok(WirePacket::Control(ctrl)) = WirePacket::parse(&pkt_buf[..total])
                        {
                            record_plain_activity(
                                &encrypted_mode,
                                &session_epoch,
                                expected_epoch,
                                &active_client,
                                &last_seen,
                                &event_tx,
                                client,
                                NetEvent::Control {
                                    packet: ctrl,
                                    client,
                                },
                            );
                        }
                    }
                } else if hdr == ENC_MAGIC {
                    pkt_buf[0..2].copy_from_slice(&hdr);
                    if !matches!(
                        read_exact_or_timeout(
                            &mut stream,
                            &mut pkt_buf[2..ENC_HEADER_LEN],
                            &running,
                            &stream_closed,
                        ),
                        Ok(true)
                    ) {
                        break;
                    }
                    let cipher_len = u16::from_le_bytes([pkt_buf[14], pkt_buf[15]]) as usize;
                    let total = ENC_HEADER_LEN + cipher_len;
                    if cipher_len < AES_GCM_TAG_LEN || total > pkt_buf.len() {
                        break;
                    }
                    if !matches!(
                        read_exact_or_timeout(
                            &mut stream,
                            &mut pkt_buf[ENC_HEADER_LEN..total],
                            &running,
                            &stream_closed,
                        ),
                        Ok(true)
                    ) {
                        break;
                    }
                    handle_encrypted_payload(
                        &pkt_buf[..total],
                        client,
                        &sessions,
                        &session_epoch,
                        &mut guard,
                        &mut prev_session_id,
                        &active_client,
                        &last_seen,
                        &event_tx,
                        &dropped_packets,
                        &udp_socket,
                        &tcp_streams,
                    );
                } else {
                    break;
                }
            }
            Ok(false) => break,
            Err(_) => break,
        }
    }

    if let Ok(mut map) = tcp_streams.lock() {
        let should_remove = map
            .get(&src)
            .map(|e| Arc::ptr_eq(&e.closed, &stream_closed))
            .unwrap_or(false);
        if should_remove {
            map.remove(&src);
        }
    }
    clear_if_matches(&active_client, &last_seen, &event_tx, client);
}

fn read_exact_or_timeout(
    stream: &mut TcpStream,
    buf: &mut [u8],
    running: &AtomicBool,
    stream_closed: &AtomicBool,
) -> io::Result<bool> {
    let mut offset = 0;
    while offset < buf.len() {
        if !running.load(Ordering::Relaxed) || stream_closed.load(Ordering::Acquire) {
            return Ok(false);
        }
        match stream.read(&mut buf[offset..]) {
            Ok(0) => return Ok(false),
            Ok(n) => offset += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut => {
                continue;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn record_activity_ignores_stale_epoch_or_encrypted_mode() {
        let encrypted_mode = Arc::new(AtomicBool::new(false));
        let session_epoch = Arc::new(AtomicU64::new(1));
        let active_client: Arc<Mutex<Option<ClientAddr>>> = Arc::new(Mutex::new(None));
        let last_seen: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let client = ClientAddr {
            addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 51000),
            transport: TransportKind::Tcp,
        };

        // Stale epoch must not record active_client or emit ClientConnected
        record_activity(&encrypted_mode, &session_epoch, 0, &active_client, &last_seen, &tx, client);
        assert!(active_client.lock().unwrap().is_none());
        assert!(last_seen.lock().unwrap().is_none());
        assert!(rx.try_recv().is_err());

        // Encrypted mode must not record active_client or emit ClientConnected
        encrypted_mode.store(true, Ordering::SeqCst);
        record_activity(&encrypted_mode, &session_epoch, 1, &active_client, &last_seen, &tx, client);
        assert!(active_client.lock().unwrap().is_none());
        assert!(rx.try_recv().is_err());

        // Free mode with matching epoch records active_client cleanly
        encrypted_mode.store(false, Ordering::SeqCst);
        record_activity(&encrypted_mode, &session_epoch, 1, &active_client, &last_seen, &tx, client);
        assert_eq!(*active_client.lock().unwrap(), Some(client));
        assert!(last_seen.lock().unwrap().is_some());
        assert!(matches!(rx.try_recv(), Ok(NetEvent::ClientConnected(c)) if c == client));
    }
}
