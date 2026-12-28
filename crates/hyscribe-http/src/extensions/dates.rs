// SPDX-License-Identifier: AGPL-3.0-or-later

//! The date functions extensions call (`wp_date()`, `date_i18n()`,
//! `get_date_from_gmt()`, `get_gmt_from_date()` and `mysql2date()`), in the
//! site's time zone. Month and day names are English: no language files are
//! installed, whatever the site's locale.

use hyscribe_ext::DateCall;
use hyscribe_phpser::Value;
use hyscribe_render::date::{Zone, date_create, format_unix};

/// `DateTime::getOffset()` at `unix` in `zone`, in seconds.
pub(super) fn offset(unix: i64, zone: Zone) -> i64 {
    format_unix("Z", unix, zone).parse().unwrap_or_default()
}

fn text(date: String) -> Value {
    Value::String(date.into_bytes())
}

/// `date_create( $date, $zone )`, for the forms the host reads.
fn read(date: &str, zone: Zone) -> Result<i64, String> {
    date_create(date, zone).ok_or_else(|| format!("{date:?} is a date the host does not read"))
}

/// `call` answered at `now` in the site's `zone`.
pub(super) fn answer(call: &DateCall, zone: Zone, now: i64) -> Result<Value, String> {
    let (gmt, mysql) = (Zone::Utc, "Y-m-d H:i:s");
    Ok(match call {
        DateCall::WpDate(format, at) => text(format_unix(format, at.unwrap_or(now), zone)),
        DateCall::DateI18n(format, at, utc) => match (at, format.as_str()) {
            (Some(at), "U") => Value::Int(*at),
            (None, "U") => Value::Int(now + if *utc { 0 } else { offset(now, zone) }),
            (None, _) => text(format_unix(format, now, if *utc { gmt } else { zone })),
            // A timestamp with the offset in it: its UTC wall time, read in the zone.
            (Some(at), _) => {
                let local = read(&format_unix(mysql, *at, gmt), zone)?;
                text(format_unix(format, local, zone))
            }
        },
        DateCall::FromGmt(date, format) => text(format_unix(format, read(date, gmt)?, zone)),
        DateCall::ToGmt(date, format) => text(format_unix(format, read(date, zone)?, gmt)),
        DateCall::Mysql2Date(_, date, _) if date.is_empty() || date == "0" => Value::Bool(false),
        DateCall::Mysql2Date(format, date, _) => {
            let at = read(date, zone)?;
            match format.as_str() {
                "G" | "U" => Value::Int(at + offset(at, zone)),
                format => text(format_unix(format, at, zone)),
            }
        }
    })
}

#[cfg(test)]
mod tests;
