// SPDX-License-Identifier: AGPL-3.0-or-later

//! SimplePie's `Parse\Date` as WordPress 7.2 ships it: W3C dates, RFC 2822,
//! RFC 850 and `asctime()`, then the forms of `strtotime()` feeds use.

mod names;

use names::{DAYS, MONTHS, ZONES};

use crate::date::{days_from_civil, strtotime, weekday};

/// The English names at the start of [`DAYS`] and [`MONTHS`], the only ones
/// `strtotime()` knows.
const ENGLISH: (usize, usize) = (14, 23);

/// `gmmktime()`: a year up to 100 is a short one, and a month past the
/// twelfth goes on into the next years.
fn gmmktime(year: i64, month: i64, day: i64, [hour, minute, second]: [i64; 3]) -> i64 {
    let year = match year {
        0..70 => year + 2000,
        70..=100 => year + 1900,
        year => year,
    };
    let months = year * 12 + month - 1;
    let first = days_from_civil(months.div_euclid(12), months.rem_euclid(12) + 1, 1);
    (first + day - 1) * 86_400 + hour * 3600 + minute * 60 + second
}

/// What is left to read of a date. Each step takes all it can, as no
/// pattern lets what follows start with what was read.
#[derive(Clone, Copy)]
struct Rest<'a>(&'a [u8]);

