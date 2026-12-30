// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{CalendarMonth, Post, PostQuery, Term};
use hyscribe_phpser::{Key, Value, json_decode, json_encode, parse_str};
use hyscribe_testkit::unhex;

use crate::blocks::parse_blocks;
use crate::core_blocks::render;
use crate::fixture::DefaultInstall;
use crate::site::{LoggedIn, Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// The default install under a permalink structure and week start, with
/// the oracle's published post dates.
struct Dated {
    site: DefaultInstall,
    structure: Vec<u8>,
    start_of_week: Vec<u8>,
    dates: Vec<String>,
}

impl Site for Dated {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "permalink_structure" => Some(self.structure.clone()),
            "start_of_week" => Some(self.start_of_week.clone()),
            _ => self.site.option(name),
        }
    }

    fn home_url(&self) -> Vec<u8> {
        self.site.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.site.post(id)
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.site.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.site.post_meta(post_id, key)
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.site.query(query)
    }

    fn has_published_posts(&self) -> bool {
        !self.dates.is_empty()
    }

    /// Signed as the oracle's `salt` filter signs.
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }

    /// The month's reads over the dates, compared as strings as MySQL
    /// compares them with `get_calendar()`'s, which turns a date in a month
    /// past 12 into the zero date.
    fn calendar_month(&self, year: i64, month: u64, last_day: u64) -> CalendarMonth {
        let zero = "0000-00-00 00:00:00".to_string();
        let valid = (1..=12).contains(&month);
        let first = if valid {
            format!("{year}-{month:02}-01")
        } else {
            zero.clone()
        };
        let last = if valid {
            format!("{year}-{month:02}-{last_day} 23:59:59")
        } else {
            zero
        };
        let parts = |date: &String| {
            let number = |at: std::ops::Range<usize>| date.get(at).unwrap().parse::<u64>().unwrap();
            (number(0..4), number(5..7), number(8..10))
        };
        let previous = self
            .dates
            .iter()
            .rev()
            .find(|d| d.as_str() < first.as_str());
        let next = self.dates.iter().find(|d| d.as_str() > last.as_str());
        let mut days: Vec<u64> = self
            .dates
            .iter()
            .filter(|d| {
                d.as_str() >= format!("{first} 00:00:00").as_str() && d.as_str() <= last.as_str()
            })
            .map(|d| parts(d).2)
            .collect();
        days.dedup();
        CalendarMonth {
            previous: previous.map(|d| (parts(d).0, parts(d).1)),
            next: next.map(|d| (parts(d).0, parts(d).1)),
            days,
        }
    }
}

/// Every case of `reference/calendar/golden.sh`: blocks through the render
/// callback, as the oracle leaves out the elements support, and widgets
/// through the legacy widget block, in order, as whether one has printed
/// carries over as PHP's static does.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../../tests/golden/calendar.tsv");
    let mut failures = Vec::new();
    let mut widget_shown = false;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let query = unhex(fields[1]);
        let dates = json_decode(&unhex(fields[5])).unwrap();
        let site = Dated {
            site: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            structure: unhex(fields[2]),
            start_of_week: fields[3].as_bytes().to_vec(),
            dates: dates
                .as_array()
                .unwrap()
                .iter()
                .map(|(_, d)| String::from_utf8(d.to_php_string()).unwrap())
                .collect(),
        };
        let request = Request {
            vars: parse_str(&query),
            get: parse_str(&query),
            now: fields[4].parse().unwrap(),
            ..Request::default()
        };
        let mut renderer = Renderer::new(&theme, &site, &request);
        let markup = unhex(fields[0]);
        let block = &parse_blocks(&markup)[0];
        let ours = if block.name.as_deref() == Some("core/legacy-widget") {
            renderer.calendar_widget_shown = widget_shown;
            let ours = renderer.render(&markup);
            widget_shown = renderer.calendar_widget_shown;
            ours
        } else {
            let attrs = block.attrs.as_deref().unwrap_or_default();
            render(&renderer.context, "core/calendar", attrs, b"").unwrap()
        };
        let php = unhex(fields[6]);
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&markup),
                String::from_utf8_lossy(&query),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(2)].join("\n")
    );
    assert_eq!(golden.lines().count(), 687);
}

