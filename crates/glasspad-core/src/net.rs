use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::backend::FeedbackEvent;
use crate::discovery::{spawn_discovery_responder, DISCOVERY_PORT};
use crate::protocol::{
    encode_rumble, ext_payload_len, parse_auth_frame, AuthControlMsg, ControlPacket, InputPacket,
    SequenceGuard, WirePacket, EXT_KIND_AUTH, EXT_MAGIC, EXT_VERSION, INPUT_MAGIC,
    INPUT_PACKET_LEN, MAX_AUTH_JSON_LEN,
};
use crate::security::{
    now_unix_secs, parse_encrypted_header, SessionCipher, AES_GCM_TAG_LEN, DIR_PC_TO_PHONE,
    DIR_PHONE_TO_PC, ENC_HEADER_LEN, ENC_MAGIC,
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
}

#[derive(Default)]
struct SessionTable {
    by_id: HashMap<u32, SessionCipher>,
    active_session_id: Option<u32>,
}

/// Handle to the background UDP + TCP (`adb reverse`) listeners and feedback sender.
pub struct NetHandle {
    running: Arc<AtomicBool>,
    encrypted_mode: Arc<AtomicBool>,
    sessions: Arc<Mutex<SessionTable>>,
    feedback_tx: Sender<FeedbackEvent>,
    active_client: Arc<Mutex<Option<ClientAddr>>>,
    last_seen: Arc<Mutex<Option<Instant>>>,
    tcp_streams: Arc<Mutex<HashMap<SocketAddr, TcpStream>>>,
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
        let sessions = Arc::new(Mutex::new(SessionTable::default()));
        let (event_tx, event_rx) = mpsc::channel::<NetEvent>();
        let (feedback_tx, feedback_rx) = mpsc::channel::<FeedbackEvent>();
        let active_client: Arc<Mutex<Option<ClientAddr>>> = Arc::new(Mutex::new(None));
        let tcp_streams: Arc<Mutex<HashMap<SocketAddr, TcpStream>>> =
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
            let sessions = Arc::clone(&sessions);
            let event_tx = event_tx.clone();
            let active_client = Arc::clone(&active_client);
            let last_seen = Arc::clone(&last_seen);
            let dropped_packets = Arc::clone(&dropped_packets);
            let idle_reset = config.idle_timeout.max(Duration::from_secs(2));
            threads.push(thread::spawn(move || {
                let mut buf = [0u8; 4608];
                let mut guard = SequenceGuard::with_idle_reset(idle_reset);
                let mut prev_src: Option<SocketAddr> = None;

                while running.load(Ordering::Relaxed) {
                    match udp_socket.recv_from(&mut buf) {
                        Ok((len, src)) => {
                            if prev_src != Some(src) {
                                guard.reset();
                                prev_src = Some(src);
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
                                    &mut guard,
                                    &active_client,
                                    &last_seen,
                                    &event_tx,
                                    &dropped_packets,
                                );
                                continue;
                            }

                            // In Encrypted mode, drop all unencrypted gameplay/control packets.
                            if encrypted_mode.load(Ordering::Relaxed) {
                                continue;
                            }

                            dispatch_plain_payload(
                                slice,
                                client,
                                &mut guard,
                                &active_client,
                                &last_seen,
                                &event_tx,
                                &dropped_packets,
                            );
                        }
                        Err(e)
                            if e.kind() == io::ErrorKind::WouldBlock
                                || e.kind() == io::ErrorKind::TimedOut =>
                        {
                            continue;
                        }
                        Err(_) => break,
                    }
                }
            }));
        }

        // TCP (adb reverse) accept + read thread
        {
            let running = Arc::clone(&running);
            let encrypted_mode = Arc::clone(&encrypted_mode);
            let sessions = Arc::clone(&sessions);
            let event_tx = event_tx.clone();
            let active_client = Arc::clone(&active_client);
            let tcp_streams = Arc::clone(&tcp_streams);
            let last_seen = Arc::clone(&last_seen);
            let dropped_packets = Arc::clone(&dropped_packets);
            threads.push(thread::spawn(move || {
                while running.load(Ordering::Relaxed) {
                    match tcp_listener.accept() {
                        Ok((mut stream, src)) => {
                            let _ = stream.set_nodelay(true);
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                            if let Ok(writer) = stream.try_clone() {
                                if let Ok(mut map) = tcp_streams.lock() {
                                    map.insert(src, writer);
                                }
                            }
                            let client = ClientAddr {
                                addr: src,
                                transport: TransportKind::Tcp,
                            };
                            if !encrypted_mode.load(Ordering::Relaxed) {
                                record_activity(&active_client, &last_seen, &event_tx, client);
                            }

                            let mut guard = SequenceGuard::new();
                            let mut hdr = [0u8; 2];
                            let mut pkt_buf = vec![0u8; 4608];
                            while running.load(Ordering::Relaxed) {
                                match read_exact_or_timeout(&mut stream, &mut hdr, &running) {
                                    Ok(true) => {
                                        if hdr == INPUT_MAGIC {
                                            pkt_buf[0..2].copy_from_slice(&hdr);
                                            match read_exact_or_timeout(
                                                &mut stream,
                                                &mut pkt_buf[2..INPUT_PACKET_LEN],
                                                &running,
                                            ) {
                                                Ok(true) => {
                                                    if encrypted_mode.load(Ordering::Relaxed) {
                                                        continue;
                                                    }
                                                    if let Ok(pkt) =
                                                        InputPacket::parse(&pkt_buf[..INPUT_PACKET_LEN])
                                                    {
                                                        if guard.accept(pkt.sequence) {
                                                            record_activity(
                                                                &active_client,
                                                                &last_seen,
                                                                &event_tx,
                                                                client,
                                                            );
                                                            let _ = event_tx.send(NetEvent::Input {
                                                                packet: pkt,
                                                                client,
                                                            });
                                                        } else {
                                                            dropped_packets
                                                                .fetch_add(1, Ordering::Relaxed);
                                                        }
                                                    }
                                                }
                                                _ => break,
                                            }
                                        } else if hdr == EXT_MAGIC {
                                            let mut ext_hdr = [0u8; 2];
                                            if !matches!(
                                                read_exact_or_timeout(
                                                    &mut stream,
                                                    &mut ext_hdr,
                                                    &running
                                                ),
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
                                                    read_exact_or_timeout(
                                                        &mut stream,
                                                        &mut len_bytes,
                                                        &running
                                                    ),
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
                                                        &running
                                                    ),
                                                    Ok(true)
                                                ) {
                                                    break;
                                                }
                                                if let Ok(msg) = parse_auth_frame(&pkt_buf[..total]) {
                                                    let _ = event_tx.send(NetEvent::AuthControl {
                                                        msg,
                                                        client,
                                                    });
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
                                                        &running
                                                    ),
                                                    Ok(true)
                                                ) {
                                                    break;
                                                }
                                                if encrypted_mode.load(Ordering::Relaxed) {
                                                    continue;
                                                }
                                                if let Ok(WirePacket::Control(ctrl)) =
                                                    WirePacket::parse(&pkt_buf[..total])
                                                {
                                                    record_activity(
                                                        &active_client,
                                                        &last_seen,
                                                        &event_tx,
                                                        client,
                                                    );
                                                    let _ = event_tx.send(NetEvent::Control {
                                                        packet: ctrl,
                                                        client,
                                                    });
                                                }
                                            }
                                        } else if hdr == ENC_MAGIC {
                                            pkt_buf[0..2].copy_from_slice(&hdr);
                                            if !matches!(
                                                read_exact_or_timeout(
                                                    &mut stream,
                                                    &mut pkt_buf[2..ENC_HEADER_LEN],
                                                    &running
                                                ),
                                                Ok(true)
                                            ) {
                                                break;
                                            }
                                            let cipher_len =
                                                u16::from_le_bytes([pkt_buf[14], pkt_buf[15]])
                                                    as usize;
                                            let total = ENC_HEADER_LEN + cipher_len;
                                            if cipher_len < AES_GCM_TAG_LEN || total > pkt_buf.len()
                                            {
                                                break;
                                            }
                                            if !matches!(
                                                read_exact_or_timeout(
                                                    &mut stream,
                                                    &mut pkt_buf[ENC_HEADER_LEN..total],
                                                    &running
                                                ),
                                                Ok(true)
                                            ) {
                                                break;
                                            }
                                            handle_encrypted_payload(
                                                &pkt_buf[..total],
                                                client,
                                                &sessions,
                                                &mut guard,
                                                &active_client,
                                                &last_seen,
                                                &event_tx,
                                                &dropped_packets,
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
                                map.remove(&src);
                            }
                            clear_if_matches(&active_client, &last_seen, &event_tx, client);
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(20));
                        }
                        Err(_) => break,
                    }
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
                                    let cipher = table.by_id.get_mut(&sid)?;
                                    cipher.encrypt_frame(DIR_PC_TO_PHONE, &plain).ok()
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
            if let Ok((_, handle)) =
                spawn_discovery_responder(disc_port, udp_local_addr.port(), Arc::clone(&running))
            {
                threads.push(handle);
            }
        }

        Ok((
            Self {
                running,
                encrypted_mode,
                sessions,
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
        self.encrypted_mode.store(enabled, Ordering::Relaxed);
        if !enabled {
            if let Ok(mut table) = self.sessions.lock() {
                table.by_id.clear();
                table.active_session_id = None;
            }
        } else {
            // Force active unauthenticated client to clear when tightening into Encrypted mode.
            if let Ok(mut client_lock) = self.active_client.lock() {
                *client_lock = None;
            }
            if let Ok(mut ts) = self.last_seen.lock() {
                *ts = None;
            }
        }
    }

    pub fn is_encrypted_mode(&self) -> bool {
        self.encrypted_mode.load(Ordering::Relaxed)
    }

    pub fn install_session(&self, cipher: SessionCipher) {
        if let Ok(mut table) = self.sessions.lock() {
            let sid = cipher.session_id;
            // Remove any prior session for the same device_id so old session IDs stop immediately.
            let dev_id = cipher.device_id.clone();
            table.by_id.retain(|_, existing| existing.device_id != dev_id);
            table.by_id.insert(sid, cipher);
        }
    }

    pub fn remove_sessions_for_device(&self, device_id: &str) -> bool {
        let mut removed_active = false;
        if let Ok(mut table) = self.sessions.lock() {
            let active_sid = table.active_session_id;
            table.by_id.retain(|sid, cipher| {
                let drop_it = cipher.device_id == device_id;
                if drop_it && Some(*sid) == active_sid {
                    removed_active = true;
                }
                !drop_it
            });
            if removed_active {
                table.active_session_id = None;
            }
        }
        if removed_active {
            if let Ok(mut client_lock) = self.active_client.lock() {
                *client_lock = None;
            }
            if let Ok(mut ts) = self.last_seen.lock() {
                *ts = None;
            }
        }
        removed_active
    }

    pub fn clear_active_session(&self) -> Option<String> {
        let active_device_id = self.active_session_device_id();
        if let Ok(mut table) = self.sessions.lock() {
            if let Some(sid) = table.active_session_id.take() {
                if let Some(c) = table.by_id.get(&sid) {
                    let dev = c.device_id.clone();
                    if c.duration == crate::security::TrustDuration::Once {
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
        table.by_id.get(&sid).map(|c| c.device_id.clone())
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
            .map(|c| vec![c.device_id.clone()])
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

fn is_auth_control_packet(buf: &[u8]) -> bool {
    buf.len() >= 6 && buf[0..2] == EXT_MAGIC && buf[2] == EXT_VERSION && buf[3] == EXT_KIND_AUTH
}

fn send_raw_bytes(
    udp_socket: &UdpSocket,
    tcp_streams: &Arc<Mutex<HashMap<SocketAddr, TcpStream>>>,
    client: ClientAddr,
    bytes: &[u8],
) {
    match client.transport {
        TransportKind::Udp => {
            let _ = udp_socket.send_to(bytes, client.addr);
        }
        TransportKind::Tcp => {
            if let Ok(mut map) = tcp_streams.lock() {
                if let Some(stream) = map.get_mut(&client.addr) {
                    let _ = stream.write_all(bytes);
                }
            }
        }
    }
}

fn dispatch_plain_payload(
    slice: &[u8],
    client: ClientAddr,
    guard: &mut SequenceGuard,
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    dropped_packets: &Arc<AtomicU64>,
) {
    match WirePacket::parse(slice) {
        Ok(WirePacket::Input(pkt)) => {
            if guard.accept(pkt.sequence) {
                record_activity(active_client, last_seen, event_tx, client);
                let _ = event_tx.send(NetEvent::Input {
                    packet: pkt,
                    client,
                });
            } else {
                dropped_packets.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(WirePacket::Control(ctrl)) => {
            record_activity(active_client, last_seen, event_tx, client);
            let _ = event_tx.send(NetEvent::Control {
                packet: ctrl,
                client,
            });
        }
        Err(_) => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_encrypted_payload(
    frame: &[u8],
    client: ClientAddr,
    sessions: &Arc<Mutex<SessionTable>>,
    guard: &mut SequenceGuard,
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    dropped_packets: &Arc<AtomicU64>,
) {
    let Ok(header) = parse_encrypted_header(frame) else {
        return;
    };
    let now = now_unix_secs();
    let plaintext = {
        let Ok(mut table) = sessions.lock() else {
            return;
        };
        let expired = table
            .by_id
            .get(&header.session_id)
            .map(|s| s.is_expired_at(now))
            .unwrap_or(false);
        if expired {
            table.by_id.remove(&header.session_id);
            if table.active_session_id == Some(header.session_id) {
                table.active_session_id = None;
            }
            return;
        }
        let Some(cipher) = table.by_id.get_mut(&header.session_id) else {
            return;
        };
        match cipher.decrypt_frame(DIR_PHONE_TO_PC, frame) {
            Ok(pt) => {
                table.active_session_id = Some(header.session_id);
                pt
            }
            Err(_) => {
                dropped_packets.fetch_add(1, Ordering::Relaxed);
                return;
            }
        }
    };

    let _ = event_tx.send(NetEvent::ClientAuthenticated {
        session_id: header.session_id,
        client,
    });
    dispatch_plain_payload(
        &plaintext,
        client,
        guard,
        active_client,
        last_seen,
        event_tx,
        dropped_packets,
    );
}

fn record_activity(
    active_client: &Arc<Mutex<Option<ClientAddr>>>,
    last_seen: &Arc<Mutex<Option<Instant>>>,
    event_tx: &Sender<NetEvent>,
    client: ClientAddr,
) {
    if let Ok(mut ts) = last_seen.lock() {
        *ts = Some(Instant::now());
    }
    if let Ok(mut lock) = active_client.lock() {
        if *lock != Some(client) {
            *lock = Some(client);
            let _ = event_tx.send(NetEvent::ClientConnected(client));
        }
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

fn read_exact_or_timeout(
    stream: &mut TcpStream,
    buf: &mut [u8],
    running: &AtomicBool,
) -> io::Result<bool> {
    let mut offset = 0;
    while offset < buf.len() {
        if !running.load(Ordering::Relaxed) {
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
