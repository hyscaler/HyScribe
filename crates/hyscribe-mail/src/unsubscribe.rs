// SPDX-License-Identifier: AGPL-3.0-or-later

//! `List-Unsubscribe` (RFC 2369) and `List-Unsubscribe-Post` (RFC 8058) of
//! an extension's message (ADR 0016): the two headers that reach the relay
//! as given, so what they may hold is checked here, character by character.

/// The most addresses a `List-Unsubscribe` header may name.
const MOST: usize = 4;

/// The most bytes of one address: with its brackets and the header's name it
/// stays within the 998 of an SMTP line, which has no place to fold it.
const LONGEST: usize = 900;

/// The one value RFC 8058 gives `List-Unsubscribe-Post`.
pub(crate) const ONE_CLICK: &str = "List-Unsubscribe=One-Click";

/// How the reader of a message leaves the list it was sent to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsubscribe {
    /// `List-Unsubscribe`: `<address>` parts joined by a comma and a space.
    pub addresses: String,
    /// Whether `List-Unsubscribe-Post` asks for a POST to the one https address.
    pub one_click: bool,
}

/// The two headers' contents, `None` for one the message does not have:
/// what is kept of them, and the names of those dropped.
pub(crate) fn read(
    list: Option<&[u8]>,
    post: Option<&[u8]>,
) -> (Option<Unsubscribe>, Vec<&'static str>) {
    let mut dropped = Vec::new();
    let found = list.and_then(addresses);
    if list.is_some() && found.is_none() {
        dropped.push("List-Unsubscribe");
    }
    // RFC 8058 has the mail app POST to the header's one https address.
    let one_click =
        post == Some(ONE_CLICK.as_bytes()) && found.as_ref().is_some_and(|(_, https)| *https == 1);
    if post.is_some() && !one_click {
        dropped.push("List-Unsubscribe-Post");
    }
    let kept = found.map(|(addresses, _)| Unsubscribe {
        addresses,
        one_click,
    });
    (kept, dropped)
}

/// The addresses of a `List-Unsubscribe` header, written again with nothing
/// between them but a comma and a space, and how many are https.
fn addresses(content: &[u8]) -> Option<(String, usize)> {
    let mut rest = std::str::from_utf8(content).ok()?;
    let mut found = Vec::new();
    let mut https = 0;
    loop {
        let (address, after) = rest.strip_prefix('<')?.split_once('>')?;
        https += usize::from(is_https(address)?);
        found.push(format!("<{address}>"));
        let after = after.trim_matches([' ', '\t']);
        if after.is_empty() {
            return Some((found.join(", "), https));
        }
        if found.len() == MOST {
            return None;
        }
        rest = after.strip_prefix(',')?.trim_start_matches([' ', '\t']);
    }
}

/// Whether `address` is an https one, else a mailto one; `None` for any other.
fn is_https(address: &str) -> Option<bool> {
    let (scheme, rest) = address.split_once(':')?;
    if address.len() > LONGEST || !is_uri(rest) {
        return None;
    }
    let https = scheme.eq_ignore_ascii_case("https");
    let whole = if https {
        has_host(rest)
    } else {
        scheme.eq_ignore_ascii_case("mailto") && has_mailbox(rest)
    };
    whole.then_some(https)
}

/// Whether `text` holds only RFC 3986's characters, none of its `%XX` a
/// control character that a mail app could decode into a line of its own.
fn is_uri(text: &str) -> bool {
    let plain = |part: &str| {
        part.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=".contains(&b))
    };
    let escaped = |part: &str| {
        let byte = part
            .get(..2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        byte.is_some_and(|b| !b.is_ascii_control()) && plain(part)
    };
    let mut parts = text.split('%');
    parts.next().is_some_and(plain) && parts.all(escaped)
}

/// Whether what follows `https:` names a host, with or without a port, and
/// no login.
fn has_host(rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix("//") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = authority.split_once(':').unwrap_or((authority, ""));
    host.starts_with(|c: char| c.is_ascii_alphanumeric())
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
        && port.bytes().all(|b| b.is_ascii_digit())
}

/// Whether what follows `mailto:` names a mailbox before its fields.
fn has_mailbox(rest: &str) -> bool {
    let to = rest.split('?').next().unwrap_or_default();
    to.split_once('@')
        .is_some_and(|(name, domain)| !name.is_empty() && !domain.is_empty())
}

#[cfg(test)]
mod tests;