/// No post data, and the published posts option as given.
struct Cached(Option<&'static [u8]>, bool);

impl Site for Cached {
    fn logged_in(&self, _: u64) -> Option<LoggedIn> {
        self.1.then(LoggedIn::default)
    }

    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0
            .filter(|_| name == "wp_calendar_block_has_published_posts")
            .map(<[u8]>::to_vec)
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, _: u64) -> Option<Post> {
        None
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }
}

/// The cached option decides whether there are posts, else the site does:
/// without them, no calendar; with it set, a month without posts.
#[test]
fn published_posts_option() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let show = |site: &dyn Site| {
        let context = Renderer::new(&theme, site, &request).context;
        String::from_utf8(render(&context, "core/calendar", &[], b"").unwrap()).unwrap()
    };
    assert_eq!(show(&Cached(None, false)), "");
    assert_eq!(show(&Cached(Some(b"0"), false)), "");
    let hidden = "<div>The calendar block is hidden because there are no published posts.</div>";
    assert_eq!(show(&Cached(None, true)), hidden);
    assert_eq!(show(&Cached(Some(b"0"), true)), hidden);
    let calendar = show(&Cached(Some(b"1"), false));
    assert_eq!(show(&Cached(Some(b"1"), true)), calendar);
    assert!(
        calendar.contains("<caption>January 1970</caption>") && !calendar.contains("<a "),
        "{calendar}"
    );
}

/// `get_calendar` of an extension is handed the markup and the arguments the
/// block made it with, and its answer is what is shown.
#[test]
fn an_extension_filters_the_calendar() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let context = Renderer::new(&theme, &Cached(Some(b"1"), false), &request).context;
    let answer = Value::String(b"<p>mine</p>".to_vec());
    let (shown, fired) = hyscribe_testkit::hooks::recorded(&[("get_calendar", answer)], || {
        render(&context, "core/calendar", &[], b"").unwrap()
    });
    assert!(String::from_utf8(shown).unwrap().contains("<p>mine</p>"));
    let (hook, markup, args) = &fired[0];
    assert_eq!(hook, "get_calendar");
    assert!(markup.to_php_string().starts_with(b"<table"));
    let args = json_encode(&args[0]).unwrap();
    assert_eq!(
        String::from_utf8(args).unwrap(),
        r#"{"initial":true,"display":false,"post_type":"post"}"#
    );
}

/// Numbers no calendar has, from a visitor's query or a block's attributes,
/// show a month still: at most 31 days, and no overflow on the way.
#[test]
fn a_month_far_away_is_a_month() {
    let theme = twentytwentyfive();
    let site = Dated {
        site: DefaultInstall { home: Vec::new() },
        structure: b"/%year%/%monthnum%/".to_vec(),
        start_of_week: b"1".to_vec(),
        dates: vec!["2026-01-05 00:00:00".to_string()],
    };
    let huge = [i64::MIN, i64::MIN + 1, -1, 14, i64::MAX - 1, i64::MAX];
    let days = |request: &Request, attrs: &[(Key, Value)]| {
        let context = Renderer::new(&theme, &site, request).context;
        let shown = render(&context, "core/calendar", attrs, b"").unwrap();
        String::from_utf8(shown).unwrap().matches("<td>").count()
    };
    let name = |name: &str| Key::String(name.as_bytes().to_vec());
    for a in huge {
        for b in huge {
            let query = parse_str(format!("year={a}&monthnum={b}").as_bytes());
            let asked = Request {
                vars: query,
                ..Request::default()
            };
            let own = [
                (name("month"), Value::Int(a)),
                (name("year"), Value::Int(b)),
            ];
            for found in [days(&asked, &[]), days(&Request::default(), &own)] {
                assert!((28..=31).contains(&found), "{a} {b}: {found}");
            }
        }
        let week = Request {
            get: parse_str(format!("w={a}").as_bytes()),
            ..Request::default()
        };
        assert!((28..=31).contains(&days(&week, &[])), "{a}");
    }
}
