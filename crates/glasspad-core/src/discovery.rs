use std::net::{IpAddr, Ipv4Addr, UdpSocket};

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
