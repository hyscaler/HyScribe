// SPDX-License-Identifier: AGPL-3.0-or-later

//! The server's listening socket.

use std::net::SocketAddr;

use socket2::{Domain, Protocol, Socket, Type};

/// A listening socket on `address`, as a std listener and nonblocking, so it
/// can be handed to a server on any runtime, the site's among them. `::`
/// takes IPv4 connections too wherever the system allows it, whatever its
/// default (`net.ipv6.bindv6only`): a platform that probes the site over
/// IPv6 and a proxy that reaches it over IPv4 both connect.
pub(crate) fn bind(address: SocketAddr) -> std::io::Result<std::net::TcpListener> {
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
    .map(|socket| socket.into())
}

/// Another handle to the same listening socket, registered on the current
/// runtime: a handle made this way shares the socket and its queue of waiting
/// connections, so the port stays open while one handle goes away and the
/// socket goes to another, and a connection waiting in between is answered,
/// not refused. It is nonblocking, as tokio's `from_std` needs.
pub(crate) fn handle(listener: &std::net::TcpListener) -> std::io::Result<tokio::net::TcpListener> {
    listener.try_clone().and_then(|handle| {
        handle.set_nonblocking(true)?;
        tokio::net::TcpListener::from_std(handle)
    })
}

/// The site's listener on `address`: the socket setup mode `handed` over when
/// it listens there, with the connections waiting in its queue, or else a new
/// one, the handed one closed first.
pub(crate) fn take_over(
    handed: Option<std::net::TcpListener>,
    address: SocketAddr,
) -> std::io::Result<tokio::net::TcpListener> {
    handed
        .filter(|handed| handed.local_addr().is_ok_and(|bound| bound == address))
        .map_or_else(|| bind(address), Ok)
        .and_then(tokio::net::TcpListener::from_std)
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
