// SPDX-License-Identifier: AGPL-3.0-or-later

//! `DATABASE_URL`, `mysql://user:password@host:port/database`, which
//! platforms that run an application inject: the `DB_*` keys it gives, for
//! every key nothing else sets. It is read from the process environment
//! only, and holds the password, so no error names its value.

use std::collections::HashMap;

use crate::{ConfigError, invalid};

const KEY: &str = "DATABASE_URL";

/// Sets in `values` each `DB_*` key `url` gives and `values` lacks or leaves
/// empty, so an explicit key wins over the URL.
pub(crate) fn apply(values: &mut HashMap<String, String>, url: &str) -> Result<(), ConfigError> {
    for (key, value) in parse(url)? {
        if values.get(key).is_none_or(String::is_empty) {
            values.insert(key.to_string(), value);
        }
    }
    Ok(())
}

fn bad(reason: &str) -> ConfigError {
    invalid(KEY, reason)
}

/// The `DB_*` keys of `url`.
fn parse(url: &str) -> Result<Vec<(&'static str, String)>, ConfigError> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| bad("must be mysql://user:password@host:port/database"))?;
    if !["mysql", "mariadb"]
        .iter()
        .any(|known| scheme.eq_ignore_ascii_case(known))
    {
        return Err(bad("the scheme must be mysql or mariadb"));
    }
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (userinfo, hostport) = authority.rsplit_once('@').unwrap_or(("", authority));
    let (user, password) = userinfo.split_once(':').unwrap_or((userinfo, ""));
    let (host, port) = host_and_port(hostport)?;
    if path.is_empty() || path.contains('/') {
        return Err(bad("must name one database after the host"));
    }
    let mut keys = vec![
        ("DB_HOST", host.to_string()),
        ("DB_NAME", decode(path)?),
        ("DB_USER", decode(user)?),
        ("DB_PASSWORD", decode(password)?),
    ];
    if let Some(port) = port {
        keys.push(("DB_PORT", port.to_string()));
    }
    if let Some(mode) = ssl_mode(query)? {
        keys.push(("DB_SSL_MODE", mode));
    }
    Ok(keys)
}

/// The host, without the brackets of an IPv6 address, and the port after it.
fn host_and_port(hostport: &str) -> Result<(&str, Option<&str>), ConfigError> {
    let split = match hostport.strip_prefix('[') {
        Some(rest) => rest.split_once(']').and_then(|(host, after)| match after {
            "" => Some((host, None)),
            after => after.strip_prefix(':').map(|port| (host, Some(port))),
        }),
        None => Some(match hostport.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (hostport, None),
        }),
    };
    match split {
        Some((host, port)) if !host.is_empty() && port != Some("") => Ok((host, port)),
        _ => Err(bad("has no host, or a host and port that cannot be read")),
    }
}

/// `ssl-mode` of the query as `DB_SSL_MODE` writes it (`VERIFY_CA` is
/// `verify-ca`); any other parameter is not used.
fn ssl_mode(query: &str) -> Result<Option<String>, ConfigError> {
    let value = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| {
            ["ssl-mode", "ssl_mode", "sslmode"].contains(&name.to_lowercase().as_str())
        })
        .map(|(_, value)| value.to_lowercase().replace('_', "-"));
    match value.as_deref() {
        None => Ok(None),
        Some("preferred" | "required" | "verify-ca" | "verify-identity") => Ok(value),
        Some(_) => Err(bad(
            "ssl-mode must be preferred, required, verify-ca or verify-identity",
        )),
    }
}

/// `text` with its `%XX` escapes undone.
fn decode(text: &str) -> Result<String, ConfigError> {
    let escape = || bad("has a percent escape that is malformed or not UTF-8 text");
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let (hex, tail) = rest.split_first_chunk::<2>().ok_or_else(escape)?;
        let [high, low] = *hex;
        let digit = |b: u8| char::from(b).to_digit(16);
        // `to_digit` takes hex digits only, where `from_str_radix` takes a sign.
        let (Some(high), Some(low)) = (digit(high), digit(low)) else {
            return Err(escape());
        };
        bytes.push((high * 16 + low) as u8);
        rest = tail;
    }
    String::from_utf8(bytes).map_err(|_| escape())
}

#[cfg(test)]
mod tests;
