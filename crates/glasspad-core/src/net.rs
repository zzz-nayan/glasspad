use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::protocol::{encode_rumble, InputPacket, SequenceGuard, INPUT_PACKET_LEN};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    Udp,
    Tcp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAddr {
    pub addr: SocketAddr,
    pub transport: TransportKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RumblePacket {
    pub large_motor: u8,
    pub small_motor: u8,
}

#[derive(Debug, Clone)]
pub struct NetConfig {
    pub udp_port: u16,
    pub tcp_port: u16,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            udp_port: 5555,
            tcp_port: 5555,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ReceivedInput {
    pub packet: InputPacket,
    pub client: ClientAddr,
}

/// Handle to the background UDP + TCP (`adb reverse`) listener threads.
pub struct NetHandle {
    running: Arc<AtomicBool>,
    rumble_tx: Sender<RumblePacket>,
    active_client: Arc<Mutex<Option<ClientAddr>>>,
    threads: Vec<JoinHandle<()>>,
}

impl NetHandle {
    /// Starts the UDP (`0.0.0.0:<udp_port>`) and TCP (`127.0.0.1:<tcp_port>`) listeners.
    pub fn start(config: NetConfig) -> io::Result<(Self, Receiver<ReceivedInput>)> {
        let running = Arc::new(AtomicBool::new(true));
        let (input_tx, input_rx) = mpsc::channel::<ReceivedInput>();
        let (rumble_tx, rumble_rx) = mpsc::channel::<RumblePacket>();
        let active_client: Arc<Mutex<Option<ClientAddr>>> = Arc::new(Mutex::new(None));
        let active_tcp_stream: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(None));

        let udp_socket = UdpSocket::bind(("0.0.0.0", config.udp_port))?;
        udp_socket.set_read_timeout(Some(Duration::from_millis(100)))?;
        let udp_send_socket = udp_socket.try_clone()?;

        let tcp_listener = TcpListener::bind(("127.0.0.1", config.tcp_port))?;
        tcp_listener.set_nonblocking(true)?;

        let mut threads = Vec::with_capacity(3);

        // UDP receive thread
        {
            let running = Arc::clone(&running);
            let input_tx = input_tx.clone();
            let active_client = Arc::clone(&active_client);
            threads.push(thread::spawn(move || {
                let mut buf = [0u8; 64];
                let mut guard = SequenceGuard::new();
                while running.load(Ordering::Relaxed) {
                    match udp_socket.recv_from(&mut buf) {
                        Ok((len, src)) => {
                            if let Ok(pkt) = InputPacket::parse(&buf[..len]) {
                                if guard.accept(pkt.sequence) {
                                    let client = ClientAddr {
                                        addr: src,
                                        transport: TransportKind::Udp,
                                    };
                                    if let Ok(mut lock) = active_client.lock() {
                                        *lock = Some(client);
                                    }
                                    let _ = input_tx.send(ReceivedInput { packet: pkt, client });
                                }
                            }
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
            let input_tx = input_tx.clone();
            let active_client = Arc::clone(&active_client);
            let active_tcp_stream = Arc::clone(&active_tcp_stream);
            threads.push(thread::spawn(move || {
                while running.load(Ordering::Relaxed) {
                    match tcp_listener.accept() {
                        Ok((mut stream, src)) => {
                            let _ = stream.set_nodelay(true);
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
                            if let Ok(writer) = stream.try_clone() {
                                if let Ok(mut lock) = active_tcp_stream.lock() {
                                    *lock = Some(writer);
                                }
                            }
                            let client = ClientAddr {
                                addr: src,
                                transport: TransportKind::Tcp,
                            };
                            if let Ok(mut lock) = active_client.lock() {
                                *lock = Some(client);
                            }

                            let mut guard = SequenceGuard::new();
                            let mut buf = [0u8; INPUT_PACKET_LEN];
                            while running.load(Ordering::Relaxed) {
                                match stream.read_exact(&mut buf) {
                                    Ok(()) => {
                                        if let Ok(pkt) = InputPacket::parse(&buf) {
                                            if guard.accept(pkt.sequence) {
                                                let _ = input_tx
                                                    .send(ReceivedInput { packet: pkt, client });
                                            }
                                        }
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
                            if let Ok(mut lock) = active_tcp_stream.lock() {
                                *lock = None;
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => break,
                    }
                }
            }));
        }

        // Rumble forwarder thread
        {
            let running = Arc::clone(&running);
            let active_client = Arc::clone(&active_client);
            let active_tcp_stream = Arc::clone(&active_tcp_stream);
            threads.push(thread::spawn(move || {
                while running.load(Ordering::Relaxed) {
                    match rumble_rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(rumble) => {
                            let bytes = encode_rumble(rumble.large_motor, rumble.small_motor);
                            let client = active_client.lock().ok().and_then(|g| *g);
                            if let Some(c) = client {
                                match c.transport {
                                    TransportKind::Udp => {
                                        let _ = udp_send_socket.send_to(&bytes, c.addr);
                                    }
                                    TransportKind::Tcp => {
                                        if let Ok(mut lock) = active_tcp_stream.lock() {
                                            if let Some(stream) = lock.as_mut() {
                                                let _ = stream.write_all(&bytes);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            }));
        }

        Ok((
            Self {
                running,
                rumble_tx,
                active_client,
                threads,
            },
            input_rx,
        ))
    }

    pub fn send_rumble(&self, large_motor: u8, small_motor: u8) {
        let _ = self.rumble_tx.send(RumblePacket {
            large_motor,
            small_motor,
        });
    }

    pub fn active_client(&self) -> Option<ClientAddr> {
        self.active_client.lock().ok().and_then(|g| *g)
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
