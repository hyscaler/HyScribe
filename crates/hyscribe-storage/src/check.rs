// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe storage check`: a probe object put, read back, listed and
//! deleted, and the public URL asked for it. The report names each step and
//! what failed in it, never a key, a header or a secret.

use crate::http::Error as HttpError;
use crate::key::probe_name;
use crate::{Condition, Error, Key, Objects, Prefix, PutOptions, Stored};

/// The probe's bytes.
const PROBE: &[u8] = b"HyScribe storage check\n";

/// What a 501 on the first write suggests while conditional puts are on.
const NOT_IMPLEMENTED: &str = "the store may not know conditional writes (If-None-Match: *). \
    With STORAGE=s3, try STORAGE_CONDITIONAL_PUT=no (see docs/operators/storage.md)";

/// What the second step reports when `STORAGE_CONDITIONAL_PUT=no`.
const SINGLE_WRITER: &str = "HyScribe itself looks whether the name is free; only one instance, \
    and no storage push beside it, may write to the bucket";

/// What the second step reports when the store ignores `If-None-Match`.
const IGNORED_CONDITION: &str = "the store overwrote an existing object: it ignores \
    If-None-Match, which uploads need to never replace a file";

/// How a step went: what it found, or why it failed.
pub type Step = (&'static str, Result<String, String>);

/// The steps of a check.
#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    /// Each step in order.
    pub steps: Vec<Step>,
}

impl Report {
    /// Whether every step passed.
    pub fn passed(&self) -> bool {
        self.steps.iter().all(|(_, outcome)| outcome.is_ok())
    }

    /// The report as lines of text.
    pub fn text(&self) -> String {
        let line = |(name, outcome): &Step| match outcome {
            Ok(found) => format!("{name}: ok ({found})\n"),
            Err(why) => format!("{name}: failed ({why})\n"),
        };
        self.steps.iter().map(line).collect()
    }
}

/// What a failed call says, without anything that could be a secret.
fn why(error: &Error) -> String {
    match error {
        Error::Status(status, code) if code.is_empty() => format!("status {status}"),
        Error::Status(status, code) => format!("status {status}, {}", shown(code)),
        Error::Transport(error) => match error {
            HttpError::Connect => "could not connect",
            HttpError::Tls => "the TLS handshake failed",
            HttpError::Timeout => "timed out",
            HttpError::Protocol => "the connection broke",
            HttpError::TooLarge => "the answer was too large",
            HttpError::Closed => "the client is closed",
        }
        .to_string(),
        Error::Malformed => "the answer was not what the API gives".into(),
        Error::Credentials => "no credentials".into(),
        Error::TooMany => "too many objects".into(),
    }
}

/// `text` with anything a terminal could act on written out, for names and
/// codes a store supplies.
pub fn shown(text: &str) -> String {
    text.chars()
        .flat_map(|c| match c.is_control() {
            true => c.escape_default().collect::<Vec<_>>(),
            false => vec![c],
        })
        .collect()
}

/// `outcome` as a step's.
fn step<T>(
    name: &'static str,
    outcome: Result<T, Error>,
    found: impl FnOnce(T) -> Result<String, String>,
) -> Step {
    (name, outcome.map_err(|error| why(&error)).and_then(found))
}

/// How the public URL is asked: the path below it, the bytes served.
pub type Fetch<'a> = dyn Fn(&str) -> Result<Vec<u8>, Error> + 'a;

/// The check of `objects` under `prefix`, the probe named after `stamp`.
/// `conditional_put` is `STORAGE_CONDITIONAL_PUT`: with `true`, a 501 on the
/// first write names `STORAGE_CONDITIONAL_PUT=no` and the guide; with `false`,
/// the second step notes that HyScribe checks the name itself and that only
/// one writer may use the bucket. `public` fetches the probe's path below the
/// public URL, when there is one, and gives the bytes served.
pub fn run(
    objects: &dyn Objects,
    prefix: &Prefix,
    stamp: u64,
    conditional_put: bool,
    public: Option<&Fetch<'_>>,
) -> Report {
    let name = probe_name(stamp);
    let key = Key::probe(prefix, stamp);
    let options = PutOptions {
        content_type: "text/plain".into(),
        ..PutOptions::default()
    };
    let mut steps = Vec::new();
    let put = objects.put(&key, PROBE, &options, Condition::Absent);
    let stored = match (put, conditional_put) {
        (Err(error @ Error::Status(501, _)), true) => {
            let reason = format!("{}; {NOT_IMPLEMENTED}", why(&error));
            ("write", Err(reason))
        }
        (put, _) => step("write", put, |stored| match stored {
            Stored::Done => Ok(format!("{} bytes", PROBE.len())),
            Stored::Taken => Err("the probe's name was taken".into()),
        }),
    };
    let written = stored.1.is_ok();
    steps.push(stored);
    if written {
        // A store that ignores `If-None-Match` would let two uploads of one
        // name overwrite each other, so the same put must now be refused.
        let again = objects.put(&key, PROBE, &options, Condition::Absent);
        let kept = match conditional_put {
            true => "an existing object is not overwritten",
            false => SINGLE_WRITER,
        };
        let overwritten = match conditional_put {
            true => IGNORED_CONDITION,
            false => "an existing object was overwritten",
        };
        steps.push(step("conditional write", again, |stored| match stored {
            Stored::Taken => Ok(kept.into()),
            Stored::Done => Err(overwritten.into()),
        }));
        let head = objects.head(&key);
        steps.push(step("head", head, |meta| match meta {
            Some(meta) if meta.size == PROBE.len() as u64 => Ok("size matches".into()),
            Some(_) => Err("the size differs".into()),
            None => Err("the object is not there".into()),
        }));
        let read = objects.get(&key, Some((0, 7)), 64);
        steps.push(step("read", read, |object| match object {
            Some(object) if object.bytes == PROBE.get(..8).unwrap_or_default() => {
                Ok("a range of the object".into())
            }
            Some(_) => Err("the bytes differ".into()),
            None => Err("the object is not there".into()),
        }));
        let listed = objects.list(&format!("{}/hyscribe-storage-check-", prefix.as_str()), 100);
        steps.push(step("list", listed, |entries| {
            match entries.iter().any(|entry| entry.key == key.as_str()) {
                true => Ok("the probe is listed".into()),
                false => Err("the probe is not listed".into()),
            }
        }));
        if let Some(public) = public {
            let served = public(&format!("{}/{name}", prefix.as_str()));
            steps.push(step("public URL", served, |bytes| match bytes == PROBE {
                true => Ok("serves the probe".into()),
                false => Err("does not serve the probe".into()),
            }));
        }
        let deleted = objects.delete(&key);
        steps.push(step("delete", deleted, |()| Ok("removed".into())));
        let gone = objects.head(&key);
        steps.push(step("deleted", gone, |meta| match meta {
            None => Ok("the probe is gone".into()),
            Some(_) => Err("the probe is still there".into()),
        }));
    }
    Report { steps }
}

#[cfg(test)]
mod tests;
