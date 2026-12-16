// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::testing::{Fixed, Reply, serve};

fn given(address: std::net::SocketAddr) -> (RootCertStore, Arc<dyn Net>) {
    (RootCertStore::empty(), Arc::new(Fixed(address)))
}

#[test]
fn a_public_file_is_asked_for_below_the_url() {
    let server = serve(vec![Reply::answer(200, &[], b"served")], None);
    let base = "http://127.0.0.1:9000";
    assert_eq!(
        fetch(base, "up/a b.txt", given(server.address), true),
        Ok(b"served".to_vec())
    );
    let with_folder = format!("{base}/media/");
    assert_eq!(
        fetch(&with_folder, "up/a.txt", given(server.address), true),
        Ok(b"served".to_vec())
    );
    let seen = server.seen();
    assert!(seen[0].starts_with("GET /up/a%20b.txt "), "{seen:?}");
    assert!(seen[1].starts_with("GET /media//up/a.txt "), "{seen:?}");
}

#[test]
fn a_public_url_that_is_wrong_or_down_is_an_error() {
    let server = serve(vec![Reply::answer(404, &[], b"")], None);
    assert_eq!(
        fetch("http://127.0.0.1:9000", "a", given(server.address), true),
        Err(Error::Status(404, String::new()))
    );
    assert_eq!(
        fetch("no-scheme", "a", given(server.address), true),
        Err(Error::Malformed)
    );
    assert_eq!(
        fetch("http://127.0.0.1:9000", "a", given(server.address), false),
        Err(Error::Malformed)
    );
    let gone = serve(vec![Reply::Close], None);
    let down = fetch("http://127.0.0.1:9000", "a", given(gone.address), true);
    assert!(matches!(down, Err(Error::Transport(_))));
}
