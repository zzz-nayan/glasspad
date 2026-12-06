use std::io;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const DISCOVERY_PORT: u16 = 5556;
pub const DISCOVERY_QUERY: &[u8] = b"GLASSPAD_DISCOVER";

/// Detects the PC's active LAN IPv4 address by opening a non-connecting UDP socket
/// toward a public route and reading the chosen local interface address.
pub fn detect_lan_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

pub fn host_display_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Glasspad-PC".to_string())
}

/// Spawns a lightweight UDP responder on `0.0.0.0:<discovery_port>` that replies to
/// `GLASSPAD_DISCOVER` broadcasts with `GLASSPAD|<host_name>|<game_port>`.
pub fn spawn_discovery_responder(
    discovery_port: u16,
    game_port: u16,
    running: Arc<AtomicBool>,
) -> io::Result<(u16, JoinHandle<()>)> {
    spawn_discovery_responder_internal(discovery_port, game_port, running, None)
}

/// Spawns a UDP discovery responder that dynamically advertises `free` or `encrypted`
/// security mode (`GLASSPAD|<host_name>|<game_port>|<mode>`).
pub fn spawn_discovery_responder_with_mode(
    discovery_port: u16,
    game_port: u16,
    running: Arc<AtomicBool>,
    encrypted_mode: Arc<AtomicBool>,
) -> io::Result<(u16, JoinHandle<()>)> {
    spawn_discovery_responder_internal(discovery_port, game_port, running, Some(encrypted_mode))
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

fn spawn_discovery_responder_internal(
    discovery_port: u16,
    game_port: u16,
    running: Arc<AtomicBool>,
    encrypted_mode: Option<Arc<AtomicBool>>,
) -> io::Result<(u16, JoinHandle<()>)> {
    let socket = UdpSocket::bind(("0.0.0.0", discovery_port))?;
    socket.set_read_timeout(Some(Duration::from_millis(100)))?;
    let bound_port = socket.local_addr()?.port();
    let host_name = host_display_name();

    let handle = thread::spawn(move || {
        let mut buf = [0u8; 64];
        while running.load(Ordering::Relaxed) {
            match socket.recv_from(&mut buf) {
                Ok((len, src)) => {
                    let payload = buf[..len].trim_ascii();
                    if payload == DISCOVERY_QUERY {
                        let reply = match &encrypted_mode {
                            Some(flag) => {
                                let mode = if flag.load(Ordering::Relaxed) {
                                    "encrypted"
                                } else {
                                    "free"
                                };
                                format!("GLASSPAD|{host_name}|{game_port}|{mode}")
                            }
                            None => format!("GLASSPAD|{host_name}|{game_port}"),
                        };
                        let _ = socket.send_to(reply.as_bytes(), src);
                    }
                }
                Err(e) if is_transient_udp_recv_error(&e) => continue,
                Err(_) => break,
            }
        }
    });

    Ok((bound_port, handle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_responder_replies_with_host_and_port() {
        let running = Arc::new(AtomicBool::new(true));
        let (disc_port, handle) =
            spawn_discovery_responder(0, 5555, Arc::clone(&running)).expect("bind discovery");

        let client = UdpSocket::bind("127.0.0.1:0").expect("bind client");
        client.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        client
            .send_to(DISCOVERY_QUERY, ("127.0.0.1", disc_port))
            .expect("send query");

        let mut buf = [0u8; 128];
        let (n, _) = client.recv_from(&mut buf).expect("recv reply");
        let text = std::str::from_utf8(&buf[..n]).expect("utf8");
        assert!(text.starts_with("GLASSPAD|"));
        assert!(text.ends_with("|5555"));

        running.store(false, Ordering::Relaxed);
        let _ = handle.join();
    }

    #[test]
    fn discovery_responder_with_mode_advertises_free_and_encrypted_live() {
        let running = Arc::new(AtomicBool::new(true));
        let encrypted = Arc::new(AtomicBool::new(false));
        let (disc_port, handle) = spawn_discovery_responder_with_mode(
            0,
            5555,
            Arc::clone(&running),
            Arc::clone(&encrypted),
        )
        .expect("bind discovery");

        let client = UdpSocket::bind("127.0.0.1:0").expect("bind client");
        client.set_read_timeout(Some(Duration::from_secs(1))).unwrap();

        let mut buf = [0u8; 128];
        client
            .send_to(DISCOVERY_QUERY, ("127.0.0.1", disc_port))
            .unwrap();
        let (n, _) = client.recv_from(&mut buf).unwrap();
        let text_free = std::str::from_utf8(&buf[..n]).unwrap();
        assert!(text_free.ends_with("|5555|free"), "got {text_free}");

        encrypted.store(true, Ordering::Relaxed);
        client
            .send_to(DISCOVERY_QUERY, ("127.0.0.1", disc_port))
            .unwrap();
        let (n, _) = client.recv_from(&mut buf).unwrap();
        let text_enc = std::str::from_utf8(&buf[..n]).unwrap();
        assert!(text_enc.ends_with("|5555|encrypted"), "got {text_enc}");

        running.store(false, Ordering::Relaxed);
        let _ = handle.join();
    }
}
