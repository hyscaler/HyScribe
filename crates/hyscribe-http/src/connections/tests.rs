// SPDX-License-Identifier: AGPL-3.0-or-later

use std::net::Ipv6Addr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

/// A write the client takes nothing of fails once the limit has passed
/// on the paused clock, and not a moment before.
#[tokio::test(start_paused = true)]
async fn a_client_that_takes_nothing_is_cut_off() {
    let (near, _far) = tokio::io::duplex(16);
    let mut stream = Stalling::new(near, WRITE_TIMEOUT);
    stream.write_all(&[b'x'; 16]).await.unwrap();
    let started = tokio::time::Instant::now();
    let stuck = stream.write_all(b"more").await.unwrap_err();
    assert_eq!(stuck.kind(), io::ErrorKind::TimedOut);
    let waited = started.elapsed();
    assert!(waited >= WRITE_TIMEOUT && waited < WRITE_TIMEOUT + Duration::from_secs(1));
    // A flush that cannot finish fails the same way.
    let mut flushing = Stalling::new(Flushing, WRITE_TIMEOUT);
    let flushed = flushing.flush().await.unwrap_err();
    assert_eq!(flushed.kind(), io::ErrorKind::TimedOut);
    flushing.write_all(b"taken").await.unwrap();
    // The stream's own shutdown is the one done, its failure passed on.
    let closed = flushing.shutdown().await.unwrap_err();
    assert_eq!(closed.kind(), io::ErrorKind::BrokenPipe);
}

/// A client that takes a little before each limit passes keeps its
/// download going, however long the whole takes; each taking starts the
/// time again.
#[tokio::test(start_paused = true)]
async fn a_slow_download_that_moves_goes_on() {
    let (near, mut far) = tokio::io::duplex(16);
    let mut stream = Stalling::new(near, WRITE_TIMEOUT);
    let started = tokio::time::Instant::now();
    let reader = tokio::spawn(async move {
        let mut taken = Vec::new();
        let mut chunk = [0; 8];
        loop {
            tokio::time::sleep(WRITE_TIMEOUT - Duration::from_secs(1)).await;
            match far.read(&mut chunk).await.unwrap() {
                0 => return taken,
                n => taken.extend_from_slice(&chunk[..n]),
            }
        }
    });
    let answer: Vec<u8> = (0..200u8).collect();
    stream.write_all(&answer).await.unwrap();
    stream.flush().await.unwrap();
    stream.shutdown().await.unwrap();
    drop(stream);
    assert_eq!(reader.await.unwrap(), answer);
    assert!(started.elapsed() > WRITE_TIMEOUT * 10);
}

/// Reads and vectored writes go through to the stream.
#[tokio::test]
async fn reads_and_vectored_writes_pass_through() {
    let (near, mut far) = tokio::io::duplex(64);
    let mut stream = Stalling::new(near, WRITE_TIMEOUT);
    assert_eq!(stream.is_write_vectored(), far.is_write_vectored());
    assert!(!Stalling::new(Flushing, WRITE_TIMEOUT).is_write_vectored());
    let parts = [io::IoSlice::new(b"ab"), io::IoSlice::new(b"cd")];
    let written = stream.write_vectored(&parts).await.unwrap();
    let mut back = vec![0; written];
    far.read_exact(&mut back).await.unwrap();
    assert_eq!(back, &b"abcd"[..written]);
    far.write_all(b"hello").await.unwrap();
    let mut read = [0; 5];
    stream.read_exact(&mut read).await.unwrap();
    assert_eq!(&read, b"hello");
}

/// A stream whose flush never ends, which writes no vectors of its own and
/// fails to shut down.
struct Flushing;

impl AsyncWrite for Flushing {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Pending
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()))
    }
}

/// Loopback and private addresses, which proxies and port forwarding
/// connect from, and trusted proxies' are shared; a public one is not.
#[test]
fn shared_addresses_are_not_counted() {
    let ip = |text: &str| text.parse::<IpAddr>().unwrap();
    for private in [
        "127.0.0.1",
        "::1",
        "172.17.0.1",
        "10.0.2.2",
        "192.168.1.9",
        "fd00::1",
    ] {
        assert!(shared(ip(private), None), "{private}");
    }
    let public = ip("203.0.113.7");
    assert!(!shared(public, None));
    assert!(!shared(ip("2001:db8::1"), None));
    let proxies = [Cidr::parse("203.0.113.0/24").unwrap()];
    assert!(shared(public, Some(&proxies)));
    assert!(!shared(ip("198.51.100.1"), Some(&proxies)));
}

/// An address holds at most its share; each closed connection gives a
/// turn back, and the last takes the address out of the map. An IPv6
/// address counts by its /64, an IPv4 one mapped as itself.
#[test]
fn an_address_holds_its_share() {
    let addresses = Arc::new(Addresses::default());
    let one: IpAddr = "203.0.113.7".parse().unwrap();
    let first = addresses.admit(one, 2).unwrap();
    let second = addresses.admit(one, 2).unwrap();
    assert!(addresses.admit(one, 2).is_none());
    let mapped = IpAddr::V6(Ipv6Addr::from(0xffff_cb00_7107_u128));
    assert!(addresses.admit(mapped, 2).is_none(), "the same address");
    let other: IpAddr = "203.0.113.8".parse().unwrap();
    let third = addresses.admit(other, 2).unwrap();
    assert_eq!((addresses.held(one), addresses.held(other)), (2, 1));
    drop(first);
    assert_eq!(addresses.held(one), 1);
    let again = addresses.admit(one, 2).unwrap();
    assert_eq!(addresses.held(one), 2);
    drop((second, again, third));
    assert_eq!(addresses.tracked(), 0);
    let six: IpAddr = "2001:db8:1:2::1".parse().unwrap();
    let neighbour: IpAddr = "2001:db8:1:2::ffff".parse().unwrap();
    let kept = addresses.admit(six, 1).unwrap();
    assert!(addresses.admit(neighbour, 1).is_none());
    let apart: IpAddr = "2001:db8:1:3::1".parse().unwrap();
    assert!(addresses.admit(apart, 1).is_some());
    drop(kept);
    assert_eq!(addresses.tracked(), 0);
}
