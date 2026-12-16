// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

async fn reaches(port: u16, ip: IpAddr) -> bool {
    tokio::net::TcpStream::connect((ip, port)).await.is_ok()
}

#[tokio::test]
async fn an_ipv4_address_is_listened_on() {
    let listener = bind(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(reaches(port, Ipv4Addr::LOCALHOST.into()).await);
    let (_, peer) = listener.accept().await.unwrap();
    assert!(peer.ip().is_loopback());
}

/// `::` answers over IPv6 and IPv4 alike. A machine with no IPv6 loopback
/// cannot show it and is skipped.
#[tokio::test]
async fn the_unspecified_ipv6_address_is_dual_stack() {
    let Ok(listener) = bind(SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0))) else {
        return;
    };
    let port = listener.local_addr().unwrap().port();
    assert!(reaches(port, Ipv4Addr::LOCALHOST.into()).await);
    assert!(reaches(port, Ipv6Addr::LOCALHOST.into()).await);
}

#[tokio::test]
async fn a_taken_port_is_an_error() {
    let first = bind(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
    let port = first.local_addr().unwrap().port();
    let again = bind(SocketAddr::from(([127, 0, 0, 1], port)));
    assert!(again.is_err());
}
