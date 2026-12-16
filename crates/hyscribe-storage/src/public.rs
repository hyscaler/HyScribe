// SPDX-License-Identifier: AGPL-3.0-or-later

//! The public URL of the uploads, asked for a file the way a visitor's
//! browser asks: unsigned, to the host of that URL alone.

use std::sync::Arc;

use hyscribe_fetch::{Net, RootCertStore};

use crate::Error;
use crate::http::{Endpoint, Limits, Request, Transport};
use crate::util::encode;

/// The most bytes of a public file read.
const MAX_BODY: usize = 1 << 20;

/// The bytes `path` has below `base`, a public URL such as
/// `https://cdn.example.com/media`; a status other than 200 is an error.
pub fn fetch(
    base: &str,
    path: &str,
    (roots, net): (RootCertStore, Arc<dyn Net>),
    allow_plain: bool,
) -> Result<Vec<u8>, Error> {
    let (scheme, rest) = base.split_once("://").ok_or(Error::Malformed)?;
    let (authority, folder) = rest.split_once('/').unwrap_or((rest, ""));
    let endpoint = Endpoint::parse(&format!("{scheme}://{authority}"), allow_plain)
        .map_err(|_| Error::Malformed)?;
    let target = match folder.is_empty() {
        true => format!("/{}", encode(path, true)),
        false => format!("/{folder}/{}", encode(path, true)),
    };
    let headers = vec![("host".to_string(), endpoint.authority())];
    let request = Request {
        method: "GET",
        target,
        headers,
        body: Vec::new(),
        max_body: MAX_BODY,
    };
    let transport = Transport::new(endpoint, roots, net, Limits::default());
    let response = transport.send(request).map_err(Error::Transport)?;
    match response.status {
        200 => Ok(response.body),
        status => Err(Error::Status(status, String::new())),
    }
}

#[cfg(test)]
mod tests;
