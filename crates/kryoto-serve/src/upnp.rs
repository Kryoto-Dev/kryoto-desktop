//! Port forwarding on the router (UPnP IGD), only when the keeper (or the
//! sharing player) turns it on, and the two addresses the port-forwarding help names: this PC's on
//! the home network and the router's. Nothing here leaves the home network.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

/// This PC's address on the home network: the one the system would send
/// from (a UDP socket "connected" to an outside documentation address sends nothing).
pub fn local_ip() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// What a forwarding gave: the router's outside address and its own.
pub struct Mapped {
    pub external_ip: IpAddr,
    pub gateway: IpAddr,
}

/// Ask the router to forward `port` (TCP) to this PC for an hour (renewed by
/// the caller). `description` is what the router's page lists it as
/// ("Kryoto Node", "Kryoto Desktop sharing").
pub async fn map(port: u16, description: &str) -> Result<Mapped, String> {
    use igd_next::aio::tokio::search_gateway;
    use igd_next::{PortMappingProtocol, SearchOptions};
    let gw = search_gateway(SearchOptions { timeout: Some(Duration::from_secs(5)), ..SearchOptions::default() }).await.map_err(|e| format!("No router answered UPnP ({e})."))?;
    let local = local_ip().ok_or("This PC has no address on the home network.")?;
    let external_ip = gw.get_external_ip().await.map_err(|e| format!("The router did not give its address ({e})."))?;
    gw.add_port(PortMappingProtocol::TCP, port, SocketAddr::new(local, port), 3600, description).await.map_err(|e| format!("The router refused to forward the port ({e})."))?;
    Ok(Mapped { external_ip, gateway: gw.addr.ip() })
}

/// Take the forwarding away again (on quit, or when the keeper turns UPnP off).
pub async fn unmap(port: u16) {
    use igd_next::aio::tokio::search_gateway;
    use igd_next::{PortMappingProtocol, SearchOptions};
    if let Ok(gw) = search_gateway(SearchOptions { timeout: Some(Duration::from_secs(3)), ..SearchOptions::default() }).await {
        let _ = gw.remove_port(PortMappingProtocol::TCP, port).await;
    }
}
