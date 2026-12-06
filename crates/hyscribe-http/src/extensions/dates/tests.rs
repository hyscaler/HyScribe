// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// 2027-01-01 00:00:00 UTC.
const NOW: i64 = 1_798_761_600;

fn kolkata() -> Zone {
    Zone::Offset(19_800)
}

fn ask(call: DateCall) -> Result<Value, String> {
    answer(&call, kolkata(), NOW)
}

fn text(date: &str) -> Result<Value, String> {
    Ok(Value::String(date.as_bytes().to_vec()))
}

/// Each call in a zone east of UTC, its oracle the activation golden
/// `admin-plugins-activate-dates-zoned` for a named zone.
#[test]
fn dates_answer_in_the_site_s_zone() {
    let s = |text: &str| text.to_string();
    let ymd = s("Y-m-d H:i");
    assert_eq!(
        ask(DateCall::WpDate(ymd.clone(), None)),
        text("2027-01-01 05:30")
    );
    assert_eq!(
        ask(DateCall::WpDate(ymd.clone(), Some(0))),
        text("1970-01-01 05:30")
    );
    let i18n = |format: &str, at, gmt| ask(DateCall::DateI18n(s(format), at, gmt));
    assert_eq!(i18n("U", Some(5), true), Ok(Value::Int(5)));
    assert_eq!(i18n("U", None, true), Ok(Value::Int(NOW)));
    assert_eq!(i18n("U", None, false), Ok(Value::Int(NOW + 19_800)));
    assert_eq!(i18n("H:i", None, true), text("00:00"));
    assert_eq!(i18n("H:i", None, false), text("05:30"));
    assert_eq!(
        i18n("Y-m-d H:i", Some(NOW), false),
        text("2027-01-01 00:00")
    );
    assert_eq!(
        i18n("Y", Some(400_000_000_000), false).map_err(|_| ()),
        Err(())
    );
    let from = ask(DateCall::FromGmt(s("2027-01-01 00:00:00"), ymd.clone()));
    assert_eq!(from, text("2027-01-01 05:30"));
    let to = ask(DateCall::ToGmt(s("2027-01-01 05:30:00"), ymd.clone()));
    assert_eq!(to, text("2027-01-01 00:00"));
    assert!(ask(DateCall::ToGmt(s("soon"), ymd.clone())).is_err());
    assert!(ask(DateCall::FromGmt(s("soon"), ymd.clone())).is_err());
    let mysql = |format: &str, date: &str| ask(DateCall::Mysql2Date(s(format), s(date), true));
    assert_eq!(mysql("Y", ""), Ok(Value::Bool(false)));
    assert_eq!(mysql("Y", "0"), Ok(Value::Bool(false)));
    assert_eq!(mysql("H:i", "2027-01-01 05:30:00"), text("05:30"));
    assert_eq!(
        mysql("U", "2027-01-01 05:30:00"),
        Ok(Value::Int(NOW + 19_800))
    );
    assert_eq!(
        mysql("G", "2027-01-01 05:30:00"),
        Ok(Value::Int(NOW + 19_800))
    );
    assert!(mysql("Y", "soon").is_err());
}