impl Rest<'_> {
    /// Takes the next byte if it is one of `bytes`.
    fn byte(&mut self, bytes: &[u8]) -> Option<u8> {
        let (first, rest) = self.0.split_first()?;
        bytes.contains(first).then(|| {
            self.0 = rest;
            *first
        })
    }

    /// Takes the bytes at the start that `wanted` holds for.
    fn run(&mut self, wanted: impl Fn(u8) -> bool) -> &[u8] {
        let length = self.0.iter().take_while(|b| wanted(**b)).count();
        let (run, rest) = self.0.split_at(length);
        self.0 = rest;
        run
    }

    /// The number of the next `at_least` to `most` digits.
    fn number(&mut self, at_least: usize, most: usize) -> Option<i64> {
        let next = self.0.get(..most).unwrap_or(self.0);
        let read = Rest(next).run(|b| b.is_ascii_digit()).len();
        let (digits, rest) = self.0.split_at(read);
        (read >= at_least).then(|| {
            self.0 = rest;
            number(digits)
        })
    }

    /// `[\x09\x20]+`.
    fn space(&mut self) -> Option<()> {
        (!self.run(|b| matches!(b, b'\t' | b' ')).is_empty()).then_some(())
    }

    /// RFC 2822's folding white space: spaces, and line ends before more.
    fn folded(&mut self) -> Option<()> {
        let mut read = self.space();
        while let Some(line) = self.0.strip_prefix(b"\r\n") {
            let mut line = Rest(line);
            if line.space().is_none() {
                break;
            }
            (*self, read) = (Rest(line.0), Some(()));
        }
        read
    }

    /// The number of the longest of `names` next.
    fn name(&mut self, names: &[(&str, i64)]) -> Option<i64> {
        let named = names.iter().filter(|(name, _)| {
            let next = self.0.get(..name.len());
            next.is_some_and(|next| next.eq_ignore_ascii_case(name.as_bytes()))
        });
        let (name, number) = named.max_by_key(|(name, _)| name.len())?;
        self.0 = self.0.get(name.len()..).unwrap_or_default();
        Some(*number)
    }

    /// The offset of a time zone's one to five letters; one not listed is
    /// UTC.
    fn letters(&mut self) -> Option<i64> {
        let next = self.0.get(..5).unwrap_or(self.0);
        let zone = Rest(next).run(|b| b.is_ascii_alphabetic()).to_vec();
        self.0 = self.0.get(zone.len()..).unwrap_or_default();
        let listed = ZONES
            .iter()
            .find(|(name, _)| name.as_bytes().eq_ignore_ascii_case(&zone));
        (!zone.is_empty()).then_some(listed.map_or(0, |(_, offset)| *offset))
    }

    /// `±hhmm`: its sign, hours and minutes.
    fn offset(&mut self) -> Option<(i64, i64, i64)> {
        let mut next = *self;
        let sign = if next.byte(b"+-")? == b'-' { -1 } else { 1 };
        let (hours, minutes) = (next.number(2, 2)?, next.number(2, 2)?);
        *self = next;
        Some((sign, hours, minutes))
    }

    fn done(self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

/// `(int)` of ASCII digits.
fn number(digits: &[u8]) -> i64 {
    digits.iter().fold(0_i64, |n, d| {
        n.saturating_mul(10).saturating_add(i64::from(d - b'0'))
    })
}

/// `date_w3cdtf()`: `YYYY`, then the month, the day and the time with its
/// zone, each only after the one before, their punctuation optional.
fn w3cdtf(date: &[u8]) -> Option<i64> {
    let mut rest = Rest(date);
    let year = rest.number(4, 4)?;
    let mut parts = [1, 1];
    for part in &mut parts {
        let mut next = rest;
        next.byte(b"-");
        let Some(read) = next.number(2, 2) else {
            break;
        };
        (*part, rest) = (read, next);
    }
    let [month, day] = parts;
    if rest.done().is_some() {
        return Some(gmmktime(year, month, day, [0; 3]));
    }
    (!rest.run(|b| b"Tt\t ".contains(&b)).is_empty()).then_some(())?;
    let mut time = [rest.number(2, 2)?, 0, 0];
    let mut read = 1;
    for part in time.iter_mut().skip(1) {
        let mut next = rest;
        next.byte(b":");
        let Some(value) = next.number(2, 2) else {
            break;
        };
        (*part, rest, read) = (value, next, read + 1);
    }
    let at = |second| gmmktime(year, month, day, [time[0], time[1], second]);
    // Any byte is the decimal point, but where the zone cannot follow it.
    let fraction = rest
        .0
        .split_first()
        .filter(|(b, _)| read == 3 && **b != b'\n');
    if let Some((_, decimals)) = fraction {
        let mut after = Rest(decimals);
        let decimals = after.run(|b| b.is_ascii_digit());
        let length = i32::try_from(decimals.len()).unwrap_or(i32::MAX);
        let part = number(decimals) as f64 / 10_f64.powi(length);
        if let Some(zone) = w3c_zone(after) {
            return Some(at((time[2] as f64 + part).round() as i64) - zone);
        }
    }
    Some(at(time[2]) - w3c_zone(rest)?)
}

/// `Z`, or `±h(h)(:)m(m)`, to the end.
fn w3c_zone(mut rest: Rest<'_>) -> Option<i64> {
    if rest.0 == b"Z" {
        return Some(0);
    }
    let sign = if rest.byte(b"+-")? == b'-' { -1 } else { 1 };
    // Two digits alone are an hour and a minute.
    let most = if rest.0.len() == 2 { 1 } else { 2 };
    let hours = rest.number(1, most)?;
    rest.byte(b":");
    let minutes = rest.number(1, 2)?;
    rest.done()?;
    Some(sign * (hours * 3600 + minutes * 60))
}

/// `remove_rfc2822_comments()`: `date` without what stands in brackets, a
/// bracket after a backslash apart.
fn without_comments(date: &[u8]) -> Vec<u8> {
    let mut kept = Vec::with_capacity(date.len());
    let mut depth = 0_usize;
    let mut before = 0;
    for &byte in date {
        let bracket = before != b'\\';
        match byte {
            b'(' if bracket => depth += 1,
            b')' if bracket && depth > 0 => depth -= 1,
            _ if depth == 0 => kept.push(byte),
            _ => {}
        }
        before = byte;
    }
    kept
}

/// `date_rfc2822()`: `DD Mon YYYY hh:mm[:ss] zone` anywhere in the date.
fn rfc2822(date: &[u8]) -> Option<i64> {
    let date = without_comments(date);
    let mut digits = date.iter().enumerate().filter(|(_, b)| b.is_ascii_digit());
    digits.find_map(|(at, _)| rfc2822_at(Rest(date.get(at..)?)))
}

fn rfc2822_at(mut rest: Rest<'_>) -> Option<i64> {
    let day = rest.number(1, 2)?;
    rest.folded()?;
    let month = rest.name(&MONTHS)?;
    rest.folded()?;
    let year = rest.number(2, 4)?;
    rest.folded()?;
    let hour = rest.number(2, 2)?;
    let colon = |rest: &mut Rest<'_>| {
        rest.folded();
        rest.byte(b":").map(|_| rest.folded())
    };
    colon(&mut rest)?;
    let minute = rest.number(2, 2)?;
    let mut second = 0;
    let mut next = rest;
    if colon(&mut next).is_some() {
        second = next.number(2, 2)?;
        rest = next;
    }
    rest.folded()?;
    let zone = match rest.offset() {
        Some((sign, hours, minutes)) => sign * (hours * 3600 + minutes * 60),
        None => rest.letters()?,
    };
    Some(gmmktime(long_year(year), month, day, [hour, minute, second]) - zone)
}

