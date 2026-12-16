// SPDX-License-Identifier: AGPL-3.0-or-later

//! The server's listening socket.

use std::net::SocketAddr;

use socket2::{Domain, Protocol, Socket, Type};

/// A listener on `address`. `::` takes IPv4 connections too wherever the
/// system allows it, whatever its default (`net.ipv6.bindv6only`): a platform
/// that probes the site over IPv6 and a proxy that reaches it over IPv4
/// both connect.
pub(crate) fn bind(address: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    let dual_stack = (address.is_ipv6() && address.ip().is_unspecified()).then_some(false);
    Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )
    .and_then(|socket| {
        dual_stack
            .map_or(Ok(()), |only| socket.set_only_v6(only))
            .map(|()| socket)
    })
    .and_then(|socket| reuse(&socket).map(|()| socket))
    .and_then(|socket| socket.set_nonblocking(true).map(|()| socket))
    .and_then(|socket| socket.bind(&address.into()).map(|()| socket))
    .and_then(|socket| socket.listen(1024).map(|()| socket))
    .and_then(|socket| tokio::net::TcpListener::from_std(socket.into()))
}

/// As tokio's own bind: a restart does not wait out connections closing.
#[cfg(unix)]
fn reuse(socket: &Socket) -> std::io::Result<()> {
    socket.set_reuse_address(true)
}

/// Windows lets a second socket take a port in use with it, so it is left off.
#[cfg(windows)]
fn reuse(_: &Socket) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests;
