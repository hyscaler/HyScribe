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
    let serving = handle(&listener).unwrap();
    let (_, peer) = serving.accept().await.unwrap();
    assert!(peer.ip().is_loopback());
}

/// A handle shares its listener's socket and queue: a connection that came
/// while no handle was alive waits for the next one, so handing a socket
/// from one server to another answers it instead of refusing it.
#[tokio::test]
async fn a_handle_keeps_the_queue_of_the_listener_it_came_from() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = bind(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(handle(&listener).unwrap());
    let mut client = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    client.write_all(b"hello").await.unwrap();
    let serving = handle(&listener).unwrap();
    let (mut accepted, _) = serving.accept().await.unwrap();
    let mut sent = [0; 5];
    accepted.read_exact(&mut sent).await.unwrap();
    assert_eq!(&sent, b"hello");
}

/// The site takes setup mode's socket over with the connection waiting on
/// it, and on another address listens anew with the handed one closed. A
/// test beside this one may be given the closed port at once, so one refusal
/// of a few tries shows it.
#[tokio::test]
async fn the_site_takes_over_the_socket_of_its_address_only() {
    let mut refused = false;
    for _ in 0..5 {
        refused |= the_handed_socket_is_closed().await;
    }
    assert!(refused);
}

/// Whether the address of a socket handed to a site on another is refused.
async fn the_handed_socket_is_closed() -> bool {
    let handed = bind(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
    let address = handed.local_addr().unwrap();
    let client = tokio::net::TcpStream::connect(address).await.unwrap();
    let site = take_over(Some(handed), address).unwrap();
    let (_, peer) = site.accept().await.unwrap();
    assert_eq!(peer, client.local_addr().unwrap());

    let handed = site.into_std().unwrap();
    let elsewhere = take_over(Some(handed), SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
    assert_ne!(elsewhere.local_addr().unwrap(), address);
    tokio::net::TcpStream::connect(address).await.is_err()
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