/// A year of two or three digits, as both RFCs read it.
fn long_year(year: i64) -> i64 {
    match year {
        ..50 => year + 2000,
        50..1000 => year + 1900,
        year => year,
    }
}

/// `date_rfc850()`: `Day, DD-Mon-YY hh:mm:ss zone`.
fn rfc850(date: &[u8]) -> Option<i64> {
    let mut rest = Rest(date);
    rest.name(&DAYS)?;
    rest.byte(b",")?;
    rest.space()?;
    let day = rest.number(1, 2)?;
    rest.byte(b"-")?;
    let month = rest.name(&MONTHS)?;
    rest.byte(b"-")?;
    let year = rest.number(2, 2)?;
    rest.space()?;
    let time = clock(&mut rest)?;
    rest.space()?;
    let zone = rest.letters()?;
    rest.done()?;
    Some(gmmktime(long_year(year), month, day, time) - zone)
}

/// `date_asctime()`: `Day Mon DD hh:mm:ss YYYY`.
fn asctime(date: &[u8]) -> Option<i64> {
    let mut rest = Rest(date);
    rest.name(&DAYS)?;
    rest.space()?;
    let month = rest.name(&MONTHS)?;
    rest.space()?;
    let day = rest.number(1, 2)?;
    rest.space()?;
    let time = clock(&mut rest)?;
    rest.space()?;
    let year = rest.number(4, 4)?;
    rest.done()?;
    Some(gmmktime(year, month, day, time))
}

/// `hh:mm:ss`.
fn clock(rest: &mut Rest<'_>) -> Option<[i64; 3]> {
    let hour = rest.number(2, 2)?;
    rest.byte(b":")?;
    let minute = rest.number(2, 2)?;
    rest.byte(b":")?;
    Some([hour, minute, rest.number(2, 2)?])
}

/// `[Day[,]] D Mon YYYY h:mm[:ss] [zone]`, whose hour of one digit or missing
/// zone SimplePie leaves to `strtotime()`, which moves the date on to the
/// day named.
fn loose(date: &[u8]) -> Option<i64> {
    let mut rest = Rest(date);
    let named = rest.name(DAYS.get(..ENGLISH.0)?);
    if named.is_some() {
        rest.byte(b",");
        rest.space();
    }
    let day = rest.number(1, 2).filter(|day| *day <= 31)?;
    rest.space()?;
    let month = rest.name(MONTHS.get(..ENGLISH.1)?)?;
    rest.space()?;
    let long = rest.number(4, 4);
    let year = match long {
        Some(year) => Some(year).filter(|year| *year >= 1000)?,
        None => rest.number(2, 2)?,
    };
    rest.space()?;
    let hour = rest.number(1, 2).filter(|hour| *hour <= 24)?;
    rest.byte(b":")?;
    let minute = rest.number(1, 2).filter(|minute| *minute < 60)?;
    let mut second = 0;
    if rest.byte(b":").is_some() {
        second = rest.number(1, 2).filter(|second| *second <= 60)?;
    }
    let zone = match rest.space() {
        None => 0,
        Some(()) => match rest.offset() {
            Some((sign, hours, minutes)) if hours <= 14 && minutes < 60 => {
                sign * (hours * 3600 + minutes * 60)
            }
            Some(_) => return None,
            None => {
                const KNOWN: [&[u8]; 11] = [
                    b"UTC", b"GMT", b"Z", b"EST", b"EDT", b"CST", b"CDT", b"MST", b"MDT", b"PST",
                    b"PDT",
                ];
                KNOWN
                    .iter()
                    .find(|zone| zone.eq_ignore_ascii_case(rest.0))?;
                rest.letters()?
            }
        },
    };
    rest.done()?;
    let days = gmmktime(year, month, day, [0; 3]) / 86_400;
    let moved = named.map_or(0, |named| (named - weekday(days)).rem_euclid(7));
    Some((days + moved) * 86_400 + hour * 3600 + minute * 60 + second - zone)
}

/// `Parse\Date::parse()`: the Unix time of a feed's date, if read.
pub(crate) fn parse(date: &[u8]) -> Option<i64> {
    let date = hyscribe_phpser::php_trim(date);
    w3cdtf(date)
        .or_else(|| rfc2822(date))
        .or_else(|| rfc850(date))
        .or_else(|| asctime(date))
        .or_else(|| loose(date))
        .or_else(|| strtotime(std::str::from_utf8(date).ok()?))
}

#[cfg(test)]
mod tests;
