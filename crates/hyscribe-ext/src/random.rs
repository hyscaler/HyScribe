// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `random` interface: values from the host's CSPRNG, as WordPress
//! draws them, and the machine's clock. No grant guards them: they read
//! nothing of the site.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::calls::SdkError;

/// The most bytes, or password characters, one call draws.
pub(crate) const MAX_DRAW: u32 = 65_536;

fn drawn<T>(drawn: std::io::Result<T>) -> Result<T, SdkError> {
    drawn.map_err(|e| SdkError::Failed(format!("the random source failed: {e}")))
}

fn bounded(length: u32) -> Result<usize, SdkError> {
    match length <= MAX_DRAW {
        true => Ok(length as usize),
        false => Err(SdkError::Invalid(format!("at most {MAX_DRAW} at once"))),
    }
}

/// `random_bytes( $length )`.
pub(crate) fn random_bytes(length: u32) -> Result<Vec<u8>, SdkError> {
    let mut bytes = vec![0; bounded(length)?];
    drawn(hyscribe_auth::random_bytes(&mut bytes)).map(|()| bytes)
}

/// `wp_rand( $min, $max )`.
pub(crate) fn wp_rand(min: i64, max: i64) -> Result<i64, SdkError> {
    drawn(hyscribe_auth::wp_rand(min, max))
}

/// `wp_rand( $min, $max )` for a host's own call of it, the reason a draw
/// failed as text: the one draw behind `random.wp-rand` and the page
/// context's `wp_rand`, so the two answer alike.
pub fn wp_rand_text(min: i64, max: i64) -> Result<i64, String> {
    as_text(wp_rand(min, max))
}

fn as_text<T>(drawn: Result<T, SdkError>) -> Result<T, String> {
    drawn.map_err(|why| format!("{why:?}"))
}

/// `wp_generate_password()`, its `random_password` filter run over the
/// other extensions' callbacks.
pub(crate) fn wp_generate_password(
    length: u32,
    special: bool,
    extra: bool,
) -> Result<String, SdkError> {
    let password = hyscribe_auth::wp_generate_password(bounded(length)?, special, extra);
    let args: [&dyn std::any::Any; 3] = [&i64::from(length), &special, &extra];
    let filter =
        |password| hyscribe_model::hooks::apply_filters("random_password", password, &args);
    drawn(password).map(filter)
}

/// `wp_generate_uuid4()`.
pub(crate) fn wp_generate_uuid4() -> Result<String, SdkError> {
    drawn(hyscribe_auth::wp_generate_uuid4())
}

/// `microtime( true )` at `now`: whole seconds and microseconds since the
/// epoch, nothing for a clock set before it.
pub(crate) fn microtime(now: SystemTime) -> (i64, u32) {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = i64::try_from(since.as_secs()).unwrap_or(i64::MAX);
    (seconds, since.subsec_micros())
}

/// `hrtime( true )` of a monotonic clock read as `elapsed`, in whole
/// microseconds.
pub(crate) fn hrtime(elapsed: Duration) -> u64 {
    let micros = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX / 1000);
    micros.saturating_mul(1000)
}

#[cfg(test)]
mod tests;
