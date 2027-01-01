// SPDX-License-Identifier: AGPL-3.0-or-later

//! Visitors' connections held to account: one whose client takes nothing
//! of its answer for a while is closed, and one address may hold only a
//! share of them (docs/SECURITY_MODEL.md, HTTP server).

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use hyscribe_config::proxies::{Cidr, counted_as, is_private};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Sleep;

/// How long a client may take nothing of an answer before its connection
/// closes. Each write it takes starts the time again, so a slow download
/// that keeps moving goes on.
pub(crate) const WRITE_TIMEOUT: Duration = Duration::from_secs(60);

/// The connections one counted address may hold at once: an eighth of all
/// of them, more than the people behind one office's address open, so one
/// client alone cannot hold every connection.
pub(crate) const PER_ADDRESS: usize = 128;

/// A stream whose writes fail once its client has taken nothing for its
/// limit; reads are left to the server's own timeouts.
pub(crate) struct Stalling<S> {
    stream: S,
    limit: Duration,
    /// Since when a write has waited, when one waits.
    waiting: Option<Pin<Box<Sleep>>>,
}

impl<S> Stalling<S> {
    /// `stream`, whose writes may wait `limit` for the client.
    pub(crate) fn new(stream: S, limit: Duration) -> Stalling<S> {
        Stalling {
            stream,
            limit,
            waiting: None,
        }
    }

    /// What a write `polled`: done starts the time again, and still waiting
    /// past the limit fails.
    fn timed<T>(
        &mut self,
        polled: Poll<io::Result<T>>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<T>> {
        if polled.is_ready() {
            self.waiting = None;
            return polled;
        }
        let limit = self.limit;
        let waiting = self
            .waiting
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(limit)));
        match waiting.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the client took nothing of its answer",
            ))),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Stalling<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Stalling<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let polled = Pin::new(&mut self.stream).poll_write(cx, buf);
        self.timed(polled, cx)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let polled = Pin::new(&mut self.stream).poll_write_vectored(cx, bufs);
        self.timed(polled, cx)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let polled = Pin::new(&mut self.stream).poll_flush(cx);
        self.timed(polled, cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// Whether connections from `ip` share one address for many clients, and
/// so are not counted by it: a loopback or private address, which a proxy,
/// a load balancer or a container's port forwarding connects from, or a
/// trusted proxy's (`TRUSTED_PROXIES` under `BEHIND_PROXY`, `proxies`).
pub(crate) fn shared(ip: IpAddr, proxies: Option<&[Cidr]>) -> bool {
    is_private(ip) || proxies.is_some_and(|ranges| ranges.iter().any(|range| range.contains(ip)))
}

/// The connections open from each counted address, an IPv6 one by its
/// /64 as the login limits count it; an address leaves when its last
/// connection closes, so the map holds no more than the connections.
#[derive(Debug, Default)]
pub(crate) struct Addresses {
    open: Mutex<HashMap<IpAddr, usize>>,
}

/// A connection counted for its address until it is dropped.
#[derive(Debug)]
pub(crate) struct Counted {
    addresses: Arc<Addresses>,
    address: IpAddr,
}

impl Addresses {
    /// A count for a connection from `ip`, `None` while its address holds
    /// `most` already.
    pub(crate) fn admit(self: &Arc<Self>, ip: IpAddr, most: usize) -> Option<Counted> {
        let address = counted_as(ip);
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let held = open.get(&address).copied().unwrap_or(0);
        if held >= most {
            return None;
        }
        open.insert(address, held + 1);
        let addresses = Arc::clone(self);
        Some(Counted { addresses, address })
    }

    /// The connections counted for `ip`'s address.
    #[cfg(test)]
    pub(crate) fn held(&self, ip: IpAddr) -> usize {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.get(&counted_as(ip)).copied().unwrap_or(0)
    }

    /// The addresses holding a connection.
    #[cfg(test)]
    pub(crate) fn tracked(&self) -> usize {
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let addresses = &self.addresses;
        let mut open = addresses
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match open.get(&self.address).copied() {
            Some(held) if held > 1 => {
                open.insert(self.address, held - 1);
            }
            _ => {
                open.remove(&self.address);
            }
        }
    }
}

#[cfg(test)]
mod tests;
