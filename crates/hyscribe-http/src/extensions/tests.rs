// SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::Path;

use hyscribe_config::{Database, Mode};
use hyscribe_ext::Site as _;
use hyscribe_ext::installed;
use hyscribe_testkit::fixture_database;

use super::*;

mod keeps;
mod transactions;

/// The time a test's query has.
const QUERY_TIME: std::time::Duration = std::time::Duration::from_millis(500);

/// The test extension, built from source as `hyscribe-ext`'s tests build it.
#[allow(dead_code, reason = "only its component is used here")]
#[path = "../../../hyscribe-ext/tests/guest/mod.rs"]
pub(crate) mod guest;

/// The test extension's manifest.
pub(crate) const MANIFEST: &str = include_str!("../../../hyscribe-ext/guest/hyscribe.ext.toml");

/// The plugin file it stands in for.
pub(crate) const FILE: &str = "hyscribe-test/hyscribe-test.php";

/// Installs the test extension in the plugins folder `plugins`, every
/// permission it asks for approved (ADR 0032), not yet active, and gives
/// its folder.
pub(crate) fn install(plugins: &Path) -> std::path::PathBuf {
    install_as(plugins, MANIFEST)
}

/// [`install`] with another manifest.
pub(crate) fn install_as(plugins: &Path, manifest: &str) -> std::path::PathBuf {
    let folder = install_undecided_as(plugins, manifest);
    approve_every(&hyscribe_ext::installed::find(plugins, FILE).unwrap());
    folder
}

/// An update of a post of the extension's own type `own`.
fn saved(own: &OwnType) -> SavedPost {
    SavedPost {
        post_type: own.name.clone(),
        registered: Some(own.clone()),
        publish: true,
        category: None,
        tags: None,
        terms: Vec::new(),
    }
}

/// The page `found`'s `ext_shop_page` item is approved for, as the
/// Permissions screen binds the page its option holds.
pub(crate) fn approve_page(found: &hyscribe_ext::installed::Installed, page: u64) {
    use hyscribe_ext::decisions;
    let item = format!("{}ext_shop_page", decisions::PAGES);
    let approve = std::collections::BTreeSet::from([item.clone()]);
    let asked = decisions::Asked {
        approve: &approve,
        refuse: &Default::default(),
        seen: None,
        user: 1,
        at: decisions::now(),
    };
    let plugins = found.folder.parent().unwrap();
    let pages = std::collections::BTreeMap::from([(item, page)]);
    let plugins = (plugins, hyscribe_ext::manifest::Kind::Plugin);
    decisions::decide_pages(plugins, &found.manifest.id, asked, &pages).unwrap();
}

/// Every permission `found` asks for approved, as `hyscribe plugin grants
/// --approve-all` approves them.
pub(crate) fn approve_every(found: &hyscribe_ext::installed::Installed) {
    use hyscribe_ext::decisions;
    let every = hyscribe_ext::items::of(&found.manifest);
    let asked = decisions::Asked {
        approve: &every,
        refuse: &Default::default(),
        seen: None,
        user: 0,
        at: decisions::now(),
    };
    let plugins = found.folder.parent().unwrap();
    decisions::decide(plugins, &found.manifest.id, asked).unwrap();
}

/// [`install`] with no permission decided.
pub(crate) fn install_undecided(plugins: &Path) -> std::path::PathBuf {
    install_undecided_as(plugins, MANIFEST)
}

/// [`install`] with the wide time limits a manifest may ask for, for a test
/// that loads the extension and does not test the limits: a busy machine
/// does not end its calls. The Plugins screen lists such a manifest's limits.
pub(crate) fn install_wide(plugins: &Path) -> std::path::PathBuf {
    install_as(plugins, &wide_manifest())
}

/// The test extension's manifest with the limits of [`install_wide`].
pub(crate) fn wide_manifest() -> String {
    format!("{MANIFEST}\n[limits]\ncall_ms = 500\nrequest_ms = 2000\n")
}

fn install_undecided_as(plugins: &Path, manifest: &str) -> std::path::PathBuf {
    let folder = plugins.join("hyscribe-test");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("hyscribe.ext.toml"), manifest).unwrap();
    std::fs::write(folder.join("extension.wasm"), guest::component()).unwrap();
    folder
}

pub(super) fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// The scratch database with `reference/reads/content.sql` added.
pub(crate) async fn reads_content() -> Database {
    content_reads(include_str!("../../../../reference/reads/content.sql")).await
}

/// The scratch database with the default install and `content`.
pub(crate) async fn content_reads(content: &str) -> Database {
    theme::tests::content_db(content).await
}

/// `WP_Query`'s answer to each case of `reference/post-query/golden.sh`: the
/// posts in order, how many and the pages, over either database; but a meta
/// key is matched exactly (docs/COMPATIBILITY.md), so `PRICE` is not `price`
/// and finds the sticky post alone.
#[tokio::test(flavor = "multi_thread")]
async fn posts_are_listed_as_wp_query_lists_them() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = include_str!("../../../../reference/post-query/content.sql");
    let config = content_reads(content).await;
    hyscribe_db::cache::flush(&config);
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let asker = query::Asker {
        admin: false,
        user: 0,
        private_posts: false,
        private_pages: false,
        statuses: Vec::new(),
    };
    let registered = |name: &str| match name {
        "category" => Some(true),
        "post_tag" => Some(false),
        _ => None,
    };
    let golden = include_str!("../../tests/golden/post-query.tsv");
    let mut wrong = Vec::new();
    for line in golden.lines() {
        let (args, php) = line.split_once('\t').unwrap();
        let expected = match args {
            r#"{"meta_key":"PRICE"}"# => r#"{"ids":[905],"found":0,"pages":0}"#,
            _ => php,
        };
        let asked = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let mut read = Read::Shadow(&db);
        let time = std::time::Duration::from_secs(60);
        let until = std::time::Instant::now() + time;
        let allowance = hyscribe_db::Allowance {
            time,
            until: Some(until),
        };
        let found = posts_asked(&mut read, &asked, &asker, &registered, (until, allowance)).await;
        let ours = found.unwrap().map(|found| {
            let ids: Vec<u64> = found.posts.iter().map(|post| post.id).collect();
            let (total, pages) = (found.total, found.max_pages);
            format!(r#"{{"ids":{ids:?},"found":{total},"pages":{pages}}}"#).replace(' ', "")
        });
        if ours.as_deref() != Some(expected) {
            wrong.push(format!("{args}\n  PHP {php}\n  ours {ours:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(golden.lines().count(), 146);
}

/// The read session of the scratch database.
pub(super) async fn reader() -> hyscribe_db::Db {
    hyscribe_db::Db::connect(&saves()).await.unwrap()
}

/// A read connection to a site no other test shares, by its table prefix,
/// so what its object cache hears of is this test's alone.
async fn own_site() -> hyscribe_db::Db {
    let config = Database {
        prefix: hyscribe_config::Prefix::new("counted_").unwrap(),
        ..saves()
    };
    hyscribe_db::Db::connect(&config).await.unwrap()
}

pub(super) fn saves() -> Database {
    Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    }
}

/// The autoload `name` is stored with.
async fn autoloaded(writer: &Writer, name: &str) -> Option<String> {
    let mut write = writer.begin().await.unwrap();
    write.option_autoload(name).await.unwrap()
}

/// A page view's calls each commit on their own; options are read and
/// written as `get_option()` and its kin do, autoload as asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_view_s_calls_commit_each_on_its_own() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let reader = reader().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let writer = Arc::new(
        Writer::open(&saves(), Mode::Primary)
            .await
            .unwrap()
            .unwrap(),
    );
    let run = |call: fn(&Live) -> Result<Value, String>| {
        let live = Live(
            Through::Own(
                Some(writer.clone()),
                reader.clone(),
                None,
                Handle::current(),
            ),
            None,
            Arc::default(),
            Arc::default(),
            Arc::default(),
            None,
            None,
            Arc::default(),
            None,
            Arc::default(),
            None,
            None,
        );
        tokio::task::spawn_blocking(move || call(&live))
    };
    // The reader's cached answers follow the extension's own commits.
    let hooks = async || reader.option("ext_hooks").await.unwrap();
    assert_eq!(hyscribe_testkit::cache::cached(&reader, &hooks).await, None);
    let missing = run(|live| {
        live.get_option("ext_hooks")
            .map(|v| Value::Bool(v.is_some()))
    });
    assert_eq!(missing.await.unwrap(), Ok(Value::Bool(false)));
    let added = run(|live| {
        live.add_option("ext_hooks", text("on"), Some(true))
            .map(Value::Bool)
    });
    assert_eq!(added.await.unwrap(), Ok(Value::Bool(true)));
    assert_eq!(
        autoloaded(&writer, "ext_hooks").await.as_deref(),
        Some("on")
    );
    assert_eq!(hooks().await.as_deref(), Some(&b"on"[..]));
    let again = run(|live| {
        live.add_option("ext_hooks", text("x"), None)
            .map(Value::Bool)
    });
    assert_eq!(again.await.unwrap(), Ok(Value::Bool(false)));
    let read = run(|live| live.get_option("ext_hooks").map(Option::unwrap_or_default));
    assert_eq!(read.await.unwrap(), Ok(text("on")));
    let off = run(|live| {
        live.update_option("ext_hooks", text("off"), Some(false))
            .map(Value::Bool)
    });
    assert_eq!(off.await.unwrap(), Ok(Value::Bool(true)));
    assert_eq!(
        autoloaded(&writer, "ext_hooks").await.as_deref(),
        Some("off")
    );
    let kept = run(|live| {
        live.update_option("ext_hooks", text("x"), None)
            .map(Value::Bool)
    });
    assert_eq!(kept.await.unwrap(), Ok(Value::Bool(true)));
    assert_eq!(
        autoloaded(&writer, "ext_hooks").await.as_deref(),
        Some("off")
    );
    let deleted = run(|live| live.delete_option("ext_hooks").map(Value::Bool));
    assert_eq!(deleted.await.unwrap(), Ok(Value::Bool(true)));
    assert_eq!(hooks().await, None);
    let gone = run(|live| live.delete_option("ext_hooks").map(Value::Bool));
    assert_eq!(gone.await.unwrap(), Ok(Value::Bool(false)));
    let protected = run(|live| {
        live.update_option("alloptions", text("x"), None)
            .map(Value::Bool)
    });
    assert_eq!(
        protected.await.unwrap(),
        Err("Refused(\"protected option\")".into())
    );
}

/// An extension's option writes are sanitized as PHP's `update_option()` and
/// `add_option()` do, the settings error dropped; its own options are kept.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_option_writes_are_sanitized() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_, live) = scratch(Theme::new(true), None).await;
    let read = |name: &'static str| {
        asked(&live, move |live| {
            live.get_option(name)
                .unwrap()
                .unwrap_or_default()
                .to_php_string()
        })
    };
    let update = |name: &'static str, value: &'static str| {
        asked(&live, move |live| {
            live.update_option(name, text(value), None).unwrap()
        })
    };
    // An URL PHP refuses is stored as it answers; a count is an integer.
    assert!(update("home", "HTTP://Example.test").await);
    assert_eq!(read("home").await, b"http://Example.test");
    assert!(update(" posts_per_page ", "-5").await);
    assert_eq!(read("posts_per_page").await, b"5");
    // add_option() sanitizes too.
    asked(&live, |live| live.delete_option("posts_per_rss").unwrap()).await;
    let added = asked(&live, |live| {
        live.add_option("posts_per_rss", text("-7"), None).unwrap()
    });
    assert!(added.await);
    assert_eq!(read("posts_per_rss").await, b"7");
    // A value PHP cannot sanitize is an error, nothing stored.
    let array = asked(&live, |live| {
        let array = Value::Array(vec![(Key::Int(0), text("http://x"))]);
        live.update_option("home", array, None)
    });
    assert!(array.await.is_err());
    let array = asked(&live, |live| {
        let array = Value::Array(vec![(Key::Int(0), text("http://x"))]);
        live.add_option("ext_array", array.clone(), None)
            .and_then(|_| live.add_option("home", array, None))
    });
    assert!(array.await.is_err());
    // An option of the extension's own is stored as given.
    assert!(update("ext_own", " -5 ").await);
    assert_eq!(read("ext_own").await, b" -5 ");
}

/// `$postarr` read as `wp_insert_post()` reads it: each field unslashed,
/// numbers cast, the meta kept slashed.
#[test]
fn postarr_fields_are_read_unslashed() {
    let postarr = hyscribe_phpser::json_decode(
        br#"{"post_type":"ext_item","post_title":"T\\'","post_content":"C","post_content_filtered":"F","post_excerpt":"E","post_status":"publish","post_name":"n","post_parent":"3","menu_order":-2,"comment_status":"open","ping_status":"closed","post_password":"p","post_date":"2026-01-01 00:00:00","post_date_gmt":"2026-01-01 01:00:00","meta_input":{"_ext":"a\\'b"}}"#,
    )
    .unwrap();
    let mut args = PostArgs::default();
    given(&postarr, &mut args);
    let meta = meta_input(&postarr);
    let texts = [
        args.title,
        args.content,
        args.content_filtered,
        args.excerpt,
        args.name.unwrap(),
        args.password,
    ];
    assert_eq!(
        texts,
        [&b"T'"[..], b"C", b"F", b"E", b"n", b"p"].map(<[u8]>::to_vec)
    );
    let words = [
        args.post_type,
        args.status,
        args.comment_status,
        args.ping_status,
        args.date,
        args.date_gmt,
    ];
    let expected = [
        "ext_item",
        "publish",
        "open",
        "closed",
        "2026-01-01 00:00:00",
        "2026-01-01 01:00:00",
    ];
    assert_eq!(words, expected.map(String::from));
    assert_eq!((args.parent, args.menu_order), (3, -2));
    assert_eq!(meta, [("_ext".to_string(), text("a\\'b"))]);
    let mut args = PostArgs::default();
    given(&text("x"), &mut args);
    let meta = meta_input(&text("x"));
    assert_eq!((args.name, args.parent, meta.len()), (None, 0, 0));
    // An update changes the fields given only.
    let mut kept = PostArgs {
        title: b"Kept".to_vec(),
        parent: 4,
        ..PostArgs::default()
    };
    let changed = hyscribe_phpser::json_decode(br#"{"ID":4,"post_content":"New"}"#).unwrap();
    given(&changed, &mut kept);
    assert_eq!(
        (kept.title, kept.content, kept.parent),
        (b"Kept".to_vec(), b"New".to_vec(), 4)
    );
}

/// An extension's posts are written in two steps, either of which can
/// stop the insert, and `current_time()` reads the site's time zone.
#[tokio::test(flavor = "multi_thread")]
async fn posts_and_the_clock_go_through_wordpress_s_functions() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let reader = reader().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    let writer = writer.map(Arc::new);
    let live = |writer: Option<Arc<Writer>>| {
        Live(
            Through::Own(writer, reader.clone(), None, Handle::current()),
            None,
            Arc::default(),
            Arc::default(),
            Arc::default(),
            None,
            Some(posting()),
            Arc::default(),
            None,
            Arc::default(),
            None,
            None,
        )
    };
    let (online, offline) = (live(writer.clone()), live(None));
    // The language is the site's own setting, which PHP's sanitizing would
    // refuse with no language installed: written as the admin screens do.
    let language = writer.clone().unwrap();
    let answers = tokio::task::spawn_blocking(move || {
        let json = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        let draft = json(r#"{"post_type":"ext_item","post_title":"A","post_parent":"0"}"#);
        let own = |args: &str| OwnType {
            name: "ext_item".into(),
            args: json(args),
            taxonomies: Vec::new(),
            statuses: Vec::new(),
        };
        let public = NewPost::Own(own(r#"{"public":true}"#), Vec::new());
        let queried = NewPost::Own(own(r#"{"query_var":"x"}"#), Vec::new());
        let private = concat!(
            r#"{"post_type":"ext_item","post_title":"P","post_status":"private","#,
            r#""post_password":"x","to_ping":" http://a.test/t ftp://b.test\nhttps://c.test/u "}"#
        );
        let posts = [
            online.insert_post(&draft, &queried),
            online.insert_post(&json(r#"{"post_status":"ext_gone"}"#), &public),
            online.insert_post(&draft, &public),
            online.insert_post(&json(private), &public),
        ];
        let set = |name: &str, value: &str| {
            online.update_option(name, text(value), None).unwrap();
        };
        set("permalink_structure", "/%postname%/");
        let published =
            json(r#"{"post_type":"ext_item","post_title":"B","post_status":"publish"}"#);
        let pretty = online.insert_post(&published, &public);
        set("permalink_structure", "");
        let invalid = Value::Array(vec![
            (Key::String(b"post_type".to_vec()), text("ext_item")),
            (Key::String(b"post_title".to_vec()), text("Bad")),
            (Key::String(b"guid".to_vec()), Value::String(vec![0xff])),
        ]);
        let stopped = online.insert_post(&invalid, &public);
        let own = OwnType {
            name: "ext_item".into(),
            args: json(r#"{"public":true}"#),
            taxonomies: vec![OwnTaxonomy {
                name: "ext_kind".into(),
                hierarchical: true,
                object_types: vec!["ext_item".into()],
                counter: None,
                default_term: false,
            }],
            statuses: Vec::new(),
        };
        let id = *posts[2].as_ref().unwrap();
        let terms = term_writes(&online, id);
        let change = json(&format!(r#"{{"ID":{id},"post_title":"C"}}"#));
        let edits = [
            online.update_post(&change, &saved(&own)).map(|_| true),
            online
                .update_post(&json(r#"{"ID":999999}"#), &saved(&own))
                .map(|_| true),
            online.remove_post(id, ("ext_item", Some(&own)), Removal::Trash),
            online.remove_post(id, ("ext_item", Some(&own)), Removal::Untrash),
            online.remove_post(id, ("ext_item", Some(&own)), Removal::Delete(true)),
            online.remove_post(id, ("ext_item", Some(&own)), Removal::Trash),
            online.untrash_page(999_999),
        ];
        let options = [
            online
                .update_user_option("ext", text("a"), false)
                .map(Value::Bool),
            online.user_option("ext").map(Option::unwrap_or_default),
            online
                .user_option("ext_none")
                .map(|none| Value::Bool(none.is_none())),
        ];
        set("gmt_offset", "2");
        let times = [
            online.current_time("timestamp", false),
            online.current_time("U", true),
            online.current_time("mysql", false),
            online.current_time("Y", true),
            offline.current_time("U", false),
        ];
        let date = |call| online.date(&call);
        let mut dates = vec![
            date(DateCall::WpDate("H".into(), Some(0))),
            date(DateCall::ToGmt("1970-01-01 02:00:00".into(), "H".into())),
        ];
        let lang = |value: &str| {
            Handle::current().block_on(async {
                let mut write = language.begin().await.unwrap();
                update_option(&mut write, "WPLANG", &text(value), None)
                    .await
                    .unwrap();
                write.commit().await.unwrap();
            })
        };
        lang("de_DE");
        dates.extend([
            date(DateCall::WpDate("D H".into(), Some(0))),
            date(DateCall::DateI18n("F H".into(), Some(0), false)),
            date(DateCall::Mysql2Date(
                "l H".into(),
                "1970-01-01 02:00:00".into(),
                true,
            )),
            date(DateCall::Mysql2Date(
                "H".into(),
                "1970-01-01 02:00:00".into(),
                false,
            )),
            date(DateCall::FromGmt("1970-01-01 00:00:00".into(), "H".into())),
        ]);
        lang("");
        (
            (posts, [pretty, stopped], times),
            (edits, options, dates),
            terms,
        )
    });
    let ((posts, more, times), (edits, options, dates), terms) = answers.await.unwrap();
    let error = |code: &str| Ok(Termed::Error(code.into(), 0));
    let [shoes, boots] = [&terms[0], &terms[1]].map(|ids| match ids {
        Ok(Termed::Ids(term_id, _)) => *term_id,
        other => panic!("{other:?}"),
    });
    assert_eq!(
        terms[2..10],
        [
            error("empty_term_name"),
            error("missing_parent"),
            error("invalid_term_name"),
            Ok(Termed::Error("term_exists".into(), shoes)),
            error("duplicate_term_slug"),
            error("invalid_term"),
            Ok(Termed::Deleted(true)),
            Ok(Termed::Deleted(false)),
        ]
    );
    assert!(
        matches!(&terms[10], Ok(Termed::Set(set)) if set.len() == 2),
        "{terms:?}"
    );
    assert!(boots > shoes);
    let refused = Err("Refused(\"invalid_post\")".to_string());
    assert_eq!(
        edits,
        [
            Ok(true),
            refused,
            Ok(true),
            Ok(true),
            Ok(true),
            Ok(false),
            Ok(false)
        ]
    );
    assert_eq!(
        options,
        [Ok(Value::Bool(true)), Ok(text("a")), Ok(Value::Bool(true))]
    );
    // English names in another locale too, as PHP without its language files.
    let expected = [
        "02",
        "00",
        "Thu 02",
        "January 00",
        "Thursday 02",
        "02",
        "02",
    ];
    assert_eq!(dates, expected.map(|date| Ok(text(date))));
    let unported =
        |result: &Result<u64, String>| result.as_ref().is_err_and(|e| e.starts_with("Unported"));
    assert!(unported(&posts[0]) && unported(&posts[1]), "{posts:?}");
    assert!(posts[2].as_ref().is_ok_and(|id| *id > 0), "{posts:?}");
    // A private post of its own type, its password emptied as PHP's
    // `wp_insert_post()` empties it, its pings as `sanitize_trackback_urls()`
    // leaves them.
    let private = *posts[3].as_ref().unwrap();
    let stored = reader.post(private).await.unwrap().unwrap();
    assert_eq!(
        (stored.status.as_str(), &stored.password[..]),
        ("private", &b""[..])
    );
    let (to_ping, _) = reader.post_pings(private).await.unwrap().unwrap();
    assert_eq!(to_ping, b"http://a.test/t\nhttps://c.test/u");
    let [pretty, stopped] = more;
    let pretty = pretty.unwrap();
    let saved = reader.post(pretty).await.unwrap().unwrap();
    assert_eq!(saved.guid, b"http://127.0.0.1:8081/ext_item/b/");
    let err = stopped.unwrap_err();
    assert!(err.starts_with("InvalidText"), "{err}");
    let now = crate::now();
    let int = |answer: &Result<Value, String>| match answer {
        Ok(Value::Int(n)) => *n,
        _ => 0,
    };
    assert!((now + 7200 - int(&times[0])).abs() <= 5, "{times:?}");
    assert!((now - int(&times[1])).abs() <= 5, "{times:?}");
    let local = format_unix("Y-m-d H", now + 7200, Zone::Utc);
    assert!(matches!(&times[2], Ok(Value::String(at)) if at.starts_with(local.as_bytes())));
    let year = format_unix("Y", now, Zone::Utc).into_bytes();
    assert_eq!(times[3], Ok(Value::String(year)));
    assert!((now + 7200 - int(&times[4])).abs() <= 5, "{times:?}");
}

/// A request's extensions write posts as the request's user: the REST
/// route's, the page's or the screen's, within a write count, and what a
/// request wrote is not a page to keep.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_writes_its_posts_as_its_user() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let site = crate::tests::classic::site_on(&saves(), "").await;
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    let writer = Arc::new(writer.unwrap());
    let made = |path: &str| {
        let theme = Arc::new(Theme::at(path));
        theme.read_from(&site);
        let viewer = Arc::new(Viewer::default());
        let held = Arc::new(Held::default());
        let through = Through::Own(
            Some(writer.clone()),
            site.db.clone(),
            None,
            Handle::current(),
        );
        let live = Live(
            through,
            None,
            theme,
            Arc::default(),
            viewer.clone(),
            None,
            None,
            held.clone(),
            None,
            Arc::default(),
            None,
            None,
        );
        (Arc::new(live), viewer, held)
    };
    let (page, viewer, held) = made("/");
    let (screen, person, _) = made("/hs-admin/edit");
    let json = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let own = OwnType {
        name: "ext_item".into(),
        args: json(r#"{"public":true}"#),
        taxonomies: Vec::new(),
        statuses: Vec::new(),
    };
    let draft = json(r#"{"post_type":"ext_item","post_title":"A","post_name":"given"}"#);
    let new = NewPost::Own(own.clone(), Vec::new());
    assert_eq!(asked(&page, |live| live.serving()).await, Some("page"));
    // A visitor is sent from a screen to log in, and is served none.
    assert_eq!(asked(&screen, |live| live.serving()).await, Some("page"));
    person.log_in(1, true);
    assert_eq!(asked(&screen, |live| live.serving()).await, Some("admin"));
    // Ajax and form posts are no screen, whoever sends them.
    for path in [
        "/hs-admin/admin-ajax",
        "/hs-admin/admin-post",
        "/wp-admin/admin-ajax.php",
    ] {
        let (sent, person, _) = made(path);
        for user in [0, 1] {
            person.log_in(user, true);
            let kind = asked(&sent, |live| live.serving()).await;
            assert_eq!(kind, Some("page"), "{path} {user}");
        }
    }
    let kept = || held.1.load(std::sync::atomic::Ordering::Relaxed);
    assert!(!kept());
    // A visitor writes as user 0.
    let insert = |draft: &Value, new: &NewPost| {
        let (draft, new) = (draft.clone(), new.clone());
        asked(&page, move |live| live.insert_post(&draft, &new))
    };
    let read = async |id| asked(&page, move |live| live.post(id)).await;
    let id = insert(&draft, &new).await.unwrap();
    assert!(kept());
    let post = read(id).await.unwrap().unwrap();
    assert_eq!((post.author, post.name.as_str()), (0, "given"));
    // The user logged in to the page is the author.
    viewer.log_in(1, true);
    let id = insert(&draft, &new).await.unwrap();
    assert_eq!(read(id).await.unwrap().unwrap().author, 1);
    // A status the extension registered is served on an insert, and one it
    // did not register is not.
    let on_hold = json(r#"{"post_type":"ext_item","post_title":"A","post_status":"ext_hold"}"#);
    let refused = insert(&on_hold, &new).await.unwrap_err();
    assert!(refused.contains("did not register"), "{refused}");
    let registered = OwnType {
        statuses: vec![OwnStatus {
            name: "ext_hold".into(),
            public: false,
            searched: false,
        }],
        ..own.clone()
    };
    let kept = insert(&on_hold, &NewPost::Own(registered, Vec::new()))
        .await
        .unwrap();
    assert_eq!(read(kept).await.unwrap().unwrap().status, "ext_hold");
    // A REST route's user writes too, and the other writes follow.
    viewer.set(1, Arc::new(|_: &str, _: &[Value]| true));
    assert_eq!(asked(&page, |live| live.serving()).await, Some("rest"));
    let change = json(&format!(r#"{{"ID":{id},"post_title":"B"}}"#));
    // The admin has two more filters of a GUID.
    let (again, of) = (change.clone(), saved(&own));
    let updated = asked(&screen, move |live| live.update_post(&again, &of)).await;
    assert_eq!(updated, Ok(id));
    let guid = site.db.post(id).await.unwrap().unwrap().guid;
    let guid = String::from_utf8(guid).unwrap();
    assert!(guid.contains("&#38;p="), "{guid}");
    let edits = asked(&page, {
        let own = own.clone();
        move |live| {
            (
                live.update_post(&change, &saved(&own)),
                live.remove_post(id, ("ext_item", Some(&own)), Removal::Trash),
                live.remove_post(id, ("ext_item", Some(&own)), Removal::Delete(true)),
            )
        }
    })
    .await;
    assert_eq!(edits, (Ok(id), Ok(true), Ok(true)));
    // Its comments too: an order's note as it is given, a new one held as
    // one of a person who never commented.
    let comment = |data: Value, new| asked(&page, move |live| live.insert_comment(&data, new));
    let note = |approved: u8| {
        json(&format!(
            r#"{{"comment_post_ID":{kept},"comment_type":"order_note","comment_author":"Shop","comment_content":"Paid {approved}","comment_approved":{approved}}}"#
        ))
    };
    let approved = async |id| site.db.comment_approved(id).await.unwrap();
    let given = comment(note(1), false).await.unwrap().unwrap();
    assert_eq!(approved(given).await.as_deref(), Some("1"));
    let held_back = comment(note(0), false).await.unwrap().unwrap();
    assert_eq!(approved(held_back).await.as_deref(), Some("0"));
    let checked = comment(note(2), true).await.unwrap().unwrap();
    assert_eq!(approved(checked).await.as_deref(), Some("0"));
    let again = comment(note(2), true).await.unwrap();
    assert_eq!(again, Err("comment_duplicate".into()));
    // Who may list users is told of one an open transaction changed.
    let list = UserList {
        query: hyscribe_model::UserQuery {
            include: vec![1],
            ..Default::default()
        },
        counted: true,
        fields: hyscribe_ext::lists::UserFields::All,
        login: false,
        email: false,
        time: std::time::Duration::from_secs(5),
        meta: None,
    };
    let lists = || Grants {
        user_queries: true,
        ..Grants::default()
    };
    let named = async |live: &Arc<Live>| {
        let list = list.clone();
        let users = asked(live, move |live| live.list_users(&list, &lists())).await;
        let users = users.unwrap().unwrap();
        let results = users.get_str("results").unwrap().as_array().unwrap();
        let shown = results[0].1.get_str("display_name");
        (shown.cloned(), users.get_str("total_users").cloned())
    };
    let begun = asked(&page, |live| {
        let begun = live.begin("ext").unwrap();
        let data = user_data(1, &[("display_name".into(), "In it".into())]).unwrap();
        let changed = live.ask(Box::new(move |write| {
            Box::pin(async move { wp_update_user(write, &data).await })
        }));
        changed.unwrap();
        begun
    })
    .await;
    let one = Some(Value::Int(1));
    assert_eq!(named(&page).await, (Some(text("In it")), one.clone()));
    asked(&page, move |live| live.rollback(begun)).await;
    assert_eq!(named(&page).await, (Some(text("admin")), one));
    // A request writes a bounded number of times.
    held.2
        .store(MAX_POST_WRITES, std::sync::atomic::Ordering::Relaxed);
    let full = insert(&draft, &new).await.unwrap_err();
    assert!(full.contains("at most 500"), "{full}");
    let full = comment(note(1), false).await.unwrap_err();
    assert!(full.contains("at most 500"), "{full}");
    let kind = OwnTaxonomy {
        name: "ext_kind".into(),
        hierarchical: true,
        object_types: Vec::new(),
        counter: None,
        default_term: false,
    };
    let terms = asked(&page, move |live| {
        live.write_terms(&TermCall::Delete(kind, 1))
    });
    assert!(terms.await.unwrap_err().contains("at most 500"));
    // Who may not list users is told of none.
    viewer.set(1, Arc::new(|_: &str, _: &[Value]| false));
    let users = asked(&page, move |live| live.list_users(&list, &lists())).await;
    assert_eq!(users, Ok(None));
}

/// The term writes of an extension's own hierarchical taxonomy over its
/// post `post`, each of PHP's errors among them.
fn term_writes(live: &Live, post: u64) -> Vec<Result<Termed, String>> {
    let own = OwnTaxonomy {
        name: "ext_cat".into(),
        hierarchical: true,
        object_types: vec!["ext_item".into()],
        counter: None,
        default_term: false,
    };
    let args = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let insert = |name: &str, given: &str| TermCall::Insert(own.clone(), name.into(), args(given));
    let shoes = live.write_terms(&insert("Shoes", "{}"));
    let boots = live.write_terms(&insert("Boots", r#"{"description":"Tall"}"#));
    let id = |ids: &Result<Termed, String>| match ids {
        Ok(Termed::Ids(term_id, _)) => *term_id,
        _ => 0,
    };
    let (shoes_id, boots_id) = (id(&shoes), id(&boots));
    let calls = [
        insert("", "{}"),
        insert("A", r#"{"parent":999999}"#),
        insert("<p></p>", "{}"),
        insert("Shoes", "{}"),
        TermCall::Update(own.clone(), boots_id, args(r#"{"slug":"shoes"}"#)),
        TermCall::Update(own.clone(), 999_999, args(r#"{"name":"B"}"#)),
        TermCall::Delete(own.clone(), shoes_id),
        TermCall::Delete(own.clone(), 999_999),
        TermCall::SetObject(
            own,
            post,
            vec![Value::Int(boots_id.cast_signed()), text("Sandals")],
            false,
        ),
    ];
    let mut written = vec![shoes, boots];
    written.extend(calls.iter().map(|call| live.write_terms(call)));
    written
}

/// `$commentdata` as the write takes it: texts unslashed, the status as
/// text, and a date only where one is given; a refusal as PHP's code.
#[test]
fn comment_data_is_taken_as_php_takes_it() {
    let data = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let given = data(
        r#"{"comment_post_ID":7,"comment_author":"O\\'Neil","comment_content":"a\\\\b","comment_type":"review","comment_approved":0,"comment_date":"2026-12-01 10:00:00","comment_karma":3,"comment_parent":2,"user_id":4,"comment_author_email":"a@b.test","comment_author_url":"u","comment_author_IP":"::1","comment_agent":"x"}"#,
    );
    let comment = comment_of(&given);
    assert_eq!(
        (
            comment.post_id,
            comment.parent,
            comment.user_id,
            comment.karma
        ),
        (7, 2, 4, 3)
    );
    assert_eq!(comment.author, b"O'Neil");
    assert_eq!(comment.content, b"a\\b");
    assert_eq!(comment.approved.as_deref(), Some("0"));
    assert_eq!(comment.date.as_deref(), Some("2026-12-01 10:00:00"));
    assert_eq!(comment.date_gmt, None);
    assert_eq!(comment.comment_type, "review");
    let status = data(r#"{"comment_approved":"spam"}"#);
    assert_eq!(comment_of(&status).approved.as_deref(), Some("spam"));
    assert_eq!(comment_of(&data("{}")).approved, None);
}

/// What a term write answers: PHP's `WP_Error` codes, or a failure for
/// what is not ported.
#[test]
fn term_writes_answer_php_s_errors() {
    let answer = |written: Result<(), TermError>| termed(written, |()| Termed::Deleted(true));
    assert!(matches!(answer(Ok(())), Ok(Termed::Deleted(true))));
    let slug = answer(Err(TermError::DuplicateSlug(b"a".to_vec())));
    assert!(matches!(slug, Ok(Termed::Error(code, 0)) if code == "duplicate_term_slug"));
    let unported = answer(Err(TermError::Unported("splitting")));
    assert!(matches!(unported, Err(TermError::Unported("splitting"))));
}

/// Transients, meta and roles are read and written as WordPress's
/// functions do, site transients apart, meta of each kind of object.
#[tokio::test(flavor = "multi_thread")]
async fn transients_meta_and_roles_go_through_wordpress_s_functions() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let reader = reader().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    let live = Live(
        Through::Own(
            writer.map(Arc::new),
            reader.clone(),
            None,
            Handle::current(),
        ),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let answers = tokio::task::spawn_blocking(move || {
        let post = ObjectKind::Post;
        let transients = [
            format!(
                "{:?}",
                live.set_transient("ext_cache", text("a"), 60, false)
            ),
            format!("{:?}", live.set_transient("ext_site", text("s"), 0, true)),
            format!("{:?}", live.get_transient("ext_cache", false)),
            format!("{:?}", live.get_transient("ext_site", true)),
            format!("{:?}", live.get_transient("ext_site", false)),
            format!("{:?}", live.delete_transient("ext_cache", false)),
            format!("{:?}", live.delete_transient("ext_site", true)),
            format!("{:?}", live.get_transient("ext_site", true)),
        ];
        let meta = [
            format!(
                "{:?}",
                live.add_meta(post, 1, "_ext", text("a"), true)
                    .map(|id| id.is_some())
            ),
            format!("{:?}", live.add_meta(post, 1, "_ext", text("b"), true)),
            format!(
                "{:?}",
                live.update_meta(post, 1, "_ext", text("b"), Some(text("a")))
            ),
            format!("{:?}", live.get_meta(post, 1, "_ext")),
            format!(
                "{:?}",
                live.update_meta(ObjectKind::User, 1, "_ext", text("u"), None)
            ),
            format!("{:?}", live.get_meta(ObjectKind::User, 1, "_ext")),
            format!("{:?}", live.delete_meta(post, 1, "_ext", Some(text("x")))),
            format!("{:?}", live.delete_meta(post, 1, "_ext", None)),
            format!("{:?}", live.get_meta(post, 1, "_ext")),
            format!("{:?}", live.get_meta(ObjectKind::Term, 1, "_ext")),
            format!(
                "{:?}",
                live.add_meta(ObjectKind::Comment, 0, "_ext", text("c"), false)
            ),
        ];
        let read = [("read".to_string(), true)];
        let roles = [
            format!("{:?}", live.add_role("ext_manager", "Ext Manager", &read)),
            format!("{:?}", live.role_cap("ext_manager", "ext_cap", Some(true))),
            format!("{:?}", live.role_cap("ext_manager", "read", None)),
            format!("{:?}", live.role("ext_manager")),
            format!("{:?}", live.editable_roles()),
            format!("{:?}", live.remove_role("ext_manager")),
            format!("{:?}", live.role("ext_manager")),
        ];
        (transients.join(" "), meta.join(" "), roles.join(" "))
    });
    let (transients, meta, roles) = answers.await.unwrap();
    let expected_roles = concat!(
        r#"Ok(true) Ok(true) Ok(true) Ok(Some([("ext_cap", true)])) "#,
        r#"Ok([("administrator", "Administrator"), ("editor", "Editor"), ("author", "Author"), "#,
        r#"("contributor", "Contributor"), ("subscriber", "Subscriber"), ("ext_manager", "Ext Manager")]) "#,
        r#"Ok(true) Ok(None)"#
    );
    assert_eq!(roles, expected_roles);
    assert_eq!(
        transients,
        "Ok(true) Ok(true) Ok(Some(String([97]))) Ok(Some(String([115]))) Ok(None) Ok(true) Ok(true) Ok(None)"
    );
    assert_eq!(
        meta,
        "Ok(true) Ok(None) Ok(true) Ok([String([98])]) Ok(true) Ok([String([117])]) Ok(false) Ok(true) Ok([]) Ok([]) Ok(None)"
    );
}

/// Markup held from an extension without `[admin] scripts` passes the admin's
/// kses list, which keeps a form's fields and drops script; a request that
/// set no screen is none, one for an hs-admin screen is one.
#[test]
fn held_markup_passes_the_admin_list() {
    let live = |theme: Theme| {
        let (sender, _) = mpsc::channel(1);
        Live(
            Through::Action(sender, Arc::default()),
            None,
            Arc::new(theme),
            Arc::default(),
            Arc::default(),
            None,
            None,
            Arc::default(),
            None,
            Arc::default(),
            None,
            None,
        )
    };
    assert!(live(Theme::at("/hs-admin/index.php")).admin_screen());
    assert!(!live(Theme::at("/hs-admin/admin-ajax.php")).admin_screen());
    // Ajax's answers go into the open screen; `admin-post.php`'s do not.
    assert!(live(Theme::at("/hs-admin/admin-ajax.php")).admin_ajax());
    assert!(!live(Theme::at("/hs-admin/index.php")).admin_ajax());
    assert!(!live(Theme::at("/hs-admin/admin-post.php")).admin_ajax());
    let (sender, _) = mpsc::channel(1);
    let live = Live(
        Through::Action(sender, Arc::default()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    assert!(!live.admin_screen());
    let held = live.admin_markup(b"<p onclick=\"x()\">a</p><script>b</script><input name=\"n\">");
    assert_eq!(held, b"<p>a</p><input name=\"n\">");
}

/// An extension's request goes through the site's client with WordPress's
/// user agent; without a client, or from an action, it fails.
#[tokio::test(flavor = "multi_thread")]
async fn requests_go_through_the_site_s_client() {
    let reader = reader().await;
    let pages = Arc::new(crate::rest::tests::url_details::Pages::default());
    let client =
        hyscribe_fetch::Client::new(hyscribe_fetch::RootCertStore::empty(), pages, Arc::new(()));
    let outbound = Outbound(
        Some(Arc::new(client)),
        "http://home.test".into(),
        Handle::current(),
    );
    let live = Live(
        Through::Own(None, reader.clone(), None, Handle::current()),
        Some(outbound),
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let request = |url: &str| Outgoing {
        method: "GET".into(),
        url: url.into(),
        headers: Vec::new(),
        body: Vec::new(),
        timeout: 5,
    };
    let answers = tokio::task::spawn_blocking(move || {
        let page = live.fetch(&request("http://pages.test/agent"), &|_| true);
        let lost = live.fetch(&request("http://nowhere.test/"), &|_| true);
        let (sender, _) = mpsc::channel(1);
        let acting = Live(
            Through::Action(sender, Arc::default()),
            None,
            Arc::default(),
            Arc::default(),
            Arc::default(),
            None,
            None,
            Arc::default(),
            None,
            Arc::default(),
            None,
            None,
        );
        let off = acting.fetch(&request("http://pages.test/agent"), &|_| true);
        (page, lost, off)
    });
    let (page, lost, off) = answers.await.unwrap();
    let (status, _, body) = page.unwrap();
    assert_eq!(status, 200);
    let title = "<title>WordPress/7.2; http://home.test</title>";
    assert!(String::from_utf8(body).unwrap().contains(title));
    assert_eq!(lost, Err("Error { kind: Resolve, hop: 0 }".into()));
    assert_eq!(off, Err(NO_FETCHES.into()));
}

/// The auth calls answer for no one until a REST request to an
/// extension's route sets its user, then for that user.
#[tokio::test(flavor = "multi_thread")]
async fn auth_answers_for_the_rest_request_s_user() {
    let reader = reader().await;
    let viewer = Arc::new(Viewer::default());
    let live = Live(
        Through::Own(None, reader.clone(), None, Handle::current()),
        None,
        Arc::default(),
        Arc::default(),
        viewer.clone(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    assert_eq!(
        (live.current_user(), live.user_can("read", &[])),
        (0, false)
    );
    // Only an address is answered without a site.
    let named = hyscribe_ext::ContextCall::Get("get_bloginfo".into(), Vec::new());
    let unread = Err("the site is not read here".into());
    assert_eq!(live.context(&named, &|_| true), unread);
    viewer.set(
        7,
        Arc::new(|cap: &str, args: &[Value]| cap == "read" && args.is_empty()),
    );
    assert_eq!(live.current_user(), 7);
    assert!(live.user_can("read", &[]));
    assert!(!live.user_can("read", &[Value::Int(1)]));
    assert!(!live.user_can("edit_posts", &[]));
}

/// A logged in user of an hs-admin screen or a page has their own
/// capabilities on the site the request reads, the administrator all of
/// them and no one nothing.
#[tokio::test(flavor = "multi_thread")]
async fn auth_answers_for_the_logged_in_user() {
    let reader = reader().await;
    let site = crate::tests::classic::site_on(&hyscribe_testkit::fixture_database(), "").await;
    let theme = Arc::new(Theme::default());
    theme.read_from(&site);
    let viewer = Arc::new(Viewer::default());
    let live = Arc::new(Live(
        Through::Own(None, reader, None, Handle::current()),
        None,
        theme,
        Arc::default(),
        viewer.clone(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    ));
    let can = async |capability: &'static str| {
        asked(&live, move |live| live.user_can(capability, &[])).await
    };
    assert!(!can("read").await);
    assert_eq!(live.open_upload("a.png"), None);
    viewer.log_in(1, true);
    assert_eq!(live.current_user(), 1);
    assert!(can("manage_options").await);
    viewer.log_in(0, false);
    assert!(!can("read").await);
}

#[tokio::test(flavor = "multi_thread")]
async fn extension_reads_without_a_writer() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_, primary) = scratch(Theme::new(false), Some(posting())).await;
    let viewer = Viewer::default();
    viewer.log_in(1, true);
    let shadow = reading(viewer, None, None).await;
    let site = crate::tests::classic::site_on(&saves(), "").await;
    shadow.2.read_from(&site);
    let missing = Viewer::default();
    missing.log_in(999999, false);
    let unknown = reading(missing, None, None).await;
    unknown.2.read_from(&site);
    let visitor = reading(Viewer::default(), None, None).await;
    visitor.2.read_from(&site);
    asked(&primary, move |live| {
        // A post to copy is read for a signed in person alone, by its ID.
        for (live, id) in [(&visitor, 1), (&shadow, 0), (&shadow, -4), (&shadow, 1)] {
            let got = context_get(live, "get_post", &[Value::Int(id)]);
            assert_eq!(got, Ok(Value::Null), "{id}");
            let keys = context_get(live, "get_post_custom_keys", &[Value::Int(id)]);
            assert_eq!(keys, Ok(Value::Null), "{id}");
        }
        let text_id = context_get(&shadow, "get_post", &[text("1")]);
        assert_eq!(text_id, Err(UNSERVED.into()));
        let value = listed(&[text("a"), Value::Int(2)]);
        let set = |name: &str, value| live.update_option(name, value, Some(false)).unwrap();
        assert!(set("ext_option", value.clone()));
        assert_eq!(shadow.get_option("ext_option"), Ok(Some(value.clone())));
        assert_eq!(shadow.get_option("ext_missing"), Ok(None));
        assert_eq!(shadow.delete_option("ext_option"), Err(READ_ONLY.into()));
        assert_eq!(shadow.database(), live.database());
        assert!(shadow.user_can("list_users", &[]));
        assert_eq!(shadow.shown_users(), Ok(Readers::All));
        let term = context_get(&shadow, "get_term", &[Value::Int(1), text("category")]).unwrap();
        assert_eq!(term.get_str("term_id"), Some(&Value::Int(1)));
        let terms =
            hyscribe_phpser::json_decode(br#"{"taxonomy":"category","number":1,"fields":"ids"}"#)
                .unwrap();
        assert_eq!(
            context_get(&shadow, "get_terms", &[terms]),
            Ok(listed(&[Value::Int(1)]))
        );
        let user = context_get(&shadow, "get_user_by", &[text("id"), Value::Int(1)]).unwrap();
        assert_eq!(user.get_str("ID"), Some(&Value::Int(1)));
        assert_eq!(user.get_str("user_pass"), None);
        let users =
            hyscribe_phpser::json_decode(br#"{"has_published_posts":true,"number":1}"#).unwrap();
        assert_eq!(
            context_get(&shadow, "get_users", &[users]),
            Ok(listed(&[user]))
        );
        let caps = [("read".to_string(), true)];
        live.add_role("ext_manager", "Manager", &caps).unwrap();
        assert_eq!(shadow.role("ext_manager"), Ok(Some(caps.to_vec())));
        assert_eq!(shadow.role("ext_missing"), Ok(None));
        for (site, prefix) in [(false, "_transient_"), (true, "_site_transient_")] {
            live.set_transient("ext_cached", value.clone(), 600, site)
                .unwrap();
            let get = || shadow.get_transient("ext_cached", site);
            assert_eq!(get(), Ok(Some(value.clone())));
            let timeout = format!("{prefix}timeout_ext_cached");
            assert!(set(&timeout, text("1")));
            assert_eq!(get(), Ok(None));
            let option = format!("{prefix}ext_cached");
            assert_eq!(shadow.get_option(&option), Ok(Some(value.clone())));
            assert_eq!(shadow.get_option(&timeout), Ok(Some(text("1"))));
            assert_eq!(live.get_transient("ext_cached", site), Ok(None));
            assert_eq!(live.get_option(&option), Ok(None));
            assert_eq!(live.get_option(&timeout), Ok(None));
        }
        for kind in [
            ObjectKind::Post,
            ObjectKind::Term,
            ObjectKind::Comment,
            ObjectKind::User,
        ] {
            live.add_meta(kind, 1, "ext_key", value.clone(), false)
                .unwrap();
            live.add_meta(kind, 1, "ext_key", text("b"), false).unwrap();
            let expected = vec![value.clone(), text("b")];
            assert_eq!(shadow.get_meta(kind, 1, "ext_key"), Ok(expected));
            assert_eq!(shadow.get_meta(kind, 1, "EXT_KEY"), Ok(Vec::new()));
        }
        assert_eq!(shadow.user_option("ext_key"), Ok(Some(value.clone())));
        live.update_user_option("ext_key", text("local"), false)
            .unwrap();
        assert_eq!(shadow.user_option("ext_key"), Ok(Some(text("local"))));
        assert_eq!(shadow.user_option("ext_missing"), Ok(None));
        live.add_meta(ObjectKind::User, 999999, "ext_key", text("orphan"), false)
            .unwrap();
        assert_eq!(unknown.user_option("ext_key"), Ok(None));
        assert!(!unknown.user_can("list_users", &[]));
        assert_eq!(shadow.edits_user(1), Some(true));
        let year = DateCall::WpDate("Y".into(), Some(1_700_000_000));
        assert_eq!(shadow.date(&year), Ok(text("2023")));
        assert_eq!(
            shadow.set_transient("ext_new", text("x"), 0, false),
            Err(READ_ONLY.into())
        );
        live.set_transient("ext_kept", text("ok"), 0, false)
            .unwrap();
        assert!(set("_transient_timeout_ext_kept", text("1")));
        assert_eq!(
            shadow.get_transient("ext_kept", false),
            Ok(Some(text("ok")))
        );
        let args = hyscribe_phpser::json_decode(br#"{"posts_per_page":1}"#).unwrap();
        let found = shadow.query(&args, &[], QUERY_TIME).unwrap();
        assert_eq!((found.total, found.max_pages), (1, 1));
        assert_eq!(found.posts[0].id, 1);
        // Past its time a query fails, and never answers no posts.
        let over = shadow.query(&args, &[], std::time::Duration::ZERO);
        assert_eq!(
            over,
            Err(r#"DbError("the query ran past its time")"#.to_string())
        );
        assert_eq!(shadow.post(1).unwrap().unwrap().id, 1);
        assert!(shadow.post(999999).unwrap().is_none());
        let grants = hyscribe_ext::Grants {
            actions: ["ext_later".to_owned()].into_iter().collect(),
            ..hyscribe_ext::Grants::default()
        };
        live.schedule(&grants, 4_102_444_800, None, "ext_later", &[])
            .unwrap();
        assert_eq!(shadow.next_scheduled("ext_later", &[]), Some(4_102_444_800));
    })
    .await;
}

/// Shadow mode reads the configured `WP_HOME` and `WP_SITEURL` addresses
/// instead of the database rows, matching primary mode.
#[tokio::test(flavor = "multi_thread")]
async fn shadow_reads_configured_home_and_siteurl() {
    let db = Db::connect(&fixture_database()).await.unwrap();
    let site = Site::load(
        db.clone(),
        Some("http://home.test//".into()),
        Some("http://site.test/wp\\/".into()),
    )
    .await
    .unwrap()
    .with_writer(None);
    let live = Arc::new(Live(
        Through::Own(
            site.writer.clone(),
            site.db.clone(),
            None,
            Handle::current(),
        ),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    ));
    let got = asked(&live, |live| {
        (
            live.get_option("home"),
            live.get_option("siteurl"),
            live.get_option("blogname"),
        )
    })
    .await;
    assert_eq!(got.0, Ok(Some(text("http://home.test"))));
    assert_eq!(got.1, Ok(Some(text("http://site.test/wp"))));
    assert_eq!(got.2, Ok(Some(text("HyScribe Default Install"))));
    let home_only = Site::load(db, Some("http://only.test/".into()), None)
        .await
        .unwrap()
        .with_writer(None);
    let partial = Arc::new(Live(
        Through::Own(
            home_only.writer.clone(),
            home_only.db.clone(),
            None,
            Handle::current(),
        ),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    ));
    let got = asked(&partial, |live| {
        (live.get_option("home"), live.get_option("siteurl"))
    })
    .await;
    assert_eq!(got.0, Ok(Some(text("http://only.test"))));
    assert_eq!(got.1, Ok(Some(text("http://default-install.test"))));
}

/// Without a writer, or over a database it cannot write, a write fails.
#[tokio::test(flavor = "multi_thread")]
async fn calls_fail_where_nothing_can_be_written() {
    let reader = reader().await;
    let read_only = Live(
        Through::Own(None, reader.clone(), None, Handle::current()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let answer = tokio::task::spawn_blocking(move || read_only.delete_option("x"));
    assert_eq!(answer.await.unwrap(), Err(READ_ONLY.into()));
    let missing = Database {
        prefix: hyscribe_config::Prefix::new("missing_").unwrap(),
        ..fixture_database()
    };
    let writer = Writer::open(&missing, Mode::Primary).await.unwrap();
    let live = Live(
        Through::Own(
            writer.map(Arc::new),
            reader.clone(),
            None,
            Handle::current(),
        ),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let answer = tokio::task::spawn_blocking(move || live.delete_option("x"));
    assert!(answer.await.unwrap().is_err());
    let read_user = Database {
        user: "wordpress_read".into(),
        password: hyscribe_config::Secret::new("reference-only"),
        ..fixture_database()
    };
    let writer = Writer::open(&read_user, Mode::Primary).await.unwrap();
    let live = Live(
        Through::Own(
            writer.map(Arc::new),
            reader.clone(),
            None,
            Handle::current(),
        ),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let answer = tokio::task::spawn_blocking(move || live.add_option("x", Value::Null, None));
    assert!(answer.await.unwrap().is_err());
    let (sender, jobs) = mpsc::channel(1);
    drop(jobs);
    let live = Live(
        Through::Action(sender, Arc::default()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let answer = tokio::task::spawn_blocking(move || live.delete_option("x"));
    assert_eq!(answer.await.unwrap(), Err(GONE.into()));
}

/// The user options' user: the REST route's, else an action's acting user,
/// else the logged in user.
#[test]
fn user_options_are_the_current_user_s() {
    let (sender, _) = mpsc::channel(1);
    let viewer = Arc::new(Viewer::default());
    let live = |posting| {
        Live(
            Through::Action(sender.clone(), Arc::default()),
            None,
            Arc::default(),
            Arc::default(),
            viewer.clone(),
            None,
            posting,
            Arc::default(),
            None,
            Arc::default(),
            None,
            None,
        )
    };
    assert_eq!(live(None).current(), 0);
    viewer.log_in(5, false);
    assert_eq!(live(None).current(), 5);
    assert_eq!(live(Some(posting())).current(), 1);
    viewer.set(7, Arc::new(|_: &str, _: &[Value]| false));
    assert_eq!(live(Some(posting())).current(), 7);
}

/// What is not served answers so, or as no one logged in; translations
/// are the text as given.
#[test]
fn what_is_not_served_yet() {
    let (sender, _) = mpsc::channel(1);
    let fields = Arc::new(Fields::default());
    let live = Live(
        Through::Action(sender, Arc::default()),
        None,
        Arc::default(),
        fields.clone(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let unserved = Err(UNSERVED.to_string());
    assert_eq!(live.open_upload("a.png"), None);
    let missing = Err("settings group g is not on this page".to_string());
    assert_eq!(live.settings_fields("g"), missing);
    fields.set([("g".to_string(), b"<input>".to_vec())].into());
    assert_eq!(live.settings_fields("g"), Ok(b"<input>".to_vec()));
    // An action's queries run in its transaction, which has gone.
    let gone = Err(GONE.to_string());
    let asked = Value::Array(vec![(Key::String(b"paged".to_vec()), Value::Int(2))]);
    assert_eq!(
        live.query(&asked, &[], QUERY_TIME),
        gone.clone().map(|()| Found::default())
    );
    // `new WP_Query( array() )` queries nothing.
    assert_eq!(
        live.query(&Value::Array(Vec::new()), &[], QUERY_TIME),
        Ok(Found::default())
    );
    assert_eq!(live.post(1), gone.map(|()| None));
    assert_eq!(live.post(0), unserved.clone().map(|()| None));
    let none = Value::Null;
    let page = hyscribe_ext::NewPost::Page;
    assert_eq!(live.insert_post(&none, &page), unserved.clone().map(|()| 0));
    let own = hyscribe_ext::OwnTaxonomy {
        name: "ext_cat".into(),
        hierarchical: true,
        object_types: Vec::new(),
        counter: None,
        default_term: false,
    };
    let delete = hyscribe_ext::TermCall::Delete(own, 1);
    let unwritten = unserved
        .clone()
        .map(|()| hyscribe_ext::Termed::Deleted(false));
    assert_eq!(live.write_terms(&delete), unwritten);
    let comment = unserved.clone().map(|()| Ok(0));
    assert_eq!(live.insert_comment(&none, true), comment);
    assert_eq!(live.insert_comment(&none, false), comment);
    let own = OwnType {
        name: "ext_item".into(),
        args: Value::Null,
        taxonomies: Vec::new(),
        statuses: Vec::new(),
    };
    assert_eq!(
        live.update_post(&none, &saved(&own)),
        unserved.clone().map(|()| 0)
    );
    let removed = live.remove_post(1, ("ext_item", Some(&own)), Removal::Trash);
    assert_eq!(removed, unserved.clone().map(|()| false));
    assert_eq!(live.untrash_page(1), unserved.clone().map(|()| false));
    let message = Message {
        to: Vec::new(),
        subject: String::new(),
        body: String::new(),
        headers: Vec::new(),
        attachments: Vec::new(),
    };
    assert_eq!(live.mail(&message), unserved.clone().map(|()| true));
    assert_eq!(live.current_user(), 0);
    assert!(!live.user_can("read", &[]));
    assert_eq!(live.create_nonce("a", Some("t")), "");
    assert_eq!(live.verify_nonce("n", "a", Some("t")), 0);
    let signed = context_get(&live, "hmac_sha256_salt", &[text("d")]);
    assert_eq!(signed, Err(UNSERVED.into()));
    let asset = Asset {
        kind: AssetKind::Script,
        handle: "h".into(),
        src: String::new(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    assert_eq!(live.register_asset("ext", &asset), Ok(()));
    let remote = live.register_remote_asset("ext", &asset, false, false);
    let unapproved = "its host is not approved for this kind of page".to_string();
    assert_eq!(remote, Err(unapproved));
    let no_page = Err("no page is being rendered".to_string());
    assert_eq!(live.enqueue(AssetKind::Style, "h"), Ok(()));
    let module = hyscribe_ext::ScriptModule {
        id: "ext/h".into(),
        src: String::new(),
        deps: Vec::new(),
        version: None,
        in_footer: false,
        fetchpriority: "auto".into(),
    };
    assert_eq!(live.script_module("ext", &module), Ok(()));
    assert_eq!(live.enqueue_script_module("ext/h"), no_page);
    assert_eq!(live.add_inline(AssetKind::Script, "h", "", false), Ok(()));
    let data = live.add_asset_data(AssetKind::Style, "h", ("alt", "1"));
    assert_eq!(data, unserved.clone().map(|()| true));
    // The request's site was never read, so its language is not English.
    let translated = live.set_script_translations("h", "ext", None);
    assert_eq!(translated, unserved.clone().map(|()| true));
    let call = hyscribe_ext::ThemeCall::HavePosts;
    assert_eq!(
        live.theme("t", &call),
        Err("no page is being rendered".into())
    );
    assert!(live.public_post_type("attachment") && live.public_post_type("post"));
    assert!(live.public_post_type("page") && !live.public_post_type("ext_item"));
    assert_eq!(live.translate("ext", "Hello", Some("ctx")), "Hello");
    let forms = ("item", "items");
    let plural = [0, 1, 2].map(|n| live.translate_plural("ext", forms, n, None));
    assert_eq!(plural, ["items", "item", "items"]);
    assert!(live.now() > 1_700_000_000);
}

/// The plugin files of `active_plugins`: its strings, as text.
#[test]
fn active_plugins_files() {
    let listed = [
        (Key::Int(0), text("a/a.php")),
        (Key::Int(1), Value::String(vec![0xff])),
        (Key::Int(2), Value::Int(3)),
        (Key::Int(3), text("b.php")),
    ];
    assert_eq!(files(&listed), ["a/a.php", "b.php"]);
}

/// A site without a plugins folder runs no extension.
#[tokio::test]
async fn no_extensions_without_a_plugins_folder() {
    let site = crate::tests::oracle_site().await;
    assert!(request(&site, "/").is_none());
}

/// A fault is logged with its extension, hook, callback and fault, once
/// in a request however often it recurs.
#[test]
fn faults_are_logged() {
    let report = Report {
        extension: "ext".into(),
        hook: "the_content".into(),
        callback: Some(3),
        fault: hyscribe_ext::Fault::Timeout,
    };
    let other = Report {
        hook: "wp_head".into(),
        ..report.clone()
    };
    let mut out = Vec::new();
    log(&[report.clone(), other, report], &mut out);
    let lines =
        "extension ext: the_content Some(3): Timeout\nextension ext: wp_head Some(3): Timeout\n";
    assert_eq!(String::from_utf8(out).unwrap(), lines);
}

/// Posts written as the administrator of the test site.
pub(super) fn posting() -> Posting {
    Posting {
        user: 1,
        switched: false,
        is_admin: false,
        home: "http://127.0.0.1:8081".into(),
        admin: "http://127.0.0.1:8081/hs-admin/".into(),
        constants: hyscribe_config::Constants::default(),
        secret: None,
        shown: Shown::default(),
        uploads: None,
        sessions: None,
        mailer: None,
    }
}

/// An action's extensions read the action's own writes, and report their
/// faults; the action's rollback leaves nothing behind.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_s_extensions_report_their_faults() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let runtime = hyscribe_ext::Runtime::new(dir.path(), dir.path());
    let found = installed::find(dir.path(), FILE).unwrap();
    let writer = Writer::open(&saves(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let made = Acted::new(
        &mut write,
        |live| runtime.activating(&[], &found, live),
        posting(),
    );
    let mut acted = made.await.unwrap();
    update_option(&mut write, "ext_hooks", &text("trap"), None)
        .await
        .unwrap();
    let run: Run = Box::new(|request| {
        request
            .index("hyscribe-test")
            .map(|at| request.activate(at))
    });
    // The action waits for its extensions until their thread says it is done.
    let ran = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        acted.run(&mut write, run),
    );
    let activated = ran.await.expect("the extensions' thread ends the wait");
    assert!(matches!(activated, Some(Err(hyscribe_ext::Fault::Trap(_)))));
    let reports = acted.reports();
    assert!(matches!(reports.as_slice(), [Report { hook, .. }] if hook == "activate"));
    // Its writes land when it ends, which counts as a table change.
    let written = write.written();
    let before = written.of("hyscribe-test");
    drop(acted);
    assert_eq!(written.of("hyscribe-test"), before + 1);
}

/// A panic in the extensions' thread is the action's.
#[tokio::test(flavor = "multi_thread")]
#[should_panic(expected = "in the extensions' thread")]
async fn a_panic_on_the_extensions_thread_is_the_action_s() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let runtime = hyscribe_ext::Runtime::new(dir.path(), dir.path());
    let found = installed::find(dir.path(), FILE).unwrap();
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let made = Acted::new(
        &mut write,
        |live| runtime.activating(&[], &found, live),
        posting(),
    );
    let mut acted = made.await.unwrap();
    assert_eq!(acted.reports(), Vec::new());
    acted
        .run(
            &mut write,
            Box::new(|_| panic!("in the extensions' thread")),
        )
        .await;
}

/// A panic making the request is the action's too.
#[tokio::test(flavor = "multi_thread")]
#[should_panic(expected = "making the request")]
async fn a_panic_making_the_request_is_the_action_s() {
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let make =
        |_: Arc<dyn hyscribe_ext::Site>| -> Result<Request, ()> { panic!("making the request") };
    let _ = Acted::new(&mut write, make, posting()).await;
}

/// The cron's extensions stop at a failed read; an event of an extension
/// that does not load runs nothing and counts as run.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_of_an_extension_that_does_not_load_runs_nothing() {
    use hyscribe_write::cron::Extensions;
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let writer = Writer::open(&saves(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let given = || (hyscribe_config::Constants::default(), None, None);
    for budget in 0..2 {
        let mut write = writer.begin().await.unwrap();
        write.fail_after(budget);
        let failed = cron_extensions(&mut write, runtime.clone(), given()).await;
        assert!(failed.is_err(), "{budget}");
    }
    let mut write = writer.begin().await.unwrap();
    let active = listed(&[text(FILE)]);
    update_option(&mut write, "active_plugins", &active, None)
        .await
        .unwrap();
    // `init` refuses the post type this option names.
    let stored = text("ext_item_named_too_long");
    update_option(&mut write, "ext_types", &stored, None)
        .await
        .unwrap();
    let cron = cron_extensions(&mut write, runtime, given()).await.unwrap();
    assert!(cron.answers("ext_event"));
    cron.fire(&mut write, "ext_event", Vec::new())
        .await
        .unwrap();
    assert_eq!(write.option_value("ext_ran").await.unwrap(), None);
}

/// The cron's extensions give `wp_get_schedules()` the recurrences the test
/// extension's manifest adds, and no other.
#[tokio::test(flavor = "multi_thread")]
async fn the_cron_gets_the_recurrences_the_extension_adds() {
    use hyscribe_write::cron::Extensions;
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let writer = Writer::open(&saves(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let active = listed(&[text(FILE)]);
    update_option(&mut write, "active_plugins", &active, None)
        .await
        .unwrap();
    let given = (hyscribe_config::Constants::default(), None, None);
    let cron = cron_extensions(&mut write, runtime, given).await.unwrap();
    let mut found = cron.schedules();
    found.sort();
    let wanted = [
        ("ext_minute".to_string(), 60),
        ("ext_week".to_string(), 604_800),
    ];
    assert_eq!(found, wanted);
}

/// `is_admin()` is true for hs-admin's requests and wp-admin's PHP files,
/// not for the front end or wp-admin's static files.
#[test]
fn admin_requests_are_hs_admin_s_and_wp_admin_s_php_files() {
    for path in [
        "/hs-admin/",
        "/hs-admin/edit",
        "/wp-admin/",
        "/wp-admin/edit.php",
    ] {
        assert!(admin_request(path), "{path}");
    }
    for path in [
        "/",
        "/hs-admin",
        "/wp-admin",
        "/wp-admin/css/common.css",
        "/?p=1",
    ] {
        assert!(!admin_request(path), "{path}");
    }
}

/// A request fires `after_setup_theme`, then `widgets_init` and `init`, once
/// its extensions are loaded.
#[tokio::test(flavor = "multi_thread")]
async fn after_setup_theme_fires_for_the_extensions() {
    let theme = theme::Theme::default();
    let ((), fired) = hyscribe_testkit::hooks::recorded(&[], || after_setup_theme(&theme));
    let hooks: Vec<&str> = fired.iter().map(|(hook, _, _)| hook.as_str()).collect();
    assert_eq!(hooks, ["after_setup_theme", "widgets_init", "init"]);
}

/// `wp_mail()`'s lists joined as it splits its text arguments; a
/// recipient with a comma and a header with a line break are not served.
#[test]
fn mail_arguments_are_joined_as_wp_mail_splits_them() {
    let message = Message {
        to: vec!["a@x.test".into(), "B <b@x.test>".into()],
        subject: "S".into(),
        body: "M".into(),
        headers: vec!["Cc: c@x.test".into(), "X-A: 1".into()],
        attachments: Vec::new(),
    };
    let joined = Mail {
        to: b"a@x.test,B <b@x.test>".to_vec(),
        subject: b"S".to_vec(),
        message: b"M".to_vec(),
        headers: b"Cc: c@x.test\nX-A: 1\n".to_vec(),
        attachments: Vec::new(),
    };
    assert_eq!(wp_mail_args(&message, Vec::new()), Some(joined));
    let split = |change: fn(&mut Message)| {
        let mut message = message.clone();
        change(&mut message);
        wp_mail_args(&message, Vec::new())
    };
    assert_eq!(split(|m| m.to.push("c@x.test, d@x.test".into())), None);
    assert_eq!(split(|m| m.headers.push("X-B: 1\r".into())), None);
    assert_eq!(
        split(|m| m.headers.push("X-B: 1\nBcc: e@x.test".into())),
        None
    );
}

/// A query runs in the action's transaction: a failed statement on the
/// way, reading the options, the posts or their count, fails it, and a
/// variable not served is said so.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_fails_with_its_statement() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let writer = Writer::open(&saves(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let ask = async |budget: Option<usize>, asked: &str| {
        let asked = hyscribe_phpser::json_decode(asked.as_bytes()).unwrap();
        let (sender, mut jobs) = mpsc::channel(1);
        let live = Live(
            Through::Action(sender, Arc::default()),
            None,
            Arc::default(),
            Arc::default(),
            Arc::default(),
            None,
            None,
            Arc::default(),
            None,
            Arc::default(),
            None,
            None,
        );
        let answer = tokio::task::spawn_blocking(move || live.query(&asked, &[], QUERY_TIME));
        let mut write = writer.begin().await.unwrap();
        if let Some(budget) = budget {
            write.fail_after(budget);
        }
        while let Some(Sent::Job(job)) = jobs.recv().await {
            job(&mut write).await;
        }
        answer
            .await
            .unwrap()
            .map(|found| (found.posts.len(), found.total))
    };
    let paged = r#"{"posts_per_page":1}"#;
    assert_eq!(ask(None, paged).await, Ok((1, 1)));
    let mut failed = 0;
    for budget in 0..8 {
        failed += usize::from(ask(Some(budget), paged).await.is_err());
    }
    assert!(failed >= 4, "{failed}");
    // A `tax_query` runs its lookups inside the action, failing with it or
    // past the shared term bound.
    let taxed = r#"{"tax_query":[{"taxonomy":"category","terms":[1]}]}"#;
    let mut tax_failed = 0;
    for budget in 0.. {
        match ask(Some(budget), taxed).await {
            Ok(found) => {
                assert_eq!(found, (1, 1));
                break;
            }
            Err(_) => tax_failed += 1,
        }
    }
    assert!(tax_failed >= 5, "{tax_failed}");
    let unknown = r#"{"post_type":"post","tax_query":[{"taxonomy":"ext_none","terms":[1]}]}"#;
    assert_eq!(ask(None, unknown).await, Ok((0, 0)));
    let ids: Vec<String> = (1..=255).map(|n| n.to_string()).collect();
    let full = format!(
        r#"{{"category__in":[{}],"tax_query":[{{"taxonomy":"category","terms":[1,2]}}]}}"#,
        ids.join(",")
    );
    assert_eq!(ask(None, &full).await, Err(UNSERVED.to_string()));
    assert_eq!(ask(None, r#"{"s":"x"}"#).await, Err(UNSERVED.to_string()));
}

/// `$_SERVER['SERVER_NAME']` is the host without its port, an IPv6
/// address's brackets kept.
#[test]
fn the_server_name_is_the_host_without_its_port() {
    let names = [
        ("a.test:8080", "a.test"),
        ("a.test", "a.test"),
        ("[::1]:80", "[::1]"),
        ("[::1]", "[::1]"),
        ("a.test:", "a.test:"),
        ("a.test:8o", "a.test:8o"),
        (":80", ""),
        ("", ""),
    ];
    for (host, name) in names {
        assert_eq!(server_name(host.as_bytes()), name.as_bytes(), "{host}");
    }
}

/// `wp_salt()` takes the stored key unless PHP finds it empty; only then
/// is one drawn, and a draw that fails fails the call.
#[test]
fn the_secret_key_is_stored_or_drawn() {
    let drawn = || Ok("drawn".to_string());
    let kept = Ok((b"kept".to_vec(), false));
    assert_eq!(secret_key(Some(text("kept")), &drawn), kept);
    assert_eq!(secret_key(Some(text("kept")), &no_entropy), kept);
    for empty in [None, Some(text("")), Some(text("0")), Some(Value::Int(0))] {
        assert_eq!(secret_key(empty, &drawn), Ok((b"drawn".to_vec(), true)));
    }
    let failed = secret_key(None, &no_entropy).unwrap_err();
    assert!(failed.contains("no entropy"), "{failed}");
}

/// A draw that fails, as when the kernel's random source cannot be read.
fn no_entropy() -> std::io::Result<String> {
    Err(std::io::Error::other("no entropy"))
}

/// A site over the scratch database, its calls as `theme` and `posting` say.
pub(super) async fn scratch(theme: Theme, posting: Option<Posting>) -> (Arc<Writer>, Arc<Live>) {
    let reader = reader().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    let writer = Arc::new(writer.unwrap());
    let uploads = posting.as_ref().and_then(|posting| posting.uploads.clone());
    let live = Live(
        Through::Own(
            Some(writer.clone()),
            reader.clone(),
            None,
            Handle::current(),
        ),
        None,
        Arc::new(theme),
        Arc::default(),
        Arc::default(),
        None,
        posting,
        Arc::default(),
        None,
        Arc::default(),
        None,
        uploads,
    );
    (writer, Arc::new(live))
}

/// `call` in an action whose write fails after no statement, then after one,
/// and so on until it succeeds and is committed: each error, its answer and
/// what `stored` then reads, which no failure changed.
pub(super) async fn failing<T, E, S>(
    writer: &Writer,
    live: &mut Arc<Live>,
    call: impl FnOnce(&Live) -> Result<T, E> + Clone + Send + 'static,
    stored: &impl AsyncFn(&mut Write<'_>) -> S,
) -> (Vec<E>, T, S)
where
    T: Send + 'static,
    E: Send + 'static,
    S: PartialEq + std::fmt::Debug,
{
    let before = stored(&mut writer.begin().await.unwrap()).await;
    let mut errors = Vec::new();
    loop {
        let (sender, mut jobs) = mpsc::channel(1);
        let action = Arc::get_mut(live).unwrap();
        action.0 = Through::Action(sender.clone(), Arc::default());
        // Each is a request of its own, which counts its writes anew.
        action.7 = Arc::default();
        let mut write = writer.begin().await.unwrap();
        write.fail_after(errors.len());
        let answer = async {
            let answer = asked(live, call.clone()).await;
            sender.send(Sent::Done).await.ok().unwrap();
            answer
        };
        let run = async {
            while let Some(Sent::Job(job)) = jobs.recv().await {
                job(&mut write).await;
            }
        };
        let (answer, ()) = tokio::join!(answer, run);
        match answer {
            Ok(answer) => {
                write.commit().await.unwrap();
                let now = stored(&mut writer.begin().await.unwrap()).await;
                return (errors, answer, now);
            }
            Err(err) => errors.push(err),
        }
        drop(write);
        let now = stored(&mut writer.begin().await.unwrap()).await;
        assert_eq!(now, before, "after {} statements", errors.len());
    }
}

/// `call` on a blocking thread, as an extension's host calls run.
pub(super) async fn asked<T: Send + 'static>(
    live: &Arc<Live>,
    call: impl FnOnce(&Live) -> T + Send + 'static,
) -> T {
    let live = live.clone();
    tokio::task::spawn_blocking(move || call(&live))
        .await
        .unwrap()
}

/// A request's `get_option()`, `get_post_meta()`, `get_post()` and
/// `get_transient()` start no action of their own: they answer with a
/// writer that can start none. What the request writes, or another one,
/// they answer at once; in a transaction they read what it wrote.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_s_reads_start_no_action() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, live) = scratch(Theme::new(false), None).await;
    let mut live = Arc::into_inner(live).unwrap();
    if let Through::Own(_, reader, ..) = &mut live.0 {
        *reader = reader.for_request();
    }
    let live = Arc::new(live);
    let text = |value: &str| Value::String(value.into());
    let read = |live: &Live| {
        let title = live.post(1).unwrap().unwrap().title;
        let meta = live.get_meta(ObjectKind::Post, 1, "ext_key").unwrap();
        let options = ["blogname", "ext_option"].map(|name| live.get_option(name).unwrap());
        let transient = live.get_transient("ext", false).unwrap();
        (title, meta, options, transient)
    };
    let fresh = asked(&live, read).await;
    assert_eq!(fresh.0, "Hello world!");
    assert_eq!(
        (&fresh.1[..], &fresh.2[1], &fresh.3),
        (&[][..], &None, &None)
    );
    let wrote = asked(&live, move |live| {
        let value = || Value::String(b"own".to_vec());
        live.update_option("ext_option", value(), None)?;
        live.add_meta(ObjectKind::Post, 1, "ext_key", value(), false)?;
        live.set_transient("ext", value(), 100, false)?;
        Ok::<_, String>(read(live))
    });
    let wrote = wrote.await.unwrap();
    assert_eq!(wrote.1, [text("own")]);
    assert_eq!(
        (&wrote.2[1], &wrote.3),
        (&Some(text("own")), &Some(text("own")))
    );
    let mut other = writer.begin().await.unwrap();
    other.update_option("ext_option", b"other").await.unwrap();
    other.commit().await.unwrap();
    let option = asked(&live, |live| live.get_option("ext_option")).await;
    assert_eq!(option.unwrap(), Some(text("other")));
    // A transaction's own write is read in it, and lost with it.
    let inside = asked(&live, |live| {
        let begun = live.begin("ext").unwrap();
        live.update_option("ext_option", Value::Int(3), None)
            .unwrap();
        live.set_transient("ext", Value::Int(3), 100, false)
            .unwrap();
        let options = (
            live.get_option("ext_option"),
            live.get_transient("ext", false),
        );
        live.rollback(begun);
        (
            options,
            live.get_option("ext_option"),
            live.get_transient("ext", false),
        )
    });
    let (inside, option, transient) = inside.await;
    let three = Ok(Some(text("3")));
    assert_eq!(inside, (three.clone(), three));
    assert_eq!(
        (option, transient),
        (Ok(Some(text("other"))), Ok(Some(text("own"))))
    );
    // One that wrote no option leaves those to what the request reads, and
    // reads the metadata it wrote itself.
    let begun = asked(&live, |live| live.begin("ext")).await.unwrap();
    let mut other = writer.begin().await.unwrap();
    other.update_option("ext_option", b"later").await.unwrap();
    other.commit().await.unwrap();
    let inside = asked(&live, move |live| {
        let own = Value::String(b"tx".to_vec());
        live.add_meta(ObjectKind::Post, 1, "ext_key", own, false)
            .unwrap();
        let inside = (
            live.get_option("ext_option"),
            live.get_meta(ObjectKind::Post, 1, "ext_key"),
        );
        live.rollback(begun);
        (inside, live.get_meta(ObjectKind::Post, 1, "ext_key"))
    });
    let (inside, after) = inside.await;
    assert_eq!(
        inside,
        (Ok(Some(text("later"))), Ok(vec![text("own"), text("tx")]))
    );
    assert_eq!(after, Ok(vec![text("own")]));
    // One past its timeout is deleted by the getter, as PHP deletes it.
    let mut other = writer.begin().await.unwrap();
    other
        .update_option("_transient_timeout_ext", b"5")
        .await
        .unwrap();
    other.commit().await.unwrap();
    assert_eq!(
        asked(&live, |live| live.get_transient("ext", false)).await,
        Ok(None)
    );
    let mut other = writer.begin().await.unwrap();
    assert_eq!(other.option_value("_transient_ext").await.unwrap(), None);
    other.update_option("db_version", b"1").await.unwrap();
    other.commit().await.unwrap();
    assert!(writer.begin().await.is_err());
    let read_only = asked(&live, read).await;
    assert_eq!((read_only.0, read_only.1), (fresh.0, vec![text("own")]));
    assert_eq!(
        (&read_only.2[1], &read_only.3),
        (&Some(text("later")), &None)
    );
    let failed = asked(&live, |live| {
        live.update_option("ext_option", Value::Int(1), None)
    })
    .await;
    assert!(failed.is_err());
}

fn context_get(live: &Live, name: &str, args: &[Value]) -> Result<Value, String> {
    let call = hyscribe_ext::ContextCall::Get(name.into(), args.to_vec());
    live.context(&call, &|_| false)
}

/// Each profile field reaches its own column or meta key; a changed login
/// ends the user's sessions, an unchanged or refused one ends none, and
/// none changes where there are no sessions to end.
#[tokio::test(flavor = "multi_thread")]
async fn users_are_written_through_wordpress_s_functions() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, mut live) = scratch(Theme::new(false), None).await;
    let login = |live: &Arc<Live>, login: &'static str| {
        let live = live.clone();
        async move { asked(&live, move |live| live.update_login(1, login)).await }
    };
    let missing = NotDone::Failed(NO_SESSIONS.into());
    assert_eq!(login(&live, "robert").await, Err(missing));
    let dir = tempfile::tempdir().unwrap();
    let sessions = Arc::new(Sessions::new(dir.path()));
    Arc::get_mut(&mut live).unwrap().10 = Some(sessions.clone());
    let origin = hyscribe_auth::sessions::Origin {
        ip: b"",
        ua: b"",
        login: crate::now(),
    };
    let later = crate::now() + 3600;
    sessions.create(1, later, &origin).unwrap();
    let written = asked(&live, |live| {
        let fields = [
            ("display_name", "Display"),
            ("user_nicename", "nice"),
            ("user_url", "http://url.test"),
            ("first_name", "First"),
            ("last_name", "Last"),
            ("nickname", "Nick"),
            ("description", "Words"),
        ];
        let fields = fields.map(|(field, value)| (field.to_string(), value.to_string()));
        let email = [("user_email".to_string(), "e@a.test".to_string())];
        (
            live.update_user(1, &fields),
            live.update_user(999, &fields),
            live.update_user(1, &email),
        )
    });
    let (done, missing, email) = written.await;
    assert_eq!(done, Ok(Ok(1)));
    assert_eq!(missing, Ok(Err("invalid_user_id".into())));
    assert_eq!(email, Err("user_email is not a profile field".into()));
    let read = async || {
        let mut write = writer.begin().await.unwrap();
        write.user(1).await.unwrap().unwrap()
    };
    let (_, row) = read().await;
    let columns = [row.display_name, row.nicename, row.url, row.email];
    let expected = [
        "Display",
        "nice",
        "http://url.test",
        "admin@default-install.test",
    ];
    assert_eq!(columns, expected.map(|text| text.as_bytes().to_vec()));
    let meta = asked(&live, |live| {
        ["first_name", "last_name", "nickname", "description"]
            .map(|key| live.get_meta(ObjectKind::User, 1, key).unwrap())
    });
    let expected = ["First", "Last", "Nick", "Words"].map(|value| vec![text(value)]);
    assert_eq!(meta.await, expected);
    assert_eq!(login(&live, "admin").await, Ok(Ok(1)));
    assert_eq!(
        login(&live, "ab").await,
        Ok(Err("user_login_too_short".into()))
    );
    assert_eq!(sessions.count(1, crate::now()), 1);
    assert_eq!(login(&live, "robert").await, Ok(Ok(1)));
    assert_eq!(sessions.count(1, crate::now()), 0);
    assert_eq!(read().await.0, b"robert");
}

/// The meta keys' collation ignores case and accents and the meta functions
/// drop backslashes, so each of these spellings writes the row of a user's
/// roles or sessions, on MariaDB and MySQL alike; no extension's write
/// passes one on.
#[tokio::test(flavor = "multi_thread")]
async fn no_spelling_of_a_user_s_roles_or_sessions_is_written() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, live) = scratch(Theme::new(false), None).await;
    let rows = async || {
        let mut write = writer.begin().await.unwrap();
        let rows = write.object_meta(Meta::User, 1).await.unwrap();
        let ids = write.object_meta_ids(Meta::User, 1).await.unwrap();
        (rows, ids)
    };
    let before = rows().await;
    let spellings = [
        "wp_capabilities",
        "WP_Capabilities",
        "wp_capabilit\u{ed}es",
        "wp_\u{ff43}apabilities",
        "wp_capabilities ",
        "w\\p_capabiliti\\es",
        "wp_User_Level",
        "wp_user_l\u{e9}vel",
        "Session_Tokens",
        "sess\u{ad}ion_tokens",
        "s\\ession_tokens",
        "_Application_Passwords",
    ];
    // Without the refusal, each of the first six takes the role's place.
    let none = Value::String(Vec::new());
    for key in &spellings[..6] {
        let mut write = writer.begin().await.unwrap();
        update_metadata(&mut write, Meta::User, 1, key, &text("x"), &none)
            .await
            .unwrap();
        let after = write.object_meta(Meta::User, 1).await.unwrap();
        assert_ne!(after, before.0, "{key:?}");
        assert_eq!(after.len(), before.0.len(), "{key:?}");
    }
    for key in spellings {
        let refused = format!("{key} is user meta no extension writes");
        asked(&live, move |live| {
            let user = ObjectKind::User;
            assert_eq!(
                live.add_meta(user, 1, key, text("x"), false),
                Err(refused.clone())
            );
            assert_eq!(
                live.update_meta(user, 1, key, text("x"), None),
                Err(refused.clone())
            );
            assert_eq!(live.delete_meta(user, 1, key, None), Err(refused.clone()));
            assert_eq!(live.update_user_option(key, text("x"), true), Err(refused));
        })
        .await;
    }
    assert_eq!(rows().await, before);
    // A post's own field of such a name is no secret.
    let added = asked(&live, |live| {
        live.add_meta(ObjectKind::Post, 1, "Capabilities", text("x"), false)
    });
    assert!(added.await.unwrap().is_some());
}

/// A session file that cannot be removed must not leave a changed login,
/// even if the extension commits its other writes after the error.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_file_error_undoes_the_rename() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, mut live) = scratch(Theme::new(false), None).await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("1")).unwrap();
    Arc::get_mut(&mut live).unwrap().10 = Some(Arc::new(Sessions::new(dir.path())));
    let key = "session_tokens";
    let mut write = writer.begin().await.unwrap();
    let token = write
        .add_meta(Meta::User, 1, key, Some(b"a:0:{}"))
        .await
        .unwrap();
    write.commit().await.unwrap();
    asked(&live, |live| {
        assert!(live.update_login(1, "robert").is_err());
        let begun = live.begin("shop").unwrap();
        assert!(live.update_login(1, "robert").is_err());
        live.commit(begun).unwrap();
    })
    .await;
    let mut write = writer.begin().await.unwrap();
    assert_eq!(write.user(1).await.unwrap().unwrap().0, b"admin");
    assert_eq!(write.meta_ids(Meta::User, 1, key).await.unwrap(), [token]);
}

/// A statement that fails anywhere in a login's rename ends it with the
/// database's error, also the one that undoes the rename after a session
/// file could not be removed.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_statement_ends_the_login_rename() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let writer = Writer::open(&saves(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("1")).unwrap();
    let sessions = Sessions::new(dir.path());
    let mut failed = 0;
    for budget in 0.. {
        let mut write = writer.begin().await.unwrap();
        write.fail_after(budget);
        match rename_login(&mut write, &sessions, 1, b"robert").await {
            Err(_) => failed += 1,
            Ok(answer) => {
                assert!(answer.is_err(), "{budget}");
                break;
            }
        }
    }
    assert!(failed >= 3, "{failed}");
}

/// Who may write a user through an extension: on a page, in a REST route and
/// in an action, the person acting themselves, or any user for one who holds
/// `edit_users`; a visitor no one, whatever a check answers. Nobody acts in
/// the cron. An answer for a user there is none of is the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_is_edited_by_themselves_or_who_edits_users() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let theme = Theme::new(false);
    let (_writer, mut live) = scratch(theme, None).await;
    let users = include_str!("../../../../reference/rest/users.sql");
    hyscribe_testkit::writes::run_sql(&saves(), users.to_string())
        .await
        .unwrap();
    let site = crate::tests::classic::site_on(&saves(), "").await;
    live.2.read_from(&site);
    let (editor, subscriber, missing) = (701, 704, 999_999);
    let edits = async |live: &Arc<Live>| {
        let targets = [1, editor, subscriber, missing, 0, u64::MAX];
        asked(live, move |live| targets.map(|id| live.edits_user(id))).await
    };
    let only = |own: u64| [1, editor, subscriber, missing, 0, u64::MAX].map(|id| Some(id == own));
    let every = [true, true, true, true, true, false].map(Some);
    // A page view: a visitor, a subscriber, an editor and the administrator.
    assert_eq!(edits(&live).await, only(u64::MAX - 1));
    live.4.log_in(subscriber, false);
    assert_eq!(edits(&live).await, only(subscriber));
    live.4.log_in(editor, true);
    assert_eq!(edits(&live).await, only(editor));
    live.4.log_in(1, true);
    assert_eq!(edits(&live).await, every);
    // A REST route's user is asked in place of the page's.
    live.4.set(0, Arc::new(|_: &str, _: &[Value]| true));
    assert_eq!(edits(&live).await, only(u64::MAX - 1));
    live.4.set(
        subscriber,
        Arc::new(|cap: &str, args: &[Value]| cap == "edit_user" && args == [Value::Int(704)]),
    );
    assert_eq!(edits(&live).await, only(subscriber));
    // An action's acting user, then the cron's no one: neither has a REST
    // route's user.
    *lock(&live.4.rest) = None;
    for (user, expected) in [(1, every), (subscriber, only(subscriber)), (0, [None; 6])] {
        let acting = Posting { user, ..posting() };
        Arc::get_mut(&mut live).unwrap().6 = Some(acting);
        assert_eq!(edits(&live).await, expected, "{user}");
    }
}

/// A comment's status is changed by a signed in user who may edit that
/// comment, as PHP's `wp_set_comment_status()` changes it with
/// `transition_comment_status` fired; a missing comment, a note, a visitor,
/// the cron and a user who may not edit the post are refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_s_status_is_changed_by_who_may_edit_it() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_writer, mut live) = scratch(Theme::new(false), Some(posting())).await;
    let users = include_str!("../../../../reference/rest/users.sql");
    hyscribe_testkit::writes::run_sql(&saves(), users.to_string())
        .await
        .unwrap();
    let note = "INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, \
                comment_author_email, comment_author_url, comment_author_IP, comment_date, \
                comment_date_gmt, comment_content, comment_karma, comment_approved, \
                comment_agent, comment_type, comment_parent, user_id) VALUES (9001, 1, 'N', 'n@example.test', '', '', \
                '2026-10-28 08:08:15', '2026-10-28 08:08:15', 'x', 0, '1', '', 'note', 0, 0)";
    hyscribe_testkit::writes::run_sql(&saves(), note.to_string())
        .await
        .unwrap();
    let status = async |live: &Arc<Live>, id: u64, status: &'static str| {
        asked(live, move |live| live.set_comment_status(id, status)).await
    };
    let denied = |why: &str| Err(Unkept::Denied(why.into()));
    assert_eq!(status(&live, 1, "spam").await, Ok(true));
    assert_eq!(status(&live, 1, "spam").await, Ok(false));
    assert_eq!(status(&live, 1, "hold").await, Ok(true));
    assert_eq!(status(&live, 1, "later").await, Ok(false));
    assert_eq!(
        status(&live, 999_999, "spam").await,
        denied("there is no such comment")
    );
    assert_eq!(
        status(&live, 9001, "spam").await,
        denied("a note or a reaction is not served")
    );
    let recorder = Arc::new(crate::mail::tests::Recorder::default());
    let (mailer, _) = Mailer::new(
        &hyscribe_config::Mail::default(),
        b"http://example.test",
        recorder.clone(),
    );
    Arc::get_mut(&mut live).unwrap().6 = Some(Posting {
        user: 701,
        mailer: Some(Arc::new(mailer)),
        ..posting()
    });
    let begun = asked(&live, |live| live.begin("ext")).await.unwrap();
    assert_eq!(status(&live, 1, "approve").await, Ok(true));
    assert!(recorder.taken().is_empty());
    asked(&live, move |live| live.rollback(begun)).await;
    assert!(recorder.taken().is_empty());
    assert_eq!(status(&live, 1, "approve").await, Ok(true));
    assert_eq!(status(&live, 1, "approve").await, Ok(false));
    let mails = recorder.taken();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, b"admin@default-install.test");
    let subscriber = Posting {
        user: 704,
        ..posting()
    };
    Arc::get_mut(&mut live).unwrap().6 = Some(subscriber);
    assert_eq!(
        status(&live, 1, "spam").await,
        denied("the user may not moderate that comment")
    );
    let cron = Posting {
        user: 0,
        ..posting()
    };
    Arc::get_mut(&mut live).unwrap().6 = Some(cron);
    assert_eq!(
        status(&live, 1, "spam").await,
        denied("changing a comment needs a signed in user")
    );
}

/// A comment of a type the extension names is deleted by who may edit it:
/// to the trash, then for good, a missing one answering false.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_of_an_own_type_is_deleted_by_who_may_edit_it() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, mut live) = scratch(Theme::new(false), Some(posting())).await;
    let users = include_str!("../../../../reference/rest/users.sql");
    hyscribe_testkit::writes::run_sql(&saves(), users.to_string())
        .await
        .unwrap();
    let comment = |content: &str| {
        let data = format!(
            r#"{{"comment_post_ID":1,"comment_type":"ext_note","comment_content":"{content}"}}"#
        );
        hyscribe_phpser::json_decode(data.as_bytes()).unwrap()
    };
    let made = async |live: &Arc<Live>, content: &str| {
        let data = comment(content);
        asked(live, move |live| live.insert_comment(&data, false))
            .await
            .unwrap()
            .unwrap()
    };
    let delete = async |live: &Arc<Live>, id: u64, force: bool| {
        let kinds = BTreeSet::from(["ext_note".to_string()]);
        asked(live, move |live| live.delete_comment(id, force, &kinds)).await
    };
    let stored = async |id: u64| {
        let mut write = writer.begin().await.unwrap();
        let comment = write.comment(id).await.unwrap();
        comment.map(|comment| comment.approved)
    };
    let denied = |why: &str| Err(Unkept::Denied(why.into()));
    let id = made(&live, "one").await;
    assert_eq!(delete(&live, id, false).await, Ok(true));
    assert_eq!(stored(id).await.as_deref(), Some("trash"));
    assert_eq!(delete(&live, id, false).await, Ok(true));
    assert_eq!(stored(id).await, None);
    assert_eq!(delete(&live, id, true).await, Ok(false));
    let id = made(&live, "two").await;
    assert_eq!(
        delete(&live, 1, true).await,
        denied("a comment of type comment is not its to delete")
    );
    for (user, why) in [
        (704, "the user may not moderate that comment"),
        (0, "changing a comment needs a signed in user"),
    ] {
        let other = Posting { user, ..posting() };
        Arc::get_mut(&mut live).unwrap().6 = Some(other);
        assert_eq!(delete(&live, id, true).await, denied(why));
    }
    assert_eq!(stored(id).await.as_deref(), Some("1"));
}

/// A comment of a type the extension names is spammed and trashed by who may
/// edit it, never one of another type; on a site without a trash, trashing
/// is deleting and only for the types it may delete.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_of_a_named_type_is_marked_by_who_may_edit_it() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, mut live) = scratch(Theme::new(false), Some(posting())).await;
    let users = include_str!("../../../../reference/rest/users.sql");
    hyscribe_testkit::writes::run_sql(&saves(), users.to_string())
        .await
        .unwrap();
    let data = r#"{"comment_post_ID":1,"comment_type":"review","comment_content":"x"}"#;
    let data = hyscribe_phpser::json_decode(data.as_bytes()).unwrap();
    let made = asked(&live, move |live| live.insert_comment(&data, false)).await;
    let id = made.unwrap().unwrap();
    let mark = async |live: &Arc<Live>, id: u64, mark: Mark, deletes: &'static [&str]| {
        asked(live, move |live| {
            let kinds = BTreeSet::from(["review".to_string()]);
            let deletes = deletes.iter().map(|kind| kind.to_string()).collect();
            live.mark_comment(id, mark, (&kinds, &deletes))
        })
        .await
    };
    let stored = async |id: u64| {
        let mut write = writer.begin().await.unwrap();
        let comment = write.comment(id).await.unwrap();
        comment.map(|comment| comment.approved)
    };
    let denied = |why: &str| Err(Unkept::Denied(why.into()));
    for (to, back, status) in [
        (Mark::Spam, Mark::Unspam, "spam"),
        (Mark::Trash, Mark::Untrash, "trash"),
    ] {
        assert_eq!(mark(&live, id, to, &[]).await, Ok(true));
        assert_eq!(stored(id).await.as_deref(), Some(status));
        assert_eq!(mark(&live, id, to, &[]).await, Ok(false));
        assert_eq!(mark(&live, id, back, &[]).await, Ok(true));
        assert_eq!(stored(id).await.as_deref(), Some("1"));
        assert_eq!(
            mark(&live, 1, to, &[]).await,
            denied("a comment of type comment is not its to change")
        );
        assert_eq!(mark(&live, 999_999, to, &[]).await, Ok(false));
    }
    for (user, why) in [
        (704, "the user may not moderate that comment"),
        (0, "changing a comment needs a signed in user"),
    ] {
        let other = Posting { user, ..posting() };
        Arc::get_mut(&mut live).unwrap().6 = Some(other);
        assert_eq!(mark(&live, id, Mark::Trash, &[]).await, denied(why));
    }
    let mut trashless = posting();
    trashless.constants.empty_trash_days = 0;
    Arc::get_mut(&mut live).unwrap().6 = Some(trashless);
    assert_eq!(
        mark(&live, id, Mark::Trash, &[]).await,
        denied("a comment of type review is not its to delete")
    );
    assert_eq!(mark(&live, id, Mark::Spam, &[]).await, Ok(true));
    assert_eq!(mark(&live, id, Mark::Trash, &["review"]).await, Ok(true));
    assert_eq!(stored(id).await, None);
}

/// A request makes 20 user writes at most, each kind counted, and is not a
/// page to keep once it made one; an action's are not counted.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_s_user_writes_are_bounded_and_not_kept() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_writer, mut live) = scratch(Theme::new(false), None).await;
    let dir = tempfile::tempdir().unwrap();
    Arc::get_mut(&mut live).unwrap().10 = Some(Arc::new(Sessions::new(dir.path())));
    let kept = |live: &Live| live.7.1.load(std::sync::atomic::Ordering::Relaxed);
    let write = async |live: &Arc<Live>| {
        let fields = [("nickname".to_string(), "n".to_string())];
        asked(live, move |live| {
            (live.update_user(1, &fields), live.update_login(1, "admin"))
        })
        .await
    };
    assert!(!kept(&live));
    for _ in 0..10 {
        assert_eq!(write(&live).await, (Ok(Ok(1)), Ok(Ok(1))));
        assert!(kept(&live));
    }
    let full = "a request makes at most 20 user writes".to_string();
    let refused = (Err(full.clone()), Err(NotDone::Failed(full)));
    assert_eq!(write(&live).await, refused);
    Arc::get_mut(&mut live).unwrap().6 = Some(posting());
    assert_eq!(write(&live).await, (Ok(Ok(1)), Ok(Ok(1))));
}

/// A page that read the request's superglobals, `REQUEST_METHOD` among them,
/// is not one the page cache keeps, as a HEAD and a GET would share it.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_of_the_request_method_is_not_kept() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_writer, live) = scratch(Theme::new(false), None).await;
    let kept = |live: &Live| live.7.1.load(std::sync::atomic::Ordering::Relaxed);
    assert!(!kept(&live));
    let read = asked(&live, |live| {
        let held = live.superglobals();
        held.server.iter().any(|(name, _)| name == "REQUEST_METHOD")
    })
    .await;
    assert!(kept(&live));
    // Nothing held yet, so there is no method to read.
    assert!(!read);
}

/// `wp_hash()` with a plugin's scheme signs under `secret_key`, drawn and
/// stored once and again over an empty value. A core scheme is never signed.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_s_scheme_signs_under_the_stored_key() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let reader = reader().await;
    let (writer, live) = scratch(Theme::new(false), None).await;
    let hash = |scheme: &'static str| {
        let call = hyscribe_ext::ContextCall::Hash(b"data".to_vec(), scheme.into());
        asked(&live, move |live| live.context(&call, &|_| false))
    };
    let stored = || asked(&live, |live| live.get_option("secret_key").unwrap());
    assert_eq!(stored().await, None);
    let first = hash("wpcf7_submission").await.unwrap();
    let key = stored().await.unwrap().to_php_string();
    assert_eq!(key.len(), 64);
    assert_eq!(
        autoloaded(&writer, "secret_key").await.as_deref(),
        Some("off")
    );
    // `hash_hmac( 'md5', $data, $key . hash_hmac( 'md5', $scheme, $key ) )`.
    let php = |scheme: &[u8], key: &[u8]| {
        let salt = hyscribe_phpser::hash_hmac_md5(scheme, key);
        let salt = [key, salt.as_bytes()].concat();
        text(&hyscribe_phpser::hash_hmac_md5(b"data", &salt))
    };
    assert_eq!(first, php(b"wpcf7_submission", &key));
    assert_eq!(hash("wpcf7_submission").await, Ok(first.clone()));
    let other = hash("other").await.unwrap();
    assert_eq!(other, php(b"other", &key));
    assert_ne!(other, first);
    assert_eq!(stored().await.unwrap().to_php_string(), key);
    for scheme in ["auth", "secure_auth", "logged_in", "nonce"] {
        assert_eq!(hash(scheme).await, Err(UNSERVED.into()), "{scheme}");
    }
    // A key PHP finds empty is drawn anew.
    asked(&live, |live| {
        live.update_option("secret_key", text("0"), None).unwrap()
    })
    .await;
    let again = hash("wpcf7_submission").await.unwrap();
    let drawn = stored().await.unwrap().to_php_string();
    assert_eq!((drawn.len(), drawn == key), (64, false));
    assert_eq!(again, php(b"wpcf7_submission", &drawn));
    // A stored key works without a writer, but drawing a missing one needs a write.
    let read_only = Live(
        Through::Own(None, reader.clone(), None, Handle::current()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let call = hyscribe_ext::ContextCall::Hash(b"data".to_vec(), "other".into());
    let no_writer = Err(READ_ONLY.to_string());
    assert_eq!(
        read_only.context(&call, &|_| false),
        Ok(php(b"other", &drawn))
    );
    // A configured `SECRET_KEY` signs, the option neither read nor stored.
    let configured = Live(
        Through::Own(None, reader.clone(), None, Handle::current()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        Some(Secret::new("sk")),
        Arc::default(),
        None,
        None,
    );
    assert_eq!(
        configured.context(&call, &|_| false),
        Ok(php(b"other", b"sk"))
    );
    let core = hyscribe_ext::ContextCall::Hash(b"data".to_vec(), "nonce".into());
    assert_eq!(configured.context(&core, &|_| false), Err(UNSERVED.into()));
    let locale = context_get(&read_only, "determine_locale", &[]);
    assert_eq!(locale, Ok(text("en_US")));
    asked(&live, |live| live.delete_option("secret_key").unwrap()).await;
    assert_eq!(read_only.context(&call, &|_| false), no_writer);
    // A key that cannot be drawn fails the call, and nothing is stored.
    let undrawn = asked(&live, |live| live.wp_hash(b"data", "other", &no_entropy));
    assert!(undrawn.await.unwrap_err().contains("no entropy"));
    assert_eq!(stored().await, None);
    // An action that ends once the key is read stores and signs nothing.
    let (sender, mut jobs) = mpsc::channel(1);
    let acting = Live(
        Through::Action(sender, Arc::default()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let acting = Arc::new(acting);
    let reads_only = async {
        let mut write = writer.begin().await.unwrap();
        if let Some(Sent::Job(job)) = jobs.recv().await {
            job(&mut write).await;
        }
        drop(jobs);
    };
    let unstored = asked(&acting, move |live| live.context(&call, &|_| false));
    let ((), unstored) = tokio::join!(reads_only, unstored);
    assert_eq!(unstored, Err(GONE.into()));
    assert_eq!(stored().await, None);
}

/// `determine_locale()` on the front end is the site's, `WPLANG` or `en_US`.
/// `switch_to_locale()` is false for the locale in use and for any other.
#[tokio::test(flavor = "multi_thread")]
async fn the_locale_is_the_site_s_on_the_front_end() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, live) = scratch(Theme::new(false), None).await;
    let get = |name: &'static str, args: Vec<Value>| {
        asked(&live, move |live| context_get(live, name, &args))
    };
    let no = Ok(Value::Bool(false));
    assert_eq!(get("determine_locale", vec![]).await, Ok(text("en_US")));
    let switch = |locale: &'static str| get("switch_to_locale", vec![text(locale)]);
    assert_eq!(switch("en_US").await, no);
    assert_eq!(switch("de_DE").await, no);
    assert_eq!(get("restore_previous_locale", vec![]).await, no);
    // Arguments PHP's functions do not take here go to the page, which has none.
    let no_page = Err("no page is being rendered".to_string());
    assert_eq!(get("determine_locale", vec![text("x")]).await, no_page);
    assert_eq!(get("switch_to_locale", vec![Value::Int(1)]).await, no_page);
    let restored = get("restore_previous_locale", vec![text("x")]);
    assert_eq!(restored.await, no_page);
    // Nor is there an address where nobody asked for a page.
    assert_eq!(get("REQUEST_URI", vec![]).await, no_page);
    // Another language as the site's: its name is the locale, and
    // switching to English would load it, which is not served.
    let mut write = writer.begin().await.unwrap();
    update_option(&mut write, "WPLANG", &text("de_DE"), None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert_eq!(get("determine_locale", vec![]).await, Ok(text("de_DE")));
    assert_eq!(switch("de_DE").await, no);
    assert_eq!(switch("fr_FR").await, no);
    assert_eq!(switch("en_US").await, Err(UNSERVED.into()));
    assert_eq!(get("restore_previous_locale", vec![]).await, no);
}

/// In an action `determine_locale()` is the acting user's own locale when
/// they have one. Where the calls do not know the user, it is not served.
#[tokio::test(flavor = "multi_thread")]
async fn the_locale_is_the_user_s_in_an_action() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, live) = scratch(Theme::new(true), Some(posting())).await;
    let locale = || asked(&live, |live| context_get(live, "determine_locale", &[]));
    assert_eq!(locale().await, Ok(text("en_US")));
    let mut write = writer.begin().await.unwrap();
    update_option(&mut write, "WPLANG", &text("de_DE"), None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert_eq!(locale().await, Ok(text("de_DE")));
    let own = |locale: &'static str| {
        asked(&live, move |live| {
            let none = None;
            live.update_meta(ObjectKind::User, 1, "locale", text(locale), none)
                .unwrap()
        })
    };
    own("tlh").await;
    assert_eq!(locale().await, Ok(text("tlh")));
    own("").await;
    assert_eq!(locale().await, Ok(text("de_DE")));
    // An action that has gone answers nothing of its user.
    let (sender, jobs) = mpsc::channel(1);
    drop(jobs);
    let gone = Live(
        Through::Action(sender, Arc::default()),
        None,
        Arc::new(Theme::new(true)),
        Arc::default(),
        Arc::default(),
        None,
        Some(posting()),
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let gone = Arc::new(gone);
    let answer = asked(&gone, |live| context_get(live, "determine_locale", &[]));
    assert_eq!(answer.await, Err(GONE.into()));
    // An Ajax request's user is not known yet on `init`.
    let ajax = Theme::at("/hs-admin/admin-ajax");
    for theme in [Theme::new(true), Theme::new(false), ajax] {
        let admin = theme.admin();
        if !admin {
            theme.ask_user_locale();
        }
        let (_, live) = scratch(theme, None).await;
        let refused = asked(&live, |live| context_get(live, "determine_locale", &[]));
        assert_eq!(refused.await, Err(UNSERVED.into()), "{admin}");
        let switched = asked(&live, |live| {
            context_get(live, "switch_to_locale", &[text("en_US")])
        });
        assert_eq!(switched.await, Err(UNSERVED.into()), "{admin}");
    }
}

/// The site as [`a_users_meta_shows_as_the_site_shows_its_users`] reads it.
async fn reading(viewer: Viewer, posting: Option<Posting>, writer: Option<Arc<Writer>>) -> Live {
    let reader = reader().await;
    Live(
        Through::Own(writer, reader.clone(), None, Handle::current()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::new(viewer),
        None,
        posting,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    )
}

/// Whose meta the `meta` interface reads (ADR 0022, 2026-12-01): the REST
/// route's user, else an action's acting user, else the screen's or the
/// page's logged in user reads their own, one who may list users any
/// user's; anyone else only the users the site shows its visitors, over
/// `reference/rest/users.sql`'s users, the author with a synced pattern
/// only.
#[tokio::test(flavor = "multi_thread")]
async fn a_users_meta_shows_as_the_site_shows_its_users() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let users = include_str!("../../../../reference/rest/users.sql");
    // A synced pattern, a type whose posts make no author public.
    let pattern = "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES (9901, 702, '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', 'Pattern', '', 'publish', 'closed', 'closed', '', 'pattern', '', '', '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', 0, '', 0, 'wp_block', '', 0);";
    theme::tests::content_db(&format!("{users}\n{pattern}")).await;
    let writer = Some(Arc::new(
        Writer::open(&saves(), Mode::Primary)
            .await
            .unwrap()
            .unwrap(),
    ));
    let authors = Shown {
        public_users: true,
        author_archives: false,
    };
    let shows = |live: Live, ids: &'static [u64]| {
        tokio::task::spawn_blocking(move || {
            let shown = ids
                .iter()
                .map(|id| live.shows_user_meta(*id, &Grants::default()));
            shown.collect::<Vec<_>>()
        })
    };
    let visitor = reading(Viewer::showing(authors), None, writer.clone()).await;
    let answers = shows(visitor, &[1, 701, 0, 702]).await.unwrap();
    assert_eq!(answers, [Ok(true), Ok(false), Ok(false), Ok(false)]);
    let archives = Shown {
        public_users: false,
        author_archives: true,
    };
    let every = reading(Viewer::showing(archives), None, writer.clone()).await;
    assert_eq!(shows(every, &[701]).await.unwrap(), [Ok(true)]);
    let none = reading(Viewer::showing(Shown::default()), None, writer.clone()).await;
    assert_eq!(shows(none, &[1]).await.unwrap(), [Ok(false)]);
    // The screen's or the page's user.
    let own = Viewer::showing(authors);
    own.log_in(704, false);
    let own = reading(own, None, writer.clone()).await;
    assert_eq!(
        shows(own, &[704, 701]).await.unwrap(),
        [Ok(true), Ok(false)]
    );
    let lister = Viewer::showing(authors);
    lister.log_in(704, true);
    let lister = reading(lister, None, writer.clone()).await;
    assert_eq!(shows(lister, &[701]).await.unwrap(), [Ok(true)]);
    // The REST route's user, over the screen's.
    let rest = Viewer::showing(authors);
    rest.log_in(701, true);
    rest.set(704, Arc::new(|_: &str, _: &[Value]| false));
    let rest = reading(rest, None, writer.clone()).await;
    assert_eq!(
        shows(rest, &[704, 701]).await.unwrap(),
        [Ok(true), Ok(false)]
    );
    let listing = Viewer::showing(authors);
    listing.set(704, Arc::new(|cap: &str, _: &[Value]| cap == "list_users"));
    let listing = reading(listing, None, writer.clone()).await;
    assert_eq!(shows(listing, &[701]).await.unwrap(), [Ok(true)]);
    // An action's acting user: the administrator lists users, the editor not.
    let administrator = reading(Viewer::showing(authors), Some(posting()), writer.clone()).await;
    assert_eq!(shows(administrator, &[701]).await.unwrap(), [Ok(true)]);
    let editor = Posting {
        user: 701,
        ..posting()
    };
    let editor = reading(Viewer::showing(authors), Some(editor), writer.clone()).await;
    assert_eq!(
        shows(editor, &[701, 704]).await.unwrap(),
        [Ok(true), Ok(false)]
    );
    let visitor = reading(Viewer::showing(authors), None, None).await;
    assert_eq!(
        shows(visitor, &[1, 701]).await.unwrap(),
        [Ok(true), Ok(false)]
    );
    // An acting user whose capabilities cannot be loaded decides nothing.
    let unserved = reading(Viewer::showing(authors), Some(posting()), None).await;
    assert_eq!(
        shows(unserved, &[701]).await.unwrap(),
        [Err("the site is read only".to_string())]
    );
}

/// `wp_rand()` draws from zero to 4294967295 when it is given no bound or
/// a null one, and serves no bound past that.
#[tokio::test(flavor = "multi_thread")]
async fn wp_rand_takes_default_bounds_and_refuses_larger_ones() {
    let reader = reader().await;
    let live = Arc::new(Live(
        Through::Own(None, reader, None, Handle::current()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::new(Viewer::default()),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    ));
    let rand = |args: Vec<Value>| asked(&live, move |live| context_get(live, "wp_rand", &args));
    let drawn = rand(Vec::new()).await.unwrap();
    assert!(matches!(drawn, Value::Int(0..=4_294_967_295)));
    assert_eq!(
        rand(vec![Value::Null, Value::Int(2)])
            .await
            .map(|n| n.to_int() <= 2),
        Ok(true)
    );
    let past = Value::Int(4_294_967_296);
    assert_eq!(rand(vec![past]).await, Err(UNSERVED.into()));
    assert_eq!(rand(vec![Value::Bool(true)]).await, Err(UNSERVED.into()));
    let bad_max = vec![Value::Int(1), Value::Bool(true)];
    assert_eq!(rand(bad_max).await, Err(UNSERVED.into()));
    // The current user is read from a site, which this one never read.
    let user = asked(&live, |live| context_get(live, "wp_get_current_user", &[]));
    assert_eq!(user.await, Err(UNSERVED.into()));
}

/// `wp_get_current_user()`'s profile shows the login only when it is asked for.
#[tokio::test(flavor = "multi_thread")]
async fn the_current_user_shows_its_login_when_asked() {
    let site = crate::tests::site_at(None, None).await;
    let shown = |login: bool| {
        let site = site.clone();
        tokio::task::spawn_blocking(move || {
            let user = current_user(&site, 1, (true, login, false));
            String::from_utf8(hyscribe_phpser::json_encode(&user).unwrap()).unwrap()
        })
    };
    let with = shown(true).await.unwrap();
    let without = shown(false).await.unwrap();
    assert!(with.contains("\"user_login\":\"admin\""), "{with}");
    assert!(without.contains("\"user_url\"") && !without.contains("user_login"));
}

/// `wp_get_current_user()` tells the address of who is signed in where it
/// is asked for, with nothing else of the profile.
#[tokio::test(flavor = "multi_thread")]
async fn the_current_user_shows_its_address_when_asked() {
    let site = crate::tests::site_at(None, None).await;
    let shown = tokio::task::spawn_blocking(move || {
        let user = |id| current_user(&site, id, (false, false, true));
        [user(1), user(0)].map(|user| {
            let named = ["user_email", "display_name", "user_login"];
            named.map(|name| user.get_str(name).map(Value::to_php_string))
        })
    });
    let [user, visitor] = shown.await.unwrap();
    assert!(user[0].as_ref().is_some_and(|email| email.contains(&b'@')));
    assert_eq!((&user[1], &user[2]), (&None, &None));
    assert_eq!(visitor, [None, None, None]);
}

/// `[users] served` shows the meta of a user whose only role is the
/// extension's; a role with more, or the capability itself, shows no one.
#[tokio::test(flavor = "multi_thread")]
async fn staff_are_shown_the_users_they_serve() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let shop = include_str!("../../../../reference/user-query/content.sql");
    theme::tests::content_db(shop).await;
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    let writer = Some(Arc::new(writer.unwrap()));
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_string()).collect();
    let grants = Grants {
        roles: names(&["customer", "gone"]),
        capabilities: names(&["ext_manage"]),
        served_users: names(&["customer:ext_manage", "gone:ext_manage"]),
        ..Grants::default()
    };
    let shows = async |capability: &'static str, posting: Option<Posting>| {
        let viewer = Viewer::showing(Shown::default());
        if posting.is_none() {
            viewer.set(
                906,
                Arc::new(move |cap: &str, _: &[Value]| cap == capability),
            );
        }
        let live = Arc::new(reading(viewer, posting, writer.clone()).await);
        let grants = grants.clone();
        asked(&live, move |live| {
            [901, 902, 903, 904, 906, 1, 999].map(|id| live.shows_user_meta(id, &grants).unwrap())
        })
        .await
    };
    // The user acting reads their own.
    let own = [false, false, false, false, true, false, false];
    let served = [true, false, false, false, true, false, false];
    assert_eq!(shows("ext_manage", None).await, served);
    assert_eq!(shows("edit_posts", None).await, own);
    let editor = Posting {
        user: 906,
        ..posting()
    };
    assert_eq!(shows("", Some(editor)).await, own);
    for held in ["edit_posts", "ext_manage"] {
        let caps = format!(r#"a:2:{{s:4:"read";b:1;s:{}:"{held}";b:1;}}"#, held.len());
        let sql = format!(
            r#"UPDATE wp_options SET option_value = REPLACE(option_value, 's:8:"Customer";s:12:"capabilities";a:1:{{s:4:"read";b:1;}}', 's:8:"Customer";s:12:"capabilities";{caps}') WHERE option_name = 'wp_user_roles'"#
        );
        theme::tests::content_db(shop).await;
        hyscribe_testkit::writes::run_sql(&saves(), sql)
            .await
            .unwrap();
        hyscribe_db::cache::flush(&saves());
        assert_eq!(shows("ext_manage", None).await, own, "{held}");
    }
}

/// Whom a person serves is an error, and no answer of none, where the role
/// or its users cannot be read, or a list compares meta as none is served.
#[tokio::test(flavor = "multi_thread")]
async fn staff_are_told_of_a_read_that_fails() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let shop = include_str!("../../../../reference/user-query/content.sql");
    theme::tests::content_db(shop).await;
    let site = crate::tests::classic::site_on(&saves(), "").await;
    let viewer = Viewer::showing(Shown::default());
    viewer.set(906, Arc::new(|cap: &str, _: &[Value]| cap == "ext_manage"));
    let live = Arc::new(reading(viewer, None, None).await);
    live.2.read_from(&site);
    let names = |name: &str| BTreeSet::from([name.to_string()]);
    let grants = Grants {
        roles: names("customer"),
        capabilities: names("ext_manage"),
        served_users: names("customer:ext_manage"),
        ..Grants::default()
    };
    let list = UserList {
        query: hyscribe_model::UserQuery::default(),
        counted: true,
        fields: hyscribe_ext::lists::UserFields::All,
        login: false,
        email: false,
        time: std::time::Duration::from_secs(5),
        meta: None,
    };
    let told = async |meta: Option<&str>| {
        let meta = meta.map(|meta| hyscribe_phpser::json_decode(meta.as_bytes()).unwrap());
        let (list, grants) = (
            UserList {
                meta,
                ..list.clone()
            },
            grants.clone(),
        );
        asked(&live, move |live| {
            let shown = live.shows_user_meta(901, &grants);
            (shown, live.list_users(&list, &grants))
        })
        .await
    };
    let renamed = async |from: &str, to: &str| {
        let sql = format!("RENAME TABLE {from} TO {to}");
        let done = hyscribe_testkit::writes::run_sql(&saves(), sql).await;
        done.unwrap();
        hyscribe_db::cache::flush(&saves());
    };
    for table in ["wp_options", "wp_users"] {
        renamed(table, "wp_away").await;
        let (shown, listed) = told(None).await;
        renamed("wp_away", table).await;
        for why in [shown.unwrap_err(), listed.unwrap_err()] {
            assert!(why.contains(table), "{why}");
        }
    }
    let equal = r#"[{"key":"ext_tier","value":"none"}]"#;
    for (meta, found) in [(None, true), (Some(equal), false)] {
        let (shown, listed) = told(meta).await;
        assert_eq!(shown, Ok(true));
        let listed = listed.unwrap().unwrap();
        let results = listed.get_str("results").and_then(Value::as_array).unwrap();
        assert_eq!(!results.is_empty(), found);
    }
    let more = r#"[{"key":"ext_tier","value":"1","compare":">"}]"#;
    assert_eq!(told(Some(more)).await.1, Err(UNSERVED.into()));
}

/// `wp_get_current_user()`'s roles are those the user holds that the site
/// defines.
#[tokio::test(flavor = "multi_thread")]
async fn the_current_user_s_roles_are_the_defined_ones() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let oracle = Some("http://127.0.0.1:8081".to_string());
    let site = Arc::new(Site::load(db, oracle.clone(), oracle).await.unwrap());
    let roles = async || {
        let site = Arc::clone(&site);
        tokio::task::spawn_blocking(move || {
            let user = current_user(&site, 1, (false, false, false));
            String::from_utf8(hyscribe_phpser::json_encode(&user).unwrap()).unwrap()
        })
        .await
        .unwrap()
    };
    let defined = roles().await;
    assert!(
        defined.contains(r#""roles":["administrator"]"#),
        "{defined}"
    );
    let roles_only = r#"a:1:{s:6:"editor";a:0:{}}"#;
    let update = format!(
        "UPDATE wp_options SET option_value = '{roles_only}' WHERE option_name = 'wp_user_roles'"
    );
    hyscribe_testkit::writes::run_sql(&config, update)
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    let undefined = roles().await;
    assert!(undefined.contains(r#""roles":[]"#), "{undefined}");
}

/// Answers `ext_probe` by writing an option in the firing write, then
/// reading it through the extension's database call.
struct Probing(Arc<Live>, std::sync::Mutex<Option<usize>>);

impl Dispatch for Probing {
    fn attached(&self, hook: &str) -> bool {
        hook == "ext_probe"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {
        let job: hyscribe_write::actions::Job = Box::new(|write| {
            Box::pin(async move {
                update_option(write, "ext_probe", &Value::Int(1), None)
                    .await
                    .unwrap();
            })
        });
        assert!(hyscribe_write::actions::run_in_firing_write(job).is_ok());
        let own = BTreeSet::new();
        let read = BTreeSet::from(["options".to_string()]);
        let scopes = hyscribe_ext::sql::Scopes {
            options_read: BTreeSet::from(["ext_probe".to_string()]),
            ..Default::default()
        };
        let policy = hyscribe_ext::sql::Policy {
            prefix: "wp_",
            own: &own,
            read: &read,
            write: &own,
            personal: false,
            scopes: &scopes,
        };
        let query = "SELECT option_value FROM wp_options WHERE option_name = 'ext_probe'";
        let query = hyscribe_ext::sql::Prepared::raw(query).unwrap();
        let checked = hyscribe_ext::sql::check(policy, &query).unwrap();
        let bounds = Bounds {
            time: std::time::Duration::from_secs(5),
            rows: 10,
            bytes: 1000,
        };
        let rows = self.0.statement("hyscribe-test", &checked, bounds).unwrap();
        *self.1.lock().unwrap() = Some(rows.rows.len());
    }
}

/// An extension's read while a write fires its action is made in that
/// write, which sees what the write has done and the reader does not.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_while_an_action_fires_is_made_in_the_write() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, live) = scratch(Theme::new(false), Some(posting())).await;
    let probing = Arc::new(Probing(live, std::sync::Mutex::new(None)));
    let dispatch: Arc<dyn Dispatch> = probing.clone();
    let mut write = writer.begin().await.unwrap();
    hyscribe_model::hooks::within(Some(dispatch), async {
        hyscribe_write::actions::do_action(&mut write, "ext_probe", Vec::new());
    })
    .await;
    assert_eq!(*probing.1.lock().unwrap(), Some(1));
}

/// A page view, with no writer to ask, reads on the read session: rows,
/// columns, tables and indexes.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_view_reads_on_the_read_session() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let live = Live(
        Through::Own(None, reader().await, None, Handle::current()),
        None,
        Arc::new(Theme::new(false)),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let own = BTreeSet::new();
    let read = BTreeSet::from(["options".to_string()]);
    let scopes = hyscribe_ext::sql::Scopes {
        options_read: BTreeSet::from(["blogname".to_string()]),
        ..Default::default()
    };
    let policy = hyscribe_ext::sql::Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &own,
        personal: false,
        scopes: &scopes,
    };
    let query = "SELECT option_value FROM wp_options WHERE option_name = 'blogname'";
    let query = hyscribe_ext::sql::Prepared::raw(query).unwrap();
    let checked = hyscribe_ext::sql::check(policy, &query).unwrap();
    let bounds = Bounds {
        time: std::time::Duration::from_secs(5),
        rows: 10,
        bytes: 1000,
    };
    let (rows, columns, tables, indexes) = asked(&Arc::new(live), move |live| {
        (
            live.statement("hyscribe-test", &checked, bounds),
            live.columns("wp_options"),
            ["wp_options", "wp_nope"].map(|table| live.has_table(table)),
            live.indexes("wp_options"),
        )
    })
    .await;
    assert_eq!(tables, [Ok(true), Ok(false)]);
    let name = (
        "option_name".to_string(),
        vec!["option_name".to_string()],
        true,
    );
    assert!(indexes.unwrap().contains(&name));
    assert_eq!(rows.unwrap().rows.len(), 1);
    assert!(
        columns
            .unwrap()
            .iter()
            .any(|column| column.0 == "option_name")
    );
}

/// An extension keeps nothing of a page cut short: past the page's time its
/// writes are refused, a request's own calls going on.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_out_of_time_writes_nothing() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let site = Arc::try_unwrap(crate::tests::oracle_site().await)
        .ok()
        .unwrap();
    let late = Arc::new(site.with_time_limit(std::time::Duration::ZERO));
    let request = hyscribe_render::site::Request::default();
    for (own, kept) in [
        (true, Ok(true)),
        (false, Err(DbError::out_of_time().to_string())),
    ] {
        let theme = Theme::new(false);
        match own {
            true => theme.begin_request((&late, &request), None),
            false => theme.begin_blocks((&late, &request)),
        }
        let (_, live) = scratch(theme, None).await;
        let set = asked(&live, |live| {
            live.set_transient("ext_page", text("cut"), 60, false)
        });
        assert_eq!(set.await, kept);
        // Every other call asks the site this before it runs.
        assert_eq!(hyscribe_ext::Site::page_over(&*live), !own);
        live.2.end_request();
        assert!(!hyscribe_ext::Site::page_over(&*live));
    }
}

/// A connection of its own to `db`.
async fn connected(db: &Database) -> sqlx::MySqlConnection {
    use sqlx::Connection as _;
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    sqlx::MySqlConnection::connect_with(&options).await.unwrap()
}

/// The options and terms a query reads first end with the request's time, as
/// its own statements do, though another connection holds them for longer.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_s_first_reads_end_with_the_request() {
    use sqlx::Executor as _;
    use std::time::{Duration, Instant};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let limit = Duration::from_millis(300);
    let request = hyscribe_render::site::Request::default();
    for (held, args, paged) in [
        ("wp_options", r#"{"posts_per_page":1}"#, true),
        ("wp_options", r#"{"posts_per_page":1}"#, false),
        (
            "wp_terms",
            r#"{"tax_query":[{"taxonomy":"category","field":"slug","terms":"a"}]}"#,
            true,
        ),
    ] {
        let site = crate::tests::oracle_site().await;
        let site = Arc::try_unwrap(site).ok().unwrap();
        let site = Arc::new(site.with_time_limit(limit));
        let theme = Theme::new(false);
        theme.read_from(&site);
        let (writer, live) = scratch(theme, None).await;
        let live = Arc::try_unwrap(live).ok().unwrap();
        let reader = reader().await;
        let live = Arc::new(Live(
            Through::Own(None, reader, None, Handle::current()),
            live.1,
            live.2,
            live.3,
            live.4,
            live.5,
            live.6,
            live.7,
            live.8,
            live.9,
            live.10,
            live.11,
        ));
        drop(writer);
        let mut locker = connected(&saves()).await;
        let lock = sqlx::AssertSqlSafe(format!("LOCK TABLES {held} WRITE"));
        locker.execute(sqlx::raw_sql(lock)).await.unwrap();
        // The page's own time where there is one, else the request's.
        if paged {
            live.2.begin_request((&site, &request), None);
        }
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let started = Instant::now();
        let query = asked(&live, move |live| {
            live.query(&args, &[], Duration::from_secs(60))
        });
        let answer = tokio::time::timeout(Duration::from_secs(5), query).await;
        locker
            .execute(sqlx::raw_sql("UNLOCK TABLES"))
            .await
            .unwrap();
        let late = DbError::out_of_time();
        assert_eq!(answer.unwrap(), Err(failed(late)), "{held} {paged}");
        assert!(started.elapsed() >= limit);
        live.2.end_request();
    }
}

/// A statement that writes counts as a write of its extension, one that only
/// reads does not, and a table change counts for every extension.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_writes_are_counted() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let live = Live(
        Through::Own(None, own_site().await, None, Handle::current()),
        None,
        Arc::new(Theme::new(false)),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let own = BTreeSet::from(["ext_count".to_string()]);
    let none = BTreeSet::new();
    let scopes = hyscribe_ext::sql::Scopes::default();
    let policy = hyscribe_ext::sql::Policy {
        prefix: "wp_",
        own: &own,
        read: &none,
        write: &none,
        personal: false,
        scopes: &scopes,
    };
    let bounds = Bounds {
        time: std::time::Duration::from_secs(5),
        rows: 10,
        bytes: 1000,
    };
    let check = |sql: &str| {
        let query = hyscribe_ext::sql::Prepared::raw(sql).unwrap();
        hyscribe_ext::sql::check(policy, &query).unwrap()
    };
    let live = Arc::new(live);
    let read = check("SELECT 1 FROM wp_ext_count");
    let locking = check("SELECT 1 FROM wp_ext_count FOR UPDATE");
    let write = check("UPDATE wp_ext_count SET a = 1 WHERE b = 2");
    let slugs = ["count-read", "count-lock", "count-write", "count-other"];
    let before = slugs.map(|slug| live.writes(slug));
    let failed = asked(&live, move |live| {
        let mut failed = vec![live.statement("count-read", &read, bounds).is_err()];
        failed.push(live.statement("count-lock", &locking, bounds).is_err());
        for _ in 0..3 {
            failed.push(live.statement("count-write", &write, bounds).is_err());
        }
        failed.push(live.drop_table("ext_count").is_err());
        failed.push(live.truncate_table("ext_count").is_err());
        failed.push(live.delta("", &BTreeSet::new()).is_err());
        failed
    })
    .await;
    assert!(failed.iter().all(|failed| *failed), "no table, no writer");
    // A table change is counted for every extension: the three above.
    let after = slugs.map(|slug| live.writes(slug));
    let counts: Vec<u64> = after.iter().zip(before).map(|(a, b)| a - b).collect();
    assert_eq!(counts, [3, 1 + 3, 3 + 3, 3]);
}

/// A write another HyScribe process made, which the stamp file shows, counts
/// for every extension, with the object cache off as well.
#[tokio::test(flavor = "multi_thread")]
async fn the_writes_of_another_process_are_counted() {
    let dir = std::env::temp_dir().join(format!("hyscribe-writes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let stamp = dir.join("object-cache.stamp");
    // The default install's site, which no other test gives a stamp file.
    let db = hyscribe_db::Db::connect(&fixture_database()).await.unwrap();
    let settings = hyscribe_db::cache::Settings {
        on: false,
        bytes: 1 << 20,
        ttl: std::time::Duration::from_secs(60),
        stamp: Some(stamp.clone()),
        clock: std::time::Instant::now,
        wall: std::time::SystemTime::now,
        track_commits: false,
    };
    db.configure_cache(Some(settings));
    let live = Live(
        Through::Own(None, db.clone(), None, Handle::current()),
        None,
        Arc::new(Theme::new(false)),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let counted = || live.writes("outside-write");
    let before = counted();
    let seen = db.outside_writes();
    assert_eq!(db.outside_writes(), seen);
    // Another process replaces the stamp file.
    let replaced = dir.join("replacing");
    std::fs::write(&replaced, "1").unwrap();
    std::fs::rename(&replaced, &stamp).unwrap();
    assert!(counted() > before);
    assert_eq!(db.outside_writes(), seen + 1);
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let made = Acted::new(
        &mut write,
        |site| Err(site.writes("outside-write")),
        posting(),
    );
    let action = made.await.err().unwrap();
    assert!(action > before);
    assert!(counted() >= action);
    db.configure_cache(None);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A post type whose arguments the writes do not port fails every post
/// write of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_type_the_writes_do_not_port_fails_its_writes() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_writer, live) = scratch(Theme::new(false), Some(posting())).await;
    let own = OwnType {
        name: "ext_item".into(),
        args: hyscribe_phpser::json_decode(br#"{"query_var":"x"}"#).unwrap(),
        taxonomies: Vec::new(),
        statuses: Vec::new(),
    };
    let failed = asked(&live, move |live| {
        let none = Value::Null;
        (
            live.update_post(&none, &saved(&own)),
            live.remove_post(1, ("ext_item", Some(&own)), Removal::Trash),
        )
    })
    .await;
    let refused = Err(failed.0.clone().unwrap_err());
    assert!(refused.clone().unwrap_err().contains("query_var"));
    assert_eq!(failed.1, refused.map(|()| false));
}

/// `cron::schedule` refuses what PHP answers false for, and reads and
/// clears what it scheduled; a read only site schedules nothing.
#[tokio::test(flavor = "multi_thread")]
async fn events_are_scheduled_as_the_cron_option_holds_them() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_writer, live) = scratch(Theme::new(false), None).await;
    let one = [text("x")];
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let grants = hyscribe_ext::Grants {
        actions: names(&["ext_event"]),
        schedules: names(&["ext_minute=60"]),
        ..hyscribe_ext::Grants::default()
    };
    let own = grants.clone();
    let answers = asked(&live, move |live| {
        (
            live.schedule(&own, 0, None, "ext_event", &[]),
            live.schedule(&own, 1, Some("often"), "ext_event", &[]),
            live.schedule(&own, 4_102_444_800, Some("weekly"), "ext_event", &one),
            live.next_scheduled("ext_event", &one),
            live.unschedule("ext_event", &one),
            live.next_scheduled("ext_event", &one),
            // A recurrence of its own is known to its extension alone.
            live.schedule(&own, 4_102_444_800, Some("ext_minute"), "ext_event", &[]),
            live.schedule(
                &hyscribe_ext::Grants::default(),
                4_102_444_800,
                Some("ext_minute"),
                "ext_event",
                &[],
            ),
        )
    })
    .await;
    let refused = |why: &str| Err(why.to_string());
    assert_eq!(answers.0, refused("0 is not a timestamp"));
    assert_eq!(answers.1, refused("often is not a recurrence"));
    assert_eq!(answers.2, Ok(()));
    assert_eq!(answers.3, Some(4_102_444_800));
    assert_eq!(answers.4, Ok(1));
    assert_eq!(answers.5, None);
    assert_eq!(answers.6, Ok(()));
    assert_eq!(answers.7, refused("ext_minute is not a recurrence"));
    // No more events of its hooks wait than the cap lets it keep.
    let own = grants.clone();
    let filled = asked(&live, move |live| {
        let at = 4_102_444_800;
        let scheduled = (0..hyscribe_ext::MAX_PENDING_EVENTS as i64 + 1)
            .map(|n| live.schedule(&own, at, None, "ext_event", &[Value::Int(n)]));
        scheduled.collect::<Vec<_>>()
    })
    .await;
    // One was waiting already, the recurring event of `ext_minute`.
    let last = filled.last().cloned();
    assert_eq!(filled.iter().filter(|answer| answer.is_ok()).count(), 255);
    assert_eq!(
        last,
        Some(refused("too many events of this extension wait to run"))
    );
    // Another extension's hook does not count against it.
    let other = hyscribe_ext::Grants {
        actions: names(&["other_event"]),
        ..hyscribe_ext::Grants::default()
    };
    let answer = asked(&live, move |live| {
        live.schedule(&other, 4_102_444_800, None, "other_event", &[])
    })
    .await;
    assert_eq!(answer, Ok(()));
    let read_only = Live(
        Through::Own(None, reader().await, None, Handle::current()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let next = tokio::task::spawn_blocking(move || read_only.next_scheduled("ext_event", &[]));
    // Without a writer the `cron` option is read on the read connection.
    assert_eq!(next.await.unwrap(), Some(4_102_444_800));
}

/// The cron, with the test extension active, runs its events as PHP's
/// `wp-cron.php` runs its plugin's: rescheduled or unscheduled, then its
/// callbacks fired with each event's arguments; another plugin's hook stays.
#[tokio::test(flavor = "multi_thread")]
async fn the_cron_runs_an_extension_s_events_as_php() {
    use hyscribe_write::cron::{Extensions, run, wp_get_ready_cron_jobs};
    let _turn = crate::admin::saves::tests::turn().await;
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let now = crate::now();
    let setup = async |conn: &mut hyscribe_db::Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let event = |every: &str, interval: i64| {
            Value::Array(vec![
                (Key::String(b"schedule".to_vec()), text(every)),
                (Key::String(b"args".to_vec()), Value::Array(Vec::new())),
                (Key::String(b"interval".to_vec()), Value::Int(interval)),
            ])
        };
        let none = Key::String(b"40cd750bba9870f18aada2478b24840a".to_vec());
        let once = Value::Array(vec![
            (Key::String(b"schedule".to_vec()), Value::Bool(false)),
            (Key::String(b"args".to_vec()), listed(&[text("x")])),
        ]);
        let x = Key::String(b"00955a71896ca71cce454153103cfd4d".to_vec());
        let hooks = vec![
            (
                Key::String(b"ext_event".to_vec()),
                Value::Array(vec![(none.clone(), event("hourly", 3_600)), (x, once)]),
            ),
            (
                Key::String(b"oracle_plugin_hook".to_vec()),
                Value::Array(vec![(none.clone(), event("hourly", 3_600))]),
            ),
            (
                Key::String(b"wp_scheduled_delete".to_vec()),
                Value::Array(vec![(none, event("daily", 86_400))]),
            ),
        ];
        let crons = Value::Array(vec![
            (Key::Int(now), Value::Array(hooks)),
            (Key::String(b"version".to_vec()), Value::Int(2)),
        ]);
        update_option(&mut write, "cron", &crons, None)
            .await
            .unwrap();
        let active = listed(&[text(FILE)]);
        update_option(&mut write, "active_plugins", &active, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        Ok::<(), String>(())
    };
    let action = async |conn: &mut hyscribe_db::Connection, ()| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let given = (hyscribe_config::Constants::default(), None, None);
        let cron = cron_extensions(&mut write, runtime.clone(), given).await;
        let cron = cron.unwrap();
        assert!(cron.answers("ext_event"));
        assert!(!cron.answers("oracle_plugin_hook"));
        let ctx = Context {
            user: 0,
            can_publish: false,
            home: b"http://127.0.0.1:8081".to_vec(),
            upload_host: b"127.0.0.1:8081".to_vec(),
            unfiltered_html: false,
            is_admin: false,
            constants: hyscribe_config::Constants::default(),
            now,
        };
        let uploads = dir.path().join("uploads");
        let due = wp_get_ready_cron_jobs(&mut write, now, (Some(&cron), None)).await;
        for event in due.unwrap() {
            run(
                &mut write,
                (&ctx, uploads.as_path().into()),
                &event,
                (Some(&cron), None),
            )
            .await
            .unwrap();
        }
        write.commit().await.unwrap();
        Ok(())
    };
    hyscribe_testkit::writes::check_writes(&fixture_database(), "cron-extension", setup, action)
        .await
        .unwrap();
}

/// What the functions a mail is made with answer in a cron event is PHP's,
/// over the site as the event finds it.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_reads_the_site_as_php() {
    use hyscribe_write::cron::Extensions;
    let _turn = crate::admin::saves::tests::turn().await;
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let site = crate::tests::classic::site_on(&fixture_database(), "").await;
    let site = crate::admin::tests::salted(Arc::try_unwrap(site).ok().unwrap());
    let site = Arc::new(site);
    let setup = async |conn: &mut hyscribe_db::Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        update_option(&mut write, "ext_hooks", &text("cron-reads"), None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        Ok::<(), String>(())
    };
    let action = async |conn: &mut hyscribe_db::Connection, ()| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let given = (hyscribe_config::Constants::default(), None, None);
        let cron = cron_extensions(&mut write, runtime.clone(), given).await;
        let cron = Cron {
            active: vec![FILE.into()],
            ..cron.unwrap()
        };
        let cron = cron.over(Some(site.clone()));
        cron.fire(&mut write, "ext_event", Vec::new())
            .await
            .unwrap();
        write.commit().await.unwrap();
        Ok(())
    };
    let golden = "cron-extension-reads";
    hyscribe_testkit::writes::check_writes(&fixture_database(), golden, setup, action)
        .await
        .unwrap();
}

/// An event whose site cannot be read fails and is tried again, and none of
/// its callbacks ran; where only its registrations are asked, there are none.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_waits_for_a_site_that_reads() {
    use hyscribe_write::cron::Extensions;
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let writer = Writer::open(&saves(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let mut write = writer.begin().await.unwrap();
    let given = (hyscribe_config::Constants::default(), None, None);
    let cron = cron_extensions(&mut write, runtime, given).await.unwrap();
    let broken = crate::tests::missing_tables(Default::default()).await;
    let cron = Cron {
        active: vec![FILE.into()],
        ..cron
    };
    let cron = cron.over(Some(broken));
    let failed = cron.fire(&mut write, "ext_event", Vec::new()).await;
    assert!(failed.is_err());
    assert_eq!(write.option_value("ext_ran").await.unwrap(), None);
    let registered = cron.registrations(&mut write).await;
    assert!(registered.args.is_empty() && registered.types.is_empty());
}

/// A callback of an event reads what its action wrote before the action
/// ends, as on PHP's one connection, and nobody else does.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_reads_what_its_action_wrote() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let writer = Writer::open(&saves(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let site = crate::tests::classic::site_on(&saves(), "").await;
    let mut write = writer.begin().await.unwrap();
    let given = (hyscribe_config::Constants::default(), None, None);
    let cron = cron_extensions(&mut write, runtime, given).await.unwrap();
    let cron = Cron {
        active: vec![FILE.into()],
        ..cron
    };
    let cron = cron.over(Some(site.clone()));
    write.set_post_name(1, b"renamed").await.unwrap();
    let mut acted = cron.acted(&mut write, None).await.unwrap().unwrap();
    let now = acted.site.clone().unwrap();
    let (found, seen) = std::sync::mpsc::channel();
    let handle = Handle::current();
    let run: Run = Box::new(move |_| {
        let post = handle.block_on(now.db.post(1)).unwrap().unwrap();
        found.send(post.name).unwrap();
        None
    });
    acted.run(&mut write, run).await;
    assert_eq!(seen.recv().unwrap(), b"renamed");
    let outside = site.db.post(1).await.unwrap().unwrap();
    assert_eq!(outside.name, b"hello-world");
}

/// The cron publishes the scheduled posts of an extension's types as PHP
/// does, a type on core's categories filed under the default one; the type
/// is not known without the extension.
#[tokio::test(flavor = "multi_thread")]
async fn the_cron_publishes_an_extension_s_posts_as_php() {
    use hyscribe_write::cron::{Extensions, run, wp_get_ready_cron_jobs, wp_schedule_single_event};
    let _turn = crate::admin::saves::tests::turn().await;
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let now = crate::now();
    let setup = async |conn: &mut hyscribe_db::Connection| {
        let state = include_str!("../../../../reference/rest/own-more.sql");
        let rows = state.lines().filter(|row| row.starts_with("INSERT INTO `"));
        let missed = [
            "UPDATE wp_posts SET post_status = 'future', post_date = '2026-01-01 10:00:00', \
             post_date_gmt = '2026-01-01 10:00:00' WHERE ID IN (9812, 9815)",
            "DELETE FROM wp_term_relationships WHERE object_id = 9815",
        ];
        for sql in rows.chain(missed) {
            let sql = sqlx::AssertSqlSafe(sql);
            sqlx::raw_sql(sql).execute(&mut *conn).await.unwrap();
        }
        let mut write = writer.begin_on(conn).await.unwrap();
        for id in [9812, 9815] {
            let (at, id) = ((now, 1_767_261_600), listed(&[Value::Int(id)]));
            wp_schedule_single_event(&mut write, at, "publish_future_post", &id)
                .await
                .unwrap();
        }
        for (name, value) in [
            ("active_plugins", listed(&[text(FILE)])),
            ("ext_screens", text("terms")),
        ] {
            update_option(&mut write, name, &value, None).await.unwrap();
        }
        write.commit().await.unwrap();
        Ok::<(), String>(())
    };
    let action = async |conn: &mut hyscribe_db::Connection, ()| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let given = (hyscribe_config::Constants::default(), None, None);
        let cron = cron_extensions(&mut write, runtime.clone(), given).await;
        let cron = cron.unwrap();
        let given = (hyscribe_config::Constants::default(), None, None);
        let none = Cron {
            active: Vec::new(),
            ..cron_extensions(&mut write, runtime.clone(), given)
                .await
                .unwrap()
        };
        none.fire(&mut write, "ext_event", Vec::new())
            .await
            .unwrap();
        let none = none.registrations(&mut write).await;
        assert!(none.args.is_empty() && none.types.is_empty());
        let types = cron.registrations(&mut write).await.types;
        let item = types.iter().find(|(name, _)| name == "ext_item");
        assert!(item.is_some_and(|(_, taken)| taken.is_ok()));
        let ctx = Context {
            user: 0,
            can_publish: false,
            home: b"http://127.0.0.1:8081".to_vec(),
            upload_host: b"127.0.0.1:8081".to_vec(),
            unfiltered_html: false,
            is_admin: false,
            constants: hyscribe_config::Constants::default(),
            now,
        };
        let uploads = dir.path().join("uploads");
        let due = wp_get_ready_cron_jobs(&mut write, now, (Some(&cron), None)).await;
        let due = due.unwrap().into_iter();
        let mut due: Vec<_> = due.filter(|event| event.at == 1_767_261_600).collect();
        due.sort_by_key(|event| event.args.as_array().unwrap()[0].1.to_int());
        assert_eq!(due.len(), 2);
        let on = (&ctx, uploads.as_path().into());
        for event in due {
            run(&mut write, on, &event, (Some(&cron), None))
                .await
                .unwrap();
        }
        write.commit().await.unwrap();
        Ok(())
    };
    hyscribe_testkit::writes::check_writes(&fixture_database(), "cron-own-publish", setup, action)
        .await
        .unwrap();
}

/// `wp-cron.php` loads WordPress before it runs an event: an extension's
/// callback on `init` has run once when its event's callback does, and a
/// request an event makes has no `init` for an extension that hooks none.
#[tokio::test(flavor = "multi_thread")]
async fn a_cron_event_runs_after_init() {
    use hyscribe_write::cron::Extensions;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let writer = Writer::open(&config, Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let mut write = writer.begin().await.unwrap();
    let active = listed(&[text(FILE)]);
    update_option(&mut write, "active_plugins", &active, None)
        .await
        .unwrap();
    update_option(&mut write, "ext_hooks", &text("init"), None)
        .await
        .unwrap();
    let given = (hyscribe_config::Constants::default(), None, None);
    let cron = cron_extensions(&mut write, runtime, given).await.unwrap();
    cron.fire(&mut write, "ext_event", Vec::new())
        .await
        .unwrap();
    let ran = write.option_value("ext_ran").await.unwrap();
    assert_eq!(ran.as_deref(), Some(&b"init 1"[..]));
}

/// In an action without a site, `wp_upload_dir()` is the uploads folder
/// under `siteurl` as the admin URL has it, and only an attachment's own
/// file gets its metadata.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_s_uploads_are_its_site_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = crate::Uploads::new(dir.path().into(), 1 << 20, limits);
    let placing = Posting {
        uploads: Some(Arc::new(uploads)),
        ..posting()
    };
    let (_, live) = scratch(Theme::new(true), Some(placing)).await;
    let found = asked(&live, |live| {
        context_get(live, "wp_upload_dir", &[text("2026-12-15")])
    });
    let found = found.await.unwrap();
    let url = found.as_array().and_then(|entries| lookup(entries, "url"));
    let url = url.map(|url| url.to_php_string());
    assert_eq!(
        url,
        Some(b"http://127.0.0.1:8081/wp-content/uploads/2026/12".to_vec())
    );
    assert_eq!(
        asked(&live, |live| live.place_upload("a.png", b"a")).await,
        Ok(true)
    );
    let metadata = asked(&live, |live| {
        live.attachment_metadata(1, "a.png").map(|_| ())
    });
    assert_eq!(
        metadata.await,
        Err("1 is not an attachment of a.png".into())
    );
    let attached = |file: &'static str| {
        asked(&live, move |live| {
            let meta = live.update_meta(ObjectKind::Post, 1, "_wp_attached_file", text(file), None);
            meta.unwrap();
            live.attachment_metadata(1, file).map(|_| ())
        })
    };
    assert_eq!(
        asked(&live, |live| live.place_upload("a.mp4", b"a")).await,
        Ok(true)
    );
    assert_eq!(
        attached("a.mp4").await,
        Err(failed(crate::uploads::Refused::Failed(
            "no metadata was made".into()
        )))
    );
    assert!(attached("gone.png").await.is_err());
    // An action of no uploads folder, and calls outside an action, place nothing.
    let (_, live) = scratch(Theme::new(true), Some(posting())).await;
    let fields = Value::Array(Vec::new());
    let inserted = asked(&live, move |live| live.insert_attachment(&fields, "a.png"));
    assert_eq!(inserted.await, Err("the site has no uploads folder".into()));
    let (_, live) = scratch(Theme::new(true), None).await;
    let found = asked(&live, |live| context_get(live, "wp_upload_dir", &[]));
    assert_eq!(found.await, Err(UNSERVED.into()));
    let unserved = asked(&live, |live| {
        [
            live.place_upload("a.png", b"a").map(drop),
            live.insert_attachment(&Value::Null, "a.png").map(drop),
            live.attachment_metadata(1, "a.png").map(drop),
            live.protect_folder("logs", "deny from all"),
        ]
    });
    for answer in unserved.await {
        assert_eq!(answer, Err(UNSERVED.into()));
    }
}

/// In an action without a site, the site's addresses are under the ones the
/// action has, pretty permalinks among them, and nothing without either.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_s_addresses_are_its_site_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let placed = Posting {
        home: "https://a.test".into(),
        admin: "https://a.test/wp/hs-admin/".into(),
        ..posting()
    };
    let (_, live) = scratch(Theme::new(true), Some(placed)).await;
    let found = asked(&live, |live| {
        let structure = text("/%postname%/");
        hyscribe_ext::Site::update_option(live, "permalink_structure", structure, None).unwrap();
        let read = |name: &str, args: &[Value]| {
            let url = context_get(live, name, args).unwrap();
            String::from_utf8(url.to_php_string()).unwrap()
        };
        [
            read("home_url", &[text("/b")]),
            read("admin_url", &[text("edit.php?x")]),
            read("wp_login_url", &[]),
            read("wp_registration_url", &[]),
            read("rest_url", &[text("ext/v1/a")]),
        ]
    });
    assert_eq!(
        found.await,
        [
            "https://a.test/b",
            "https://a.test/wp/hs-admin/edit?x",
            "https://a.test/wp/hs-login",
            "https://a.test/wp/hs-login?action=register",
            "https://a.test/wp-json/ext/v1/a",
        ]
    );
    let (_, live) = scratch(Theme::new(true), None).await;
    let found = asked(&live, |live| context_get(live, "home_url", &[]));
    assert_eq!(found.await, Err(UNSERVED.into()));
}

/// The files an extension keeps are the site's uploads folder's, an
/// upload that arrived is kept by its `tmp_name`, and a site without a
/// folder keeps nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_files_an_extension_keeps_are_its_site_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = crate::Uploads::new(dir.path().into(), 1 << 20, limits);
    let placing = Posting {
        uploads: Some(Arc::new(uploads)),
        ..posting()
    };
    let (_, live) = scratch(Theme::new(true), Some(placing)).await;
    live.7.set((
        Default::default(),
        vec![
            ("tmp1".into(), Bytes::from("a,b\n")),
            ("tmp2".into(), Bytes::from("c\n")),
        ],
    ));
    let calls = vec![
        KeptCall::Append("logs".into(), "a.log".into(), b"one".to_vec(), false),
        KeptCall::Append("logs".into(), "a.log".into(), b"two".to_vec(), false),
        KeptCall::Read("logs".into(), "a.log".into(), 2, 3),
        KeptCall::Take("logs".into(), "in.csv".into(), "tmp1".into()),
        KeptCall::Take("logs".into(), "in.csv".into(), "tmp2".into()),
        KeptCall::Take("logs".into(), "x.csv".into(), "tmp1".into()),
        KeptCall::Read("logs".into(), "none".into(), 0, 1),
        KeptCall::Remove("logs".into(), "a.log".into()),
        KeptCall::Remove("logs".into(), "a.log".into()),
        KeptCall::List("logs".into(), None),
        KeptCall::Append("logs".into(), "day/b.log".into(), b"xy".to_vec(), false),
        KeptCall::List("logs".into(), Some("day".into())),
    ];
    let answers = asked(&live, move |live| {
        calls.iter().map(|call| live.keep(call)).collect::<Vec<_>>()
    });
    let answers = answers.await;
    let sizes: Vec<_> = answers
        .iter()
        .map(|answer| answer.as_ref().map(|kept| kept.size))
        .collect();
    assert_eq!(sizes[0], Ok(3));
    assert_eq!(sizes[1], Ok(6));
    assert_eq!(answers[2].as_ref().unwrap().bytes, b"etw");
    assert_eq!(sizes[3], Ok(4));
    assert!(
        sizes[4].as_ref().unwrap_err().contains("already"),
        "{sizes:?}"
    );
    assert_eq!(
        sizes[5].as_ref().unwrap_err().as_str(),
        "no such file arrived"
    );
    assert!(
        sizes[6].as_ref().unwrap_err().contains("not found"),
        "{sizes:?}"
    );
    assert!(answers[7].as_ref().unwrap().removed);
    assert!(!answers[8].as_ref().unwrap().removed);
    let listed = &answers[9].as_ref().unwrap().entries;
    assert_eq!(
        listed
            .iter()
            .map(|entry| (entry.0.as_str(), entry.1))
            .collect::<Vec<_>>(),
        [("in.csv", 4)]
    );
    // A file one sub folder down is kept and listed in its sub folder.
    assert_eq!(sizes[10], Ok(2));
    let listed = &answers[11].as_ref().unwrap().entries;
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].0.as_str(), listed[0].1), ("b.log", 2));
    let day = dir.path().join("logs/day/b.log");
    assert_eq!(std::fs::read(day).unwrap(), b"xy");
    // Before an admin action's own checks, files are listed and read but
    // none is written or removed.
    live.hold_writes(true);
    let held = asked(&live, |live| {
        let listed = live.keep(&KeptCall::List("logs".into(), None));
        let read = live.keep(&KeptCall::Read("logs".into(), "in.csv".into(), 0, 9));
        let written = KeptCall::Append("logs".into(), "c.log".into(), b"z".to_vec(), false);
        let removed = KeptCall::Remove("logs".into(), "in.csv".into());
        let refused = [live.keep(&written), live.keep(&removed)];
        (
            listed.map(|kept| kept.entries.len()),
            read.map(|kept| kept.bytes),
            refused.map(Result::err),
        )
    });
    let (listed, read, refused) = held.await;
    assert_eq!(listed, Ok(1));
    assert_eq!(read, Ok(b"a,b\n".to_vec()));
    assert_eq!(refused, [Some(UNCHECKED.into()), Some(UNCHECKED.into())]);
    assert!(!dir.path().join("logs/c.log").exists());
    assert!(dir.path().join("logs/in.csv").exists());
    let (_, live) = scratch(Theme::new(true), Some(posting())).await;
    let none = asked(&live, |live| {
        live.keep(&KeptCall::List("logs".into(), None)).map(drop)
    });
    assert_eq!(none.await, Err("the site has no uploads folder".into()));
}

/// A cron event's outbox keeps 50 messages and 2 MiB of them, no more, and
/// is empty and as roomy again once taken.
#[test]
fn an_event_s_mail_outbox_holds_fifty_messages_and_two_mebibytes() {
    let mail = |size: usize| Mail {
        to: b"a@x.test".to_vec(),
        subject: b"S".to_vec(),
        message: vec![b'm'; size],
        headers: Vec::new(),
        attachments: Vec::new(),
    };
    let outbox = Outbox::default();
    for _ in 0..50 {
        assert_eq!(outbox.keep(mail(0)), Ok(()));
    }
    assert!(outbox.keep(mail(0)).is_err());
    assert_eq!(outbox.take().len(), 50);
    assert!(outbox.take().is_empty());
    // 8 + 1 + the body is the size of a message: the last byte fits, the next does not.
    let room = (2 << 20) - 9;
    assert_eq!(outbox.keep(mail(room)), Ok(()));
    assert!(outbox.keep(mail(0)).is_err());
    assert_eq!(outbox.take().len(), 1);
    assert_eq!(
        outbox.keep(mail(room + 1)),
        Err("the event's mail is more than an event may send".into())
    );
    assert_eq!(outbox.keep(mail(room)), Ok(()));
    // The files a message attaches are of its size.
    assert_eq!(outbox.take().len(), 1);
    let mut files = mail(room - 2);
    files.attachments.push(hyscribe_mail::Attachment {
        path: "uploads/a/1.txt".into(),
        bytes: Some(b"abc"[..].into()),
    });
    assert!(outbox.keep(files.clone()).is_err());
    files.message.pop();
    assert_eq!(outbox.keep(files), Ok(()));
    // Once the event's mail has left, a message from a mail hook's callback
    // has no outbox to wait in.
    outbox.close();
    assert_eq!(
        outbox.keep(mail(0)),
        Err("the event's mail has already been sent".into())
    );
}

/// A request's host functions, mailing through `mailer`.
async fn mailing(mailer: Mailer) -> Arc<Live> {
    let site = crate::tests::classic::site_on(&fixture_database(), "").await;
    Arc::new(Live(
        Through::Own(None, site.db.clone(), None, Handle::current()),
        None,
        Arc::new(Theme::new(false)),
        Arc::default(),
        Arc::default(),
        Some(Mailing::Now(Arc::new(mailer), Handle::current())),
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    ))
}

/// A request's mail is queued: a relay that never answers keeps nobody
/// waiting, and a message past what one request sends is PHP's false.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_s_mail_waits_for_no_relay() {
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mail = hyscribe_config::Mail {
        smtp: Some(hyscribe_config::Smtp {
            host: "127.0.0.1".into(),
            port: silent.local_addr().unwrap().port(),
            tls: hyscribe_config::SmtpTls::None,
            login: None,
        }),
        from: None,
    };
    let (mailer, _) = Mailer::new(
        &mail,
        b"http://example.test",
        Arc::new(hyscribe_mail::NoHooks),
    );
    let live = mailing(mailer).await;
    let message = Message {
        to: vec!["a@example.test".into()],
        subject: "Order".into(),
        body: "Placed".into(),
        headers: Vec::new(),
        attachments: Vec::new(),
    };
    let started = std::time::Instant::now();
    let sent = asked(&live, move |live| {
        (0..=OUTBOX_MESSAGES)
            .map(|_| live.mail(&message))
            .collect::<Vec<_>>()
    });
    let mut wanted = vec![Ok(true); OUTBOX_MESSAGES];
    wanted.push(Ok(false));
    assert_eq!(sent.await, wanted);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

/// The `List-Unsubscribe` headers an extension gives `mail::send` stay on its
/// message, from a request and from a cron event.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_mail_says_how_to_unsubscribe() {
    #[derive(Default)]
    struct Kept(std::sync::Mutex<Vec<Option<hyscribe_mail::Unsubscribe>>>);

    impl hyscribe_mail::Hooks for Kept {
        fn phpmailer_init(&self, message: &hyscribe_mail::Outgoing) -> Option<bool> {
            self.0.lock().unwrap().push(message.unsubscribe.clone());
            Some(true)
        }
    }

    let kept = Arc::new(Kept::default());
    let mailer = || {
        let off = hyscribe_config::Mail {
            smtp: None,
            from: None,
        };
        Mailer::new(&off, b"http://example.test", kept.clone()).0
    };
    let message = Message {
        to: vec!["a@example.test".into()],
        subject: "News".into(),
        body: "Hello".into(),
        headers: vec![
            "List-Unsubscribe: <https://example.test/u?t=1>".into(),
            "List-Unsubscribe-Post: List-Unsubscribe=One-Click".into(),
        ],
        attachments: Vec::new(),
    };
    let queued = wp_mail_args(&message, Vec::new()).unwrap();
    let live = mailing(mailer()).await;
    assert_eq!(
        asked(&live, move |live| live.mail(&message)).await,
        Ok(true)
    );
    send_all(&Arc::new(mailer()), vec![(None, queued)]).await;
    let wanted = Some(hyscribe_mail::Unsubscribe {
        addresses: "<https://example.test/u?t=1>".into(),
        one_click: true,
    });
    assert_eq!(*kept.0.lock().unwrap(), [wanted.clone(), wanted]);
}

/// `s` is set on a list screen alone, and any other var as the query serves it.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_is_set_on_a_list_screen_only() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let none = std::collections::BTreeMap::new();
    let empty = Value::String(Vec::new());
    for admin in [true, false] {
        let (_, live) = scratch(Theme::new(admin), None).await;
        let set = |name: &str| live.main_query_var(name, &empty, &none).is_ok();
        assert_eq!((set("s"), set("post_type")), (admin, false));
    }
}

/// A message attaches the files of the site's uploads folder, one that is
/// not there or is a link without its bytes; past the bounds it is not sent.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_mail_attaches_its_files() {
    #[derive(Default)]
    struct Kept(std::sync::Mutex<Vec<Vec<hyscribe_mail::Attachment>>>);

    impl hyscribe_mail::Hooks for Kept {
        fn phpmailer_init(&self, message: &hyscribe_mail::Outgoing) -> Option<bool> {
            self.0.lock().unwrap().push(message.attachments.clone());
            Some(true)
        }
    }

    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("own/a");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("1.txt"), b"one").unwrap();
    std::fs::write(folder.join("full.bin"), vec![b'f'; ATTACHED_BYTES as usize]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hostname", folder.join("link.txt")).unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = Arc::new(crate::Uploads::new(dir.path().into(), 1 << 20, limits));
    let kept = Arc::new(Kept::default());
    let off = hyscribe_config::Mail::default();
    let mailer = Arc::new(Mailer::new(&off, b"http://example.test", kept.clone()).0);
    let message = |paths: &[&str]| Message {
        to: vec!["a@example.test".into()],
        subject: "Files".into(),
        body: "Attached".into(),
        headers: Vec::new(),
        attachments: paths.iter().map(|path| (*path).into()).collect(),
    };
    let sent = [
        message(&["uploads/own/a/1.txt", "uploads/own/a/none.txt"]),
        message(&["uploads/own/a/link.txt", "own/a/1.txt"]),
        message(&["uploads/own/a/full.bin"]),
        message(&["uploads/own/a/full.bin", "uploads/own/a/1.txt"]),
        message(&["uploads/own/a/1.txt"; MAX_ATTACHMENTS]),
        message(&["uploads/own/a/1.txt"; MAX_ATTACHMENTS + 1]),
        Message {
            to: vec!["a@example.test,b@example.test".into()],
            ..message(&[])
        },
    ];
    // A page's extensions read the site's folder, an action's its own.
    let site = crate::tests::classic::site_on(&fixture_database(), "").await;
    let page = Theme::new(false);
    let site = Arc::new(
        Arc::into_inner(site)
            .unwrap()
            .with_uploads(crate::Uploads::new(
                dir.path().into(),
                1 << 20,
                hyscribe_config::ImageLimits::default(),
            )),
    );
    page.read_from(&site);
    let placing = Posting {
        uploads: Some(uploads),
        ..posting()
    };
    for (theme, posting) in [(page, None), (Theme::new(true), Some(placing))] {
        let (_, mut live) = scratch(theme, posting).await;
        let own = Arc::get_mut(&mut live).unwrap();
        own.5 = Some(Mailing::Now(mailer.clone(), Handle::current()));
        let sent = sent.clone();
        let answers = asked(&live, move |live| {
            sent.iter()
                .map(|message| live.mail(message))
                .collect::<Vec<_>>()
        });
        let mut wanted = [true, true, true, false, true, false].map(Ok).to_vec();
        wanted.push(Err(UNSERVED.to_string()));
        assert_eq!(answers.await, wanted);
        let got: Vec<Vec<_>> = std::mem::take(&mut *kept.0.lock().unwrap())
            .into_iter()
            .map(|files| {
                let sizes = files
                    .iter()
                    .map(|f| f.bytes.as_ref().map(|bytes| bytes.len()));
                sizes.collect()
            })
            .collect();
        let full = Some(ATTACHED_BYTES as usize);
        let wanted = [
            vec![Some(3), None],
            vec![None, None],
            vec![full],
            vec![Some(3); MAX_ATTACHMENTS],
        ];
        assert_eq!(got, wanted);
    }
}

/// A cron event's messages are submitted one after another, in their queued
/// order, so a slow relay cannot make their waits overlap or reorder them.
#[tokio::test(flavor = "multi_thread")]
async fn an_event_s_mail_is_sent_in_order() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Serial {
        active: AtomicUsize,
        most: AtomicUsize,
        seen: std::sync::Mutex<Vec<String>>,
    }

    impl hyscribe_mail::Hooks for Serial {
        fn pre_wp_mail(&self, atts: &Mail) -> Option<bool> {
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(active, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(10));
            let subject = String::from_utf8_lossy(&atts.subject).into_owned();
            self.seen.lock().unwrap().push(subject);
            self.active.fetch_sub(1, Ordering::SeqCst);
            Some(true)
        }
    }

    let relay = Arc::new(Serial::default());
    let mail = hyscribe_config::Mail {
        smtp: None,
        from: None,
    };
    let (mailer, _) = Mailer::new(&mail, b"https://example.test", relay.clone());
    let mailer = Arc::new(mailer);
    let mails = (0..8)
        .map(|n| {
            let mail = Mail {
                to: b"a@example.test".to_vec(),
                subject: n.to_string().into_bytes(),
                ..Mail::default()
            };
            (None, mail)
        })
        .collect();
    send_all(&mailer, mails).await;
    let seen = relay.seen.lock().unwrap().clone();
    let ordered: Vec<String> = (0..8).map(|n| n.to_string()).collect();
    assert_eq!(seen, ordered);
    assert_eq!(relay.most.load(Ordering::SeqCst), 1);
}

/// The command line's default sender follows `WP_HOME`, falling back to the
/// stored home URL when there is no override.
#[test]
fn command_line_mail_uses_the_effective_home() {
    let stored = "https://production.example";
    let staging = "https://staging.example";
    assert_eq!(command_home(stored, Some(staging)), staging);
    assert_eq!(command_home(stored, None), stored);
}

/// A refused upload answers as PHP words it: its message as the error, what
/// is not ported or failed as a failure.
#[test]
fn a_refused_upload_answers_in_php_s_words() {
    use crate::uploads::Refused;
    let error = |message: &str| Ok(Err(message.to_string()));
    let failed = |why: &str| Err(Unkept::Failed(why.into()));
    assert_eq!(refusal::<u64>(Refused::Message("m".into())), error("m"));
    assert_eq!(
        refusal::<u64>(Refused::Error("code", "text", 400)),
        error("text")
    );
    assert_eq!(refusal::<u64>(Refused::Unported), failed(UNSERVED));
    assert_eq!(refusal::<u64>(Refused::Failed("f".into())), failed("f"));
    assert_eq!(refusal::<u64>(Refused::Invalid("i".into())), failed("i"));
}

/// A kept upload answers its ID with or without metadata, and a refusal as
/// PHP words it.
#[test]
fn a_kept_upload_answers_its_id_or_the_refusal() {
    use crate::uploads::Refused;
    assert_eq!(kept_answer(Ok((7, None))), Ok(Ok(7)));
    assert_eq!(kept_answer(Ok((8, Some(Refused::Unported)))), Ok(Ok(8)));
    assert_eq!(
        kept_answer(Err(Refused::Message("no".into()))),
        Ok(Err("no".into()))
    );
}

/// A file of `$_FILES` is found by its `tmp_name`, whatever else is there.
#[test]
fn a_file_is_found_by_its_tmp_name() {
    let files =
        b"f[name]=a.txt&f[type]=text%2Fplain&f[tmp_name]=t1&g[name]=b&g[tmp_name]=t2&n[x]=1&k=1";
    let files = hyscribe_phpser::parse_str(files);
    let found = |tmp| sent_entry(&files, tmp);
    assert_eq!(
        found("t1"),
        Some((b"a.txt".to_vec(), b"text/plain".to_vec()))
    );
    assert_eq!(found("t2"), Some((b"b".to_vec(), Vec::new())));
    assert_eq!(found("t3"), None);
    assert_eq!(sent_entry(&Value::Null, "t1"), None);
    // `h[]` and `i[a][b]`, each part an array of its own, and one whose
    // `name` has another shape.
    let nested = b"h[name][]=c&h[name][]=d&h[type][]=x&h[type][]=y&h[tmp_name][]=t4&h[tmp_name][]=t5&i[name][a][b]=e&i[type][a][b]=z&i[tmp_name][a][b]=t6&j[name]=f&j[tmp_name][a]=t7";
    let files = hyscribe_phpser::parse_str(nested);
    for (tmp, name, kind) in [
        ("t4", "c", "x"),
        ("t5", "d", "y"),
        ("t6", "e", "z"),
        ("t7", "", ""),
    ] {
        let expected = Some((name.as_bytes().to_vec(), kind.as_bytes().to_vec()));
        assert_eq!(sent_entry(&files, tmp), expected, "{tmp}");
    }
}

/// Without a request's site, a file of it is kept nowhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_kept_only_in_a_request() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_, live) = scratch(Theme::new(true), None).await;
    let who = hyscribe_ext::Uploaders {
        users: true,
        visitors: true,
    };
    let ask = UploadAsk {
        tmp_name: "hyscribe-upload-1".into(),
        who,
    };
    let kept = asked(&live, move |live| {
        (
            live.handle_upload(&ask, ""),
            live.media_handle_upload(&ask, 0),
        )
    });
    let (handled, made) = kept.await;
    assert!(matches!(handled, Err(Unkept::Failed(_))), "{handled:?}");
    assert!(matches!(made, Err(Unkept::Failed(_))), "{made:?}");
}

/// A site that cannot write keeps no file: nothing is written before the
/// refusal.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_site_keeps_no_file() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let site = Arc::try_unwrap(crate::tests::oracle_site().await)
        .ok()
        .unwrap();
    let site = Arc::new(site.with_uploads(crate::Uploads::new(dir.path().into(), 1 << 20, limits)));
    let theme = Theme::new(true);
    theme.read_from(&site);
    let (_, live) = scratch(theme, None).await;
    let ask = UploadAsk {
        tmp_name: "hyscribe-upload-1".into(),
        who: hyscribe_ext::Uploaders {
            users: true,
            visitors: true,
        },
    };
    let kept = asked(&live, move |live| {
        (
            live.handle_upload(&ask, "").map(drop),
            live.media_handle_upload(&ask, 0).map(drop),
        )
    });
    let read_only = Err(Unkept::Failed(READ_ONLY.into()));
    assert_eq!(kept.await, (read_only.clone(), read_only));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// Bytes an extension holds are kept as an upload is: a sanitized name
/// numbered past a taken one, the real type against the name, no type that
/// runs, the size against the upload limit and the request's bounds; a
/// sideload of a site that cannot write or has no uploads folder is a
/// failure.
#[tokio::test(flavor = "multi_thread")]
async fn bytes_are_sideloaded_as_an_upload_is_kept() {
    use crate::uploads::{EMPTY, NO_FILE, NOT_ALLOWED, TOO_LARGE};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let site = Arc::try_unwrap(crate::tests::oracle_site().await)
        .ok()
        .unwrap();
    let site = site
        .with_uploads(crate::Uploads::new(dir.path().into(), 1 << 20, limits))
        .with_writer(writer);
    let site = Arc::new(site);
    let theme = Theme::new(true);
    theme.read_from(&site);
    let (_, live) = scratch(theme, None).await;
    let sideload = async |folder: &'static str, name: &'static str, bytes: Vec<u8>| {
        asked(&live, move |live| live.sideload(folder, name, bytes)).await
    };
    let kept = sideload("ext_uploads", "Notes 1.txt", b"hello".to_vec()).await;
    let stored = kept.unwrap().unwrap();
    assert_eq!(stored.file, "ext_uploads/Notes-1.txt");
    assert_eq!(stored.mime, "text/plain");
    assert!(
        stored.url.ends_with("/ext_uploads/Notes-1.txt"),
        "{stored:?}"
    );
    let on_disk = dir.path().join("ext_uploads/Notes-1.txt");
    assert_eq!(std::fs::read(&on_disk).unwrap(), b"hello");
    // The same name again is numbered, as an upload's is.
    let again = sideload("ext_uploads", "Notes 1.txt", b"again".to_vec()).await;
    assert_eq!(again.unwrap().unwrap().file, "ext_uploads/Notes-1-1.txt");
    // What the media library refuses is refused in PHP's words, and nothing
    // is written.
    let refused = |message: &str| Ok(Err(message.to_string()));
    let shell = sideload("ext_uploads", "shell.php", b"<?php echo 1;".to_vec()).await;
    assert_eq!(shell, refused(NOT_ALLOWED));
    let empty = sideload("ext_uploads", "empty.txt", Vec::new()).await;
    assert_eq!(empty, refused(EMPTY));
    let big = sideload("ext_uploads", "big.txt", vec![b'a'; (1 << 20) + 1]).await;
    assert_eq!(big, refused(TOO_LARGE));
    let nameless = sideload("ext_uploads", "", b"x".to_vec()).await;
    assert_eq!(nameless, refused(NO_FILE));
    let mut names: Vec<_> = std::fs::read_dir(dir.path().join("ext_uploads"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["Notes-1-1.txt", "Notes-1.txt"]);
    // A request keeps at most ten files.
    let mut denied = None;
    for n in 0..10 {
        let name: &'static str = Box::leak(format!("f{n}.txt").into_boxed_str());
        denied = sideload("ext_uploads", name, b"x".to_vec()).await.err();
    }
    let why = "a request keeps at most 10 files and 16 MiB of them";
    assert_eq!(denied, Some(Unkept::Denied(why.into())));
}

/// A request keeps exactly 16 MiB where the limit of a file is less than 8:
/// eight files of 2 MiB, and the ninth is refused and leaves nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_keeps_exactly_the_most_bytes() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    let site = Arc::try_unwrap(crate::tests::oracle_site().await)
        .ok()
        .unwrap();
    let site = site
        .with_uploads(crate::Uploads::new(dir.path().into(), 2 << 20, limits))
        .with_writer(writer);
    let site = Arc::new(site);
    let theme = Theme::new(true);
    theme.read_from(&site);
    let (_, live) = scratch(theme, None).await;
    // A PDF is recognised at any size.
    let mut whole = b"%PDF-1.4\n".to_vec();
    whole.resize(2 << 20, b'a');
    for n in 1..=9 {
        let bytes = whole.clone();
        let kept = asked(&live, move |live| {
            live.sideload("ext_uploads", "whole.pdf", bytes)
        });
        let why = "a request keeps at most 10 files and 16 MiB of them";
        match kept.await {
            Ok(kept) => assert!(n < 9 && kept.is_ok(), "{n}: {kept:?}"),
            Err(denied) => assert_eq!((n, denied), (9, Unkept::Denied(why.into()))),
        }
    }
    let files = std::fs::read_dir(dir.path().join("ext_uploads")).unwrap();
    assert_eq!(files.count(), 8);
}

/// A public file of an extension's own folder is written below the uploads
/// folder and left alone when it holds the same bytes, bounded in its files,
/// deleted where a plain file is, and the request that wrote it is not a
/// page to keep; no uploads folder or a bucket is a failure.
#[tokio::test(flavor = "multi_thread")]
async fn public_files_are_written_below_the_uploads_folder() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = Arc::new(crate::Uploads::new(dir.path().into(), 1 << 20, limits));
    let acting = Posting {
        uploads: Some(uploads),
        ..posting()
    };
    let (_, live) = scratch(Theme::new(false), Some(acting)).await;
    let folders = vec!["assets".to_string()];
    let put = |name: &'static str, bytes: &'static [u8]| {
        let folders = folders.clone();
        asked(&live, move |live| {
            live.put_public(("assets", name), bytes, &folders)
        })
    };
    let kept = |live: &Live| live.7.1.load(std::sync::atomic::Ordering::Relaxed);
    assert!(!kept(&live));
    assert_eq!(put("a.css", b"a{}").await, Ok(true));
    assert!(kept(&live));
    assert_eq!(put("a.css", b"a{}").await, Ok(false));
    assert_eq!(
        std::fs::read(dir.path().join("assets/a.css")).unwrap(),
        b"a{}"
    );
    for n in 0..hyscribe_ext::MAX_PUBLIC_FILES - 1 {
        std::fs::write(dir.path().join(format!("assets/f{n}.js")), b"x").unwrap();
    }
    let why = "the extension keeps as many public files as it may";
    assert_eq!(put("b.css", b"b{}").await, Err(Unkept::Denied(why.into())));
    let removed = asked(&live, |live| live.delete_public("assets", "a.css")).await;
    assert_eq!(removed, Ok(true));
    let again = asked(&live, |live| live.delete_public("assets", "a.css")).await;
    assert_eq!(again, Ok(false));
    // A path the folder cannot hold is a failure of the write.
    std::fs::write(dir.path().join("blocked"), b"file").unwrap();
    let blocked = asked(&live, |live| {
        live.put_public(("blocked", "a.css"), b"a", &[])
    })
    .await;
    assert!(matches!(blocked, Err(Unkept::Failed(_))), "{blocked:?}");
    // No uploads folder, and a bucket's.
    let (_, none) = scratch(Theme::new(false), Some(posting())).await;
    let nothing = "the site has no uploads folder";
    let made = asked(&none, |live| {
        live.put_public(("assets", "a.css"), b"a", &[])
    })
    .await;
    assert_eq!(made, Err(Unkept::Failed(nothing.into())));
    let removed = asked(&none, |live| live.delete_public("assets", "a.css")).await;
    assert_eq!(removed, Err(Unkept::Failed(nothing.into())));
    let bucket = Arc::new(crate::uploads::own::tests::bucketed());
    let in_bucket = Posting {
        uploads: Some(bucket),
        ..posting()
    };
    let (_, live) = scratch(Theme::new(false), Some(in_bucket)).await;
    let made = asked(&live, |live| {
        live.put_public(("assets", "a.css"), b"a", &[])
    })
    .await;
    assert!(matches!(made, Err(Unkept::Failed(_))), "{made:?}");
}

/// An administrator's `unfiltered_html` and `unfiltered_upload` let no page
/// or script of an extension's bytes in, where the site gives them.
#[tokio::test(flavor = "multi_thread")]
async fn a_sideload_never_takes_the_users_unfiltered_uploads() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    let constants = hyscribe_config::Constants {
        disallow_unfiltered_html: false,
        allow_unfiltered_uploads: true,
        ..hyscribe_config::Constants::default()
    };
    let site = Arc::try_unwrap(crate::tests::oracle_site().await)
        .ok()
        .unwrap();
    let site = site
        .with_constants(constants)
        .with_uploads(crate::Uploads::new(dir.path().into(), 1 << 20, limits))
        .with_writer(writer);
    // The theme holds the site weakly.
    let site = Arc::new(site);
    let theme = Theme::new(true);
    theme.read_from(&site);
    let acting = Posting {
        constants,
        ..posting()
    };
    let (_, live) = scratch(theme, Some(acting)).await;
    let may = asked(&live, |live| live.user_can("unfiltered_html", &[])).await;
    assert!(may);
    for (name, bytes) in [
        ("tool.js", &b"#!/usr/bin/env node\nalert(1);\n"[..]),
        ("page.html", b"<!DOCTYPE html><html><body>x</body></html>"),
        ("data.xyz", b"x"),
    ] {
        let kept = asked(&live, move |live| {
            live.sideload("ext_uploads", name, bytes.to_vec())
        })
        .await;
        let refused = Ok(Err(crate::uploads::NOT_ALLOWED.to_string()));
        assert_eq!(kept, refused, "{name}");
        assert!(!dir.path().join("ext_uploads").join(name).exists());
    }
}

/// A site that cannot write or has no uploads folder sideloads nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_sideload_needs_a_site_that_writes_to_an_uploads_folder() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let site = crate::tests::oracle_site().await;
    let theme = Theme::new(true);
    theme.read_from(&site);
    let (_, live) = scratch(theme, None).await;
    let none = "the site has no uploads folder";
    let made = asked(&live, |live| live.sideload("logs", "a.txt", b"a".to_vec())).await;
    assert_eq!(made, Err(Unkept::Failed(none.into())));
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let site = Arc::try_unwrap(crate::tests::oracle_site().await)
        .ok()
        .unwrap();
    let site = Arc::new(site.with_uploads(crate::Uploads::new(dir.path().into(), 1 << 20, limits)));
    let theme = Theme::new(true);
    theme.read_from(&site);
    let (_, live) = scratch(theme, None).await;
    let made = asked(&live, |live| live.sideload("logs", "a.txt", b"a".to_vec())).await;
    assert_eq!(made, Err(Unkept::Failed(READ_ONLY.into())));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// A site with no uploads folder keeps no file of a request.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_without_uploads_keeps_no_file() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let site = crate::tests::oracle_site().await;
    let theme = Theme::new(true);
    theme.read_from(&site);
    let (_, live) = scratch(theme, None).await;
    let ask = UploadAsk {
        tmp_name: "hyscribe-upload-1".into(),
        who: hyscribe_ext::Uploaders {
            users: true,
            visitors: true,
        },
    };
    let kept = asked(&live, move |live| live.media_handle_upload(&ask, 0)).await;
    let none = "the site has no uploads folder";
    assert_eq!(kept, Err(Unkept::Failed(none.into())));
}

/// A post that cannot be read fails the upload filed under it, before any
/// file is written.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_parent_fails_the_upload() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let mut site = Arc::try_unwrap(crate::tests::oracle_site().await)
        .ok()
        .unwrap();
    let mut config = fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    site.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let writer = Writer::open(&saves(), Mode::Primary).await;
    let site = site
        .with_uploads(crate::Uploads::new(dir.path().into(), 1 << 20, limits))
        .with_writer(writer.unwrap());
    let site = Arc::new(site);
    let theme = Theme::new(true);
    theme.read_from(&site);
    let (_, live) = scratch(theme, None).await;
    let files = hyscribe_phpser::parse_str(b"f[name]=a.txt&f[type]=text%2Fplain&f[tmp_name]=t1");
    let held = hyscribe_ext::Superglobals {
        files,
        ..Default::default()
    };
    live.7
        .set((held, vec![("t1".to_string(), Bytes::from_static(b"x"))]));
    let ask = UploadAsk {
        tmp_name: "t1".into(),
        who: hyscribe_ext::Uploaders {
            users: false,
            visitors: true,
        },
    };
    let nothing = UploadAsk {
        tmp_name: "t2".into(),
        ..ask.clone()
    };
    let made = asked(&live, move |live| live.media_handle_upload(&nothing, 1)).await;
    assert_eq!(made, Ok(Err(NOT_UPLOADED.into())));
    let made = asked(&live, move |live| live.media_handle_upload(&ask, 1)).await;
    assert!(matches!(made, Err(Unkept::Failed(_))), "{made:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// The attachment of `media_handle_upload` is written on connections of its
/// own, so it is refused inside a transaction an extension holds open.
#[tokio::test(flavor = "multi_thread")]
async fn a_media_upload_is_refused_inside_a_transaction() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_, live) = scratch(Theme::new(true), None).await;
    let ask = UploadAsk {
        tmp_name: "hyscribe-upload-1".into(),
        who: hyscribe_ext::Uploaders {
            users: true,
            visitors: true,
        },
    };
    let begun = asked(&live, |live| live.begin("hyscribe-test"))
        .await
        .unwrap();
    let refused = asked(&live, {
        let ask = ask.clone();
        move |live| live.media_handle_upload(&ask, 0)
    });
    assert_eq!(refused.await, Err(Unkept::Failed(IN_TRANSACTION.into())));
    asked(&live, move |live| live.commit(begun)).await.unwrap();
    let after = asked(&live, move |live| live.media_handle_upload(&ask, 0)).await;
    assert_ne!(after, Err(Unkept::Failed(IN_TRANSACTION.into())));
}

/// A request header sent twice is listed once, its values joined as PHP's
/// server interface joins them.
#[test]
fn a_header_sent_twice_is_listed_once() {
    let mut headers = HeaderMap::new();
    for (name, value) in [("nonce", "a"), ("cart-token", "t"), ("nonce", "b")] {
        headers.append(name, HeaderValue::from_static(value));
    }
    let mut sent = sent_headers(&headers);
    sent.sort();
    let nonce = ("nonce".to_string(), b"a, b".to_vec());
    assert_eq!(sent, [("cart-token".to_string(), b"t".to_vec()), nonce]);
}

/// A term write's `$args` reach `wp_insert_term()` and `wp_update_term()`
/// as the extension gave them: the texts and `parent`, and nothing else.
#[test]
fn term_arguments_are_read_as_given() {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let given = Value::Array(vec![
        (key("name"), text("T-shirts")),
        (key("slug"), text("t-shirts")),
        (key("description"), text("Tops")),
        (key("parent"), Value::Int(3)),
        (key("alias_of"), text("ignored")),
    ]);
    let args = term_args(&given);
    assert_eq!(args.name, Some(&b"T-shirts"[..]));
    assert_eq!(args.slug, Some(&b"t-shirts"[..]));
    assert_eq!(args.description, Some(&b"Tops"[..]));
    assert_eq!(args.parent, Some(3));
    assert_eq!(args.alias_of, None);
    let empty = Value::Array(Vec::new());
    let none = term_args(&empty);
    assert_eq!(
        (none.name, none.slug, none.description, none.parent),
        (None, None, None, None)
    );
}

/// A row changed without another stamp makes a second run of init visible,
/// and the writes counted for the extension move in the two actions alone.
#[tokio::test(flavor = "multi_thread")]
async fn an_outside_write_reloads_init_once_across_actions_and_views() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (seen, moved) = init_loads_of_a_pass().await;
    assert_eq!(seen, [false, true, true, true, false, false, true]);
    assert_eq!(moved, [0, 0, 0, 1, 0, 0, 1]);
}

/// What each step of the scenario saw: whether init loaded the stored type.
async fn init_loads_of_a_pass() -> ([bool; 7], Vec<u64>) {
    use crate::tests::private_views::execute;

    let config = content_reads(include_str!("../../../../reference/plugins/init.sql")).await;
    execute(&config, "DELETE FROM wp_ext_log").await;
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let writer = Arc::new(writer);
    let mut write = writer.begin().await.unwrap();
    update_option(&mut write, "ext_init", &text("rows"), None)
        .await
        .unwrap();
    write.commit().await.unwrap();

    let dir = tempfile::tempdir().unwrap();
    install_wide(dir.path());
    let runtime = hyscribe_ext::Runtime::new(dir.path(), dir.path());
    let stamp = dir.path().join("object-cache.stamp");
    let db = reader().await;
    db.configure_cache(Some(hyscribe_db::cache::Settings {
        on: false,
        bytes: 1 << 20,
        ttl: std::time::Duration::from_secs(60),
        stamp: Some(stamp.clone()),
        clock: std::time::Instant::now,
        wall: std::time::SystemTime::now,
        track_commits: false,
    }));
    let make = |live| {
        let (request, reports) = runtime.request(&[FILE.into()], None, live);
        assert!(reports.is_empty(), "{reports:?}");
        request.unwrap()
    };
    let stored = |request: &Request| {
        request
            .post_types()
            .iter()
            .any(|(name, _)| name == "ext_stored")
    };
    let page = async || {
        let live = reading(Viewer::default(), None, Some(writer.clone())).await;
        tokio::task::block_in_place(|| stored(&make(Arc::new(live))))
    };
    let action = async || {
        let mut write = writer.begin().await.unwrap();
        let acted = Acted::new(&mut write, |live| Ok::<_, ()>(make(live)), posting());
        stored(&acted.await.unwrap().request)
    };
    // Another process replaces the stamp file, as a commit of its own does.
    let outside = || {
        let replaced = dir.path().join("replacing");
        std::fs::write(&replaced, "").unwrap();
        std::fs::rename(&replaced, &stamp).unwrap();
    };
    let row = "INSERT INTO wp_ext_log (created, message) VALUES ('2026-12-01 10:00:00', 'row')";
    let mut moved = Vec::new();
    let written = db.written();
    let writes = || written.of("hyscribe-test");
    let mut step = writes();
    let mut note = || {
        let now = writes();
        moved.push(now - step);
        step = now;
    };
    let first = page().await;
    note();
    execute(&config, row).await;
    outside();
    let second = page().await;
    note();
    execute(&config, "DELETE FROM wp_ext_log").await;
    let third = page().await;
    note();
    let fourth = action().await;
    note();
    // The action's end counts as a write, so the next view loads again.
    let fifth = page().await;
    note();
    execute(&config, row).await;
    let sixth = page().await;
    note();
    outside();
    let seventh = action().await;
    note();
    db.configure_cache(None);
    ([first, second, third, fourth, fifth, sixth, seventh], moved)
}

#[tokio::test(flavor = "multi_thread")]
async fn checking_init_reads_leaves_expired_transients_for_the_php_getter() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, live) = scratch(Theme::new(false), None).await;
    let reader = Arc::new(reading(Viewer::default(), None, None).await);
    let mut write = writer.begin().await.unwrap();
    let value = Value::Array(vec![(Key::Int(0), text("value"))]);
    set_transient(&mut write, "loaded", &value, 0)
        .await
        .unwrap();
    add_option(
        &mut write,
        "_transient_timeout_loaded",
        &Value::Int(1),
        None,
    )
    .await
    .unwrap();
    set_site_transient(&mut write, "update_plugins", &value, -60)
        .await
        .unwrap();
    for (name, ttl) in [("gone", -60), ("fresh", 3600)] {
        set_transient(&mut write, name, &value, ttl).await.unwrap();
        set_site_transient(&mut write, name, &value, ttl)
            .await
            .unwrap();
    }
    write.commit().await.unwrap();
    let check = move |site: &dyn hyscribe_ext::Site| {
        let present = Ok(Some(value.clone()));
        assert_eq!(site.peek_transient("loaded", false), present);
        assert_eq!(site.peek_transient("update_plugins", true), present);
        for shared in [false, true] {
            assert_eq!(site.peek_transient("missing", shared), Ok(None));
            assert_eq!(site.peek_transient("fresh", shared), present);
            assert_eq!(site.peek_transient("gone", shared), Ok(None));
        }
    };
    let page = check.clone();
    asked(&reader, move |site| page(site)).await;
    let mut write = writer.begin().await.unwrap();
    let made = Acted::new(
        &mut write,
        |site| {
            check(site.as_ref());
            Err(())
        },
        posting(),
    );
    assert!(made.await.is_err());
    for name in ["_transient_gone", "_site_transient_gone"] {
        assert!(write.option_value(name).await.unwrap().is_some());
    }
    write.commit().await.unwrap();
    for shared in [false, true] {
        let get = asked(&live, move |site| site.get_transient("gone", shared));
        assert_eq!(get.await, Ok(None));
    }
    let mut write = writer.begin().await.unwrap();
    for name in [
        "_transient_gone",
        "_transient_timeout_gone",
        "_site_transient_gone",
        "_site_transient_timeout_gone",
    ] {
        assert_eq!(write.option_value(name).await.unwrap(), None);
    }
}

/// The media modal is enqueued on an hs-admin screen only.
#[test]
fn a_page_of_the_site_enqueues_no_media_modal() {
    let refused = Theme::new(false).enqueue_media(None).unwrap_err();
    assert_eq!(
        refused,
        "the media modal is enqueued on an hs-admin screen only"
    );
    assert_eq!(Theme::new(true).enqueue_media(None), Ok(()));
}

/// The comment types an active plugin's manifest keeps private reach the
/// database layer on a request's reload, the comment answers leave them
/// out, and they are free again once the plugin is not active.
#[tokio::test(flavor = "multi_thread")]
async fn the_active_plugins_private_comment_types_are_left_out_of_comment_answers() {
    use crate::tests::private_views::{execute, site};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = saves();
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let note = "INSERT INTO wp_comments (comment_post_ID, comment_author, comment_author_email, \
                comment_author_url, comment_author_IP, comment_date, comment_date_gmt, \
                comment_content, comment_karma, comment_approved, comment_agent, comment_type, \
                comment_parent, user_id) VALUES (1, 'Shop', 's@example.test', '', '', \
                '2026-10-28 08:08:15', '2026-10-28 08:08:15', 'private', 0, '1', '', \
                'ext_private', 0, 0)";
    execute(&config, note).await;
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path().join("plugins");
    install(&plugins);
    let plain = Arc::into_inner(site(&config, dir.path(), "").await).unwrap();
    plain.db.set_private_comment_types(&[]);
    let extended = plain.with_extensions(&plugins, &plugins);
    let shown = async |site: &Site| site.db.comments(1).await.unwrap().len();
    assert_eq!(shown(&extended).await, 2);
    // Not active yet: nothing kept private.
    let extended = extended.reloaded().await.unwrap();
    assert!(extended.db.private_comment_types().is_empty());
    let active = "UPDATE wp_options SET option_value = \
                  'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
                  WHERE option_name = 'active_plugins'";
    execute(&config, active).await;
    hyscribe_db::cache::flush(&config);
    let extended = extended.reloaded().await.unwrap();
    assert_eq!(extended.db.private_comment_types(), ["ext_private"]);
    assert_eq!(shown(&extended).await, 1);
    // A reload with the same types sets nothing new.
    let extended = extended.reloaded().await.unwrap();
    assert_eq!(extended.db.private_comment_types(), ["ext_private"]);
    let inactive =
        "UPDATE wp_options SET option_value = 'a:0:{}' WHERE option_name = 'active_plugins'";
    execute(&config, inactive).await;
    hyscribe_db::cache::flush(&config);
    let extended = extended.reloaded().await.unwrap();
    assert!(extended.db.private_comment_types().is_empty());
    assert_eq!(shown(&extended).await, 2);
}

/// `roles::editable()` crosses from the test extension only for a logged in
/// user who holds `edit_users`, `promote_users` or `manage_options` (never a
/// visitor, editor, author, contributor, subscriber or cron), returning the
/// site's roles in stored order with `before_last_bar()` display names and no
/// capabilities.
#[tokio::test(flavor = "multi_thread")]
async fn editable_roles_follow_the_site_and_acting_user() {
    use hyscribe_write::cron::Extensions;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let users = include_str!("../../../../reference/rest/users.sql");
    let extra = concat!(
        "INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, ",
        "user_registered, user_activation_key, user_status, display_name) VALUES ",
        "(705, 'u705', 'x', 'u705', 'u705@example.test', '', '2026-11-01 00:00:00', '', 0, 'u705'),",
        "(706, 'u706', 'x', 'u706', 'u706@example.test', '', '2026-11-01 00:00:00', '', 0, 'u706'),",
        "(707, 'u707', 'x', 'u707', 'u707@example.test', '', '2026-11-01 00:00:00', '', 0, 'u707');\n",
        "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES ",
        "(705, 'wp_capabilities', 'a:1:{s:13:\"ext_only_edit\";b:1;}'),",
        "(706, 'wp_capabilities', 'a:1:{s:16:\"ext_only_promote\";b:1;}'),",
        "(707, 'wp_capabilities', 'a:1:{s:16:\"ext_only_options\";b:1;}');"
    );
    theme::tests::content_db(&format!("{users}\n{extra}")).await;
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    let writer = Arc::new(writer.unwrap());
    {
        let mut write = writer.begin().await.unwrap();
        for (slug, name, cap) in [
            ("ext_shop", "Shop | Manager|User role", "read"),
            ("ext_only_edit", "User Editor", "edit_users"),
            ("ext_only_promote", "Promoter", "promote_users"),
            ("ext_only_options", "Options Manager", "manage_options"),
        ] {
            let caps = [(cap.to_string(), true)];
            add_role(&mut write, slug, name, &caps).await.unwrap();
        }
        let active = listed(&[text(FILE)]);
        update_option(&mut write, "active_plugins", &active, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
    }
    hyscribe_db::cache::flush(&saves());
    let site = crate::tests::classic::site_on(&saves(), "").await;
    let dir = tempfile::tempdir().unwrap();
    install(dir.path());
    let runtime = Arc::new(hyscribe_ext::Runtime::new(dir.path(), dir.path()));
    let theme = Arc::new(Theme::new(true));
    theme.read_from(&site);
    let viewer = Arc::new(Viewer::default());
    let live: Arc<dyn hyscribe_ext::Site> = Arc::new(Live(
        Through::Own(
            Some(writer.clone()),
            site.db.clone(),
            None,
            Handle::current(),
        ),
        None,
        theme,
        Arc::default(),
        viewer.clone(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    ));
    let denied = concat!(
        r#"Err(SdkError::Denied("#,
        r#""editable roles need edit_users, promote_users or manage_options"))"#
    );
    let expected = concat!(
        r#"Ok([("administrator", "Administrator"), ("editor", "Editor"), ("author", "Author"), "#,
        r#"("contributor", "Contributor"), ("subscriber", "Subscriber"), ("ext_shop", "Shop | Manager"), "#,
        r#"("ext_only_edit", "User Editor"), ("ext_only_promote", "Promoter"), ("ext_only_options", "Options Manager")])"#
    );
    let checked = tokio::task::spawn_blocking({
        let runtime = runtime.clone();
        move || {
            let active = [FILE.to_string()];
            let (request, reports) = runtime.request(&active, None, live);
            assert!(reports.is_empty(), "{reports:?}");
            let request = request.unwrap();
            let ask = || match request.filter("ext_roles", text("editable"), &[]) {
                Value::String(bytes) => String::from_utf8(bytes).unwrap(),
                other => format!("{other:?}"),
            };
            let mut answers = vec![(0u64, ask())];
            for user in [701, 702, 703, 704, 1, 705, 706, 707, 0] {
                viewer.log_in(user, false);
                answers.push((user, ask()));
            }
            answers
        }
    })
    .await
    .unwrap();
    for (user, answer) in checked {
        let want = if matches!(user, 1 | 705 | 706 | 707) {
            expected
        } else {
            denied
        };
        assert_eq!(answer, want, "user {user}");
    }
    // In cron, no user is acting, so the call is denied.
    let mut write = writer.begin().await.unwrap();
    update_option(&mut write, "ext_hooks", &text("editable-roles"), None)
        .await
        .unwrap();
    let given = (hyscribe_config::Constants::default(), None, None);
    let cron = cron_extensions(&mut write, runtime, given).await.unwrap();
    cron.fire(&mut write, "ext_event", Vec::new())
        .await
        .unwrap();
    let ran = write.option_value("ext_ran").await.unwrap();
    write.commit().await.unwrap();
    assert_eq!(ran.as_deref(), Some(denied.as_bytes()));
}

/// A login screen's fields without the secrets, by any name, wherever they
/// stand, and anything that is not a list left as it is.
#[test]
fn the_secrets_of_the_login_screens_are_left_out() {
    let text = |name: &str| Key::String(name.as_bytes().to_vec());
    let fields = Value::Array(vec![
        (text("ext_check"), Value::String(b"ok".to_vec())),
        (text("pwd"), Value::String(b"secret".to_vec())),
        (text("log"), Value::String(b"admin".to_vec())),
        (text("rp_key"), Value::String(b"k".to_vec())),
        (text("post_password"), Value::String(b"p".to_vec())),
        (text("confirm_key"), Value::String(b"c".to_vec())),
        (Key::Int(3), Value::String(b"kept".to_vec())),
    ]);
    let Value::Array(left) = without(fields, &SECRET_FIELDS) else {
        panic!("a list");
    };
    let names: Vec<&Key> = left.iter().map(|(key, _)| key).collect();
    assert_eq!(names, [&text("ext_check"), &Key::Int(3)]);
    assert_eq!(without(Value::Null, &SECRET_FIELDS), Value::Null);
    for name in SECRET_FIELDS {
        let one = Value::Array(vec![(Key::String(name.to_vec()), Value::Int(1))]);
        assert_eq!(without(one, &SECRET_FIELDS), Value::Array(Vec::new()));
    }
}

/// A post to copy is asked of the database for the person of a page alone:
/// over tables that do not exist, a visitor, an ID that is none and an action
/// are answered before any read.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_is_read_for_the_person_of_a_page_alone() {
    let site = crate::tests::missing_tables(Default::default()).await;
    let person = || {
        let viewer = Viewer::default();
        viewer.log_in(1, true);
        viewer
    };
    let visitor = reading(Viewer::default(), None, None).await;
    let signed_in = reading(person(), None, None).await;
    let acting = reading(person(), Some(posting()), None).await;
    for live in [&visitor, &signed_in, &acting] {
        live.2.read_from(&site);
    }
    let asked = tokio::task::spawn_blocking(move || {
        for (live, id) in [(&visitor, 1), (&signed_in, 0), (&acting, 1)] {
            let got = context_get(live, "get_post", &[Value::Int(id)]);
            assert_eq!(got, Ok(Value::Null), "{id}");
        }
        assert!(context_get(&signed_in, "get_post", &[Value::Int(1)]).is_err());
    });
    asked.await.unwrap();
}

/// `get_the_excerpt()` in a REST route: a published post for anyone, the
/// draft page of the install for who may read it alone, and no post of a
/// type the extension may not read, nor one that is not there.
#[tokio::test(flavor = "multi_thread")]
async fn a_route_reads_the_excerpt_of_posts_the_person_may_read() {
    let site = crate::tests::classic::site_on(&fixture_database(), "").await;
    let person = |user: u64| {
        let viewer = Viewer::default();
        viewer.set(user, Arc::new(|_: &str, _: &[Value]| false));
        viewer
    };
    // Nobody, a user the site does not have and the administrator.
    let visitor = reading(person(0), None, None).await;
    let stranger = reading(person(999_999), None, None).await;
    let admin = reading(person(1), None, None).await;
    for live in [&visitor, &stranger, &admin] {
        live.2.read_from(&site);
    }
    let asked = tokio::task::spawn_blocking(move || {
        let excerpt = |live: &Live, id: i64, may: bool| {
            let name = "get_the_excerpt".to_string();
            let call = hyscribe_ext::ContextCall::Get(name, vec![Value::Int(id)]);
            live.context(&call, &|_| may)
        };
        for live in [&visitor, &stranger, &admin] {
            let Ok(Value::String(text)) = excerpt(live, 1, true) else {
                panic!("a published post has an excerpt");
            };
            let text = String::from_utf8(text).unwrap();
            assert!(text.contains("Welcome to WordPress"), "{text}");
            assert_eq!(excerpt(live, 1, false), Err(UNSERVED.into()));
            assert_eq!(excerpt(live, 999_999, true), Err(UNSERVED.into()));
            assert_eq!(excerpt(live, 0, true), Err(UNSERVED.into()));
        }
        // The privacy policy page is a draft.
        assert_eq!(excerpt(&visitor, 3, true), Err(UNSERVED.into()));
        assert_eq!(excerpt(&stranger, 3, true), Err(UNSERVED.into()));
        assert!(excerpt(&admin, 3, true).is_ok());
        let text = context_get(&admin, "get_the_excerpt", &[text("1")]);
        assert_eq!(text, Err(UNSERVED.into()));
    });
    asked.await.unwrap();
}

/// A read that fails is an error of the call, not a post that is not there.
#[tokio::test(flavor = "multi_thread")]
async fn a_route_s_excerpt_read_that_fails_is_an_error() {
    let broken = crate::tests::missing_tables(Default::default()).await;
    let viewer = Viewer::default();
    viewer.set(1, Arc::new(|_: &str, _: &[Value]| false));
    let admin = reading(viewer, None, None).await;
    admin.2.read_from(&broken);
    let asked = tokio::task::spawn_blocking(move || {
        let name = "get_the_excerpt".to_string();
        let call = hyscribe_ext::ContextCall::Get(name, vec![Value::Int(1)]);
        let got = admin.context(&call, &|_| true);
        assert!(got.is_err_and(|err| err != UNSERVED), "a failed read");
    });
    asked.await.unwrap();
}

/// Only a REST route reads an excerpt this way: with no REST user, as on a
/// screen or a front end page that is not being rendered, it is not served
/// even for a published post.
#[tokio::test(flavor = "multi_thread")]
async fn an_excerpt_is_not_read_outside_a_route() {
    let site = crate::tests::classic::site_on(&fixture_database(), "").await;
    let viewer = Viewer::default();
    viewer.log_in(1, true);
    let signed_in = reading(viewer, None, None).await;
    let visitor = reading(Viewer::default(), None, None).await;
    for live in [&signed_in, &visitor] {
        live.2.read_from(&site);
    }
    let asked = tokio::task::spawn_blocking(move || {
        for live in [&signed_in, &visitor] {
            let name = "get_the_excerpt".to_string();
            let call = hyscribe_ext::ContextCall::Get(name, vec![Value::Int(1)]);
            assert!(live.context(&call, &|_| true).is_err());
        }
    });
    asked.await.unwrap();
}

/// A post with a password answers `get_the_excerpt()` in a route as
/// WordPress does without the cookie, to everyone, the administrator too.
#[tokio::test(flavor = "multi_thread")]
async fn a_route_reads_a_protected_post_s_excerpt_as_php_does() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = reads_content().await;
    let lock = "UPDATE wp_posts SET post_password = 'secret' WHERE ID = 831";
    crate::tests::private_views::execute(&db, lock).await;
    let site = crate::tests::classic::site_on(&db, "").await;
    let person = |user: u64| {
        let viewer = Viewer::default();
        viewer.set(user, Arc::new(|_: &str, _: &[Value]| false));
        viewer
    };
    let visitor = reading(person(0), None, None).await;
    let admin = reading(person(1), None, None).await;
    for live in [&visitor, &admin] {
        live.2.read_from(&site);
    }
    let asked = tokio::task::spawn_blocking(move || {
        let name = "get_the_excerpt".to_string();
        for live in [&visitor, &admin] {
            let call = hyscribe_ext::ContextCall::Get(name.clone(), vec![Value::Int(831)]);
            let got = live.context(&call, &|_| true);
            let said = b"There is no excerpt because this is a protected post.";
            assert_eq!(got, Ok(Value::String(said.to_vec())));
        }
    });
    asked.await.unwrap();
}

/// A page an extension inserts is one whatever its fields leave out.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_inserted_as_a_page() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_, live) = scratch(Theme::new(false), Some(posting())).await;
    let inserted = asked(&live, |live| {
        let fields = hyscribe_phpser::json_decode(br#"{"post_title":"Shop"}"#).unwrap();
        let id = live.insert_post(&fields, &NewPost::Page).unwrap();
        live.post(id).unwrap().unwrap()
    });
    assert_eq!(inserted.await.post_type, "page");
}

/// A query's time begins at its own statements: one that waited longer than
/// that for its turn, or for the site's options, is still answered.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_s_time_leaves_out_the_wait_for_its_turn() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    hyscribe_testkit::writes::load_default_install(&saves())
        .await
        .unwrap();
    let writer = Writer::open(&saves(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let (sender, mut jobs) = mpsc::channel(1);
    let live = Live(
        Through::Action(sender, Arc::default()),
        None,
        Arc::default(),
        Arc::default(),
        Arc::default(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    );
    let asked = hyscribe_phpser::json_decode(br#"{"posts_per_page":1}"#).unwrap();
    let answer = tokio::task::spawn_blocking(move || live.query(&asked, &[], QUERY_TIME));
    let mut write = writer.begin().await.unwrap();
    while let Some(Sent::Job(job)) = jobs.recv().await {
        tokio::time::sleep(QUERY_TIME * 2).await;
        job(&mut write).await;
    }
    let found = answer.await.unwrap().unwrap();
    assert_eq!((found.posts.len(), found.total), (1, 1));
}

/// A script of another site goes to the page's own queue, refused where its
/// host is not approved.
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_script_is_registered_through_the_request() {
    let live = Arc::new(reading(Viewer::default(), None, None).await);
    let script = Asset {
        kind: AssetKind::Script,
        handle: "far".into(),
        src: "https://cdn.example.com/a.js".into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    let registered = asked(&live, move |live| {
        let register = |front| live.register_remote_asset("plug", &script, front, false);
        (register(false), register(true))
    });
    let refused = "its host is not approved for this kind of page".to_string();
    assert_eq!(registered.await, (Err(refused), Ok(())));
}

/// A post of a type the writes do not take is not made, whoever registered
/// the type.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_of_another_type_the_writes_do_not_take_is_not_made() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_writer, live) = scratch(Theme::new(false), Some(posting())).await;
    let registered = OwnType {
        name: "ext_item".into(),
        args: hyscribe_phpser::json_decode(br#"{"query_var":"x"}"#).unwrap(),
        taxonomies: Vec::new(),
        statuses: Vec::new(),
    };
    for (registered, wanted) in [
        (Some(registered), "query_var"),
        (None, "a type other than post and page"),
    ] {
        let other = SavedPost {
            post_type: "ext_item".into(),
            registered,
            publish: true,
            category: None,
            tags: None,
            terms: Vec::new(),
        };
        let made = asked(&live, move |live| {
            let title = hyscribe_phpser::json_decode(br#"{"post_title":"Made"}"#).unwrap();
            live.insert_post(&title, &NewPost::Other(other))
        });
        let why = made.await.unwrap_err();
        assert!(why.contains(wanted), "{why}");
    }
}

/// A comment's status is not changed without a site to change it on, nor
/// where the comment or what its user may do cannot be read.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_s_status_fails_with_its_reads() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let nowhere = Arc::new(reading(Viewer::default(), None, None).await);
    let changed = asked(&nowhere, |live| live.set_comment_status(1, "spam")).await;
    assert_eq!(changed, Err(Unkept::Failed(UNSERVED.into())));
    let (_writer, live) = scratch(Theme::new(false), Some(posting())).await;
    for table in ["wp_comments", "wp_usermeta"] {
        let renamed = async |from: String, to: String| {
            let sql = format!("RENAME TABLE {from} TO {to}");
            hyscribe_testkit::writes::run_sql(&saves(), sql).await
        };
        let away = format!("{table}_away");
        renamed(table.into(), away.clone()).await.unwrap();
        let changed = asked(&live, |live| live.set_comment_status(1, "spam")).await;
        renamed(away, table.into()).await.unwrap();
        let Err(Unkept::Failed(why)) = changed else {
            panic!("{table}: {changed:?}");
        };
        assert!(why.contains(table), "{why}");
    }
    let changed = asked(&live, |live| live.set_comment_status(1, "spam")).await;
    assert_eq!(changed, Ok(true));
}

/// A change of a comment that fails at any of its statements is an error and
/// leaves the comment as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_is_changed_whole() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, mut live) = scratch(Theme::new(false), Some(posting())).await;
    let data = r#"{"comment_post_ID":1,"comment_type":"review","comment_content":"x"}"#;
    let data = hyscribe_phpser::json_decode(data.as_bytes()).unwrap();
    let made = asked(&live, move |live| live.insert_comment(&data, false)).await;
    let id = made.unwrap().unwrap();
    let kinds = || BTreeSet::from(["review".to_string()]);
    let mark = |mark| move || CommentChange::Mark(mark, kinds(), kinds());
    let delete = move || CommentChange::Delete(true, kinds());
    type Change = Box<dyn Fn() -> CommentChange + Send + Sync>;
    let changes: [(Change, Option<&str>); 6] = [
        (Box::new(|| CommentChange::Status("hold".into())), Some("0")),
        (Box::new(mark(Mark::Spam)), Some("spam")),
        (Box::new(mark(Mark::Unspam)), Some("0")),
        (Box::new(mark(Mark::Trash)), Some("trash")),
        (Box::new(mark(Mark::Untrash)), Some("0")),
        (Box::new(delete), None),
    ];
    for (at, (change, left)) in changes.into_iter().enumerate() {
        let change = Arc::new(change);
        let call = move |live: &Live| live.change_comment(id, change());
        let status = async |write: &mut Write<'_>| {
            let comment = write.comment(id).await.unwrap();
            comment.map(|comment| comment.approved)
        };
        let (failed, changed, now) = failing(&writer, &mut live, call, &status).await;
        assert_eq!(changed, Some(true), "{at}");
        assert_eq!(now.as_deref(), left, "{at}");
        assert!(failed.len() > 3, "{at}: {failed:?}");
        let all = failed.iter().all(|err| matches!(err, Unkept::Failed(_)));
        assert!(all, "{at}: {failed:?}");
    }
}

/// An approval on a site that mails fails at any of its statements, those
/// that read who is to be told included, and leaves the comment held. The
/// post's author approves it, so nobody is told.
#[tokio::test(flavor = "multi_thread")]
async fn an_approval_on_a_site_that_mails_is_made_whole() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let recorder = Arc::new(crate::mail::tests::Recorder::default());
    let off = hyscribe_config::Mail::default();
    let (mailer, _) = Mailer::new(&off, b"http://example.test", recorder);
    let acting = Posting {
        mailer: Some(Arc::new(mailer)),
        ..posting()
    };
    let (writer, mut live) = scratch(Theme::new(false), Some(acting)).await;
    let data = r#"{"comment_post_ID":1,"comment_content":"x"}"#;
    let data = hyscribe_phpser::json_decode(data.as_bytes()).unwrap();
    let made = asked(&live, move |live| live.insert_comment(&data, false)).await;
    let id = made.unwrap().unwrap();
    let held = asked(&live, move |live| live.set_comment_status(id, "hold")).await;
    assert_eq!(held, Ok(true));
    let call = move |live: &Live| live.change_comment(id, CommentChange::Status("approve".into()));
    let status = async |write: &mut Write<'_>| {
        let comment = write.comment(id).await.unwrap();
        comment.map(|comment| comment.approved)
    };
    let (failed, changed, now) = failing(&writer, &mut live, call, &status).await;
    assert_eq!(changed, Some(true));
    assert_eq!(now.as_deref(), Some("1"));
    assert!(failed.len() > 3, "{failed:?}");
}

/// A public file whose folder became a link is not deleted, and the
/// extension is told so.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_public_file_behind_a_link_is_not_deleted() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (dir, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = crate::Uploads::new(dir.path().into(), 1 << 20, limits);
    let acting = Posting {
        uploads: Some(Arc::new(uploads)),
        ..posting()
    };
    let (_, live) = scratch(Theme::new(false), Some(acting)).await;
    let theirs = outside.path().join("a.css");
    std::fs::write(&theirs, b"theirs").unwrap();
    let (moved, to) = (dir.path().join("moved"), outside.path().to_path_buf());
    let deleted = asked(&live, move |live| {
        let put = live.put_public(("assets", "a.css"), b"a", &["assets".to_string()]);
        assert_eq!(put, Ok(true));
        crate::uploads::tests::on_making(Some(Box::new(move |folder| {
            std::fs::rename(folder, &moved).unwrap();
            std::os::unix::fs::symlink(&to, folder).unwrap();
        })));
        let deleted = live.delete_public("assets", "a.css");
        crate::uploads::tests::on_making(None);
        deleted
    });
    let deleted = deleted.await;
    assert!(matches!(deleted, Err(Unkept::Failed(_))), "{deleted:?}");
    assert_eq!(std::fs::read(theirs).unwrap(), b"theirs");
}

/// A post to copy that cannot be read is an error, not a missing post.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_to_copy_that_cannot_be_read_is_an_error() {
    let fixture = fixture_database();
    let site = crate::tests::classic::site_on(&fixture, "").await;
    let mut broken = Arc::try_unwrap(site).ok().unwrap();
    let mut config = fixture;
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let broken = Arc::new(broken);
    let viewer = Viewer::default();
    viewer.log_in(1, true);
    let live = Arc::new(reading(viewer, None, None).await);
    live.2.read_from(&broken);
    let copied = tokio::spawn(async move {
        let call = hyscribe_ext::ContextCall::Get("get_post".into(), vec![Value::Int(1)]);
        live.context(&call, &|_| true)
    });
    let why = copied.await.unwrap().unwrap_err();
    assert!(why.contains("missing_"), "{why}");
    drop(broken);
}

/// A transient that cannot be read is an error, not a missing one.
#[tokio::test(flavor = "multi_thread")]
async fn a_transient_that_cannot_be_read_is_an_error() {
    let missing = Database {
        prefix: hyscribe_config::Prefix::new("missing_").unwrap(),
        ..fixture_database()
    };
    let mut live = reading(Viewer::default(), None, None).await;
    let broken = hyscribe_db::Db::connect(&missing).await.unwrap();
    live.0 = Through::Own(None, broken, None, Handle::current());
    let read = asked(&Arc::new(live), |live| live.get_transient("ext", false)).await;
    let why = read.unwrap_err();
    assert!(why.contains("missing_"), "{why}");
}

/// An update of a core post there is none of is refused.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_of_no_core_post_is_refused() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_writer, live) = scratch(Theme::new(false), Some(posting())).await;
    let saved = SavedPost {
        post_type: "post".into(),
        registered: None,
        publish: true,
        category: None,
        tags: None,
        terms: Vec::new(),
    };
    let update = async |id: u64| {
        let post = format!(r#"{{"ID":{id},"post_title":"New"}}"#);
        let post = hyscribe_phpser::json_decode(post.as_bytes()).unwrap();
        let saved = saved.clone();
        asked(&live, move |live| live.update_post(&post, &saved)).await
    };
    let why = update(999_999).await.unwrap_err();
    assert!(why.contains("invalid_post"), "{why}");
    assert_eq!(update(1).await, Ok(1));
}

/// Users that cannot be listed, or whose roles cannot be read, are an
/// error, on the read session and in an action.
#[tokio::test(flavor = "multi_thread")]
async fn users_that_cannot_be_listed_are_an_error() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, _live) = scratch(Theme::new(false), None).await;
    let db = reader().await;
    let list = UserList {
        query: hyscribe_model::UserQuery::default(),
        counted: false,
        fields: hyscribe_ext::lists::UserFields::All,
        login: false,
        email: false,
        time: std::time::Duration::from_secs(5),
        meta: None,
    };
    let renamed = async |from: &str, to: &str| {
        let sql = format!("RENAME TABLE {from} TO {to}");
        let done = hyscribe_testkit::writes::run_sql(&saves(), sql).await;
        done.unwrap();
    };
    for table in ["wp_users", "wp_options"] {
        renamed(table, "wp_away").await;
        let shadow = reads::listed(Read::Shadow(&db), list.clone()).await;
        let action = match writer.begin().await {
            Ok(mut write) => Some(reads::listed(Read::Action(&mut write), list.clone()).await),
            Err(_) => None,
        };
        renamed("wp_away", table).await;
        let why = format!("{:?}", shadow.unwrap_err());
        assert!(why.contains(table), "{why}");
        // No action starts without the options table.
        assert_eq!(action.is_some(), table == "wp_users");
        if let Some(action) = action {
            let why = format!("{:?}", action.unwrap_err());
            assert!(why.contains(table), "{why}");
        }
    }
    let users = reads::listed(Read::Shadow(&db), list).await.unwrap();
    assert_eq!(users.as_array().map(<[_]>::len), Some(1));
}

/// A listed user's registration date is told with the sign in name, under
/// `[users] logins`.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_tells_registration_dates_with_the_sign_in_names() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let _loaded = scratch(Theme::new(false), None).await;
    let db = reader().await;
    for login in [true, false] {
        let list = UserList {
            query: hyscribe_model::UserQuery::default(),
            counted: false,
            fields: hyscribe_ext::lists::UserFields::All,
            login,
            email: false,
            time: std::time::Duration::from_secs(5),
            meta: None,
        };
        let users = reads::listed(Read::Shadow(&db), list).await.unwrap();
        let admin = &users.as_array().unwrap()[0].1;
        let told = ["user_registered", "user_login", "user_url", "roles"]
            .map(|name| admin.get_str(name).is_some());
        assert_eq!(told, [login, login, true, true]);
    }
}

/// What stops the deletion of an extension before its files go: a database
/// that takes no writes, a component that does not load, and a role that
/// cannot be removed. The role goes once it can.
#[tokio::test(flavor = "multi_thread")]
async fn an_uninstall_that_cannot_finish_is_an_error() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (writer, _live) = scratch(Theme::new(false), None).await;
    let dir = tempfile::tempdir().unwrap();
    let folder = install_wide(dir.path());
    let runtime = hyscribe_ext::Runtime::new(dir.path(), dir.path());
    let found = installed::find(dir.path(), FILE).unwrap();
    let constants = hyscribe_config::Constants::default();
    let ran = async || uninstall(&writer, &runtime, &found, &[], constants).await;
    let sql = async |sql: &str| {
        let done = hyscribe_testkit::writes::run_sql(&saves(), sql.into()).await;
        done.unwrap();
    };
    let role = async || {
        let mut write = writer.begin().await.unwrap();
        Read::Action(&mut write).role("ext_base").await.unwrap()
    };
    let mut write = writer.begin().await.unwrap();
    let added = hyscribe_write::roles::add_role(&mut write, "ext_base", "Base", &[]).await;
    assert!(added.unwrap());
    write.commit().await.unwrap();

    sql("ALTER TABLE wp_options RENAME COLUMN autoload TO away").await;
    let failed = ran().await;
    sql("ALTER TABLE wp_options RENAME COLUMN away TO autoload").await;
    let why = failed.unwrap_err();
    assert!(why.contains("autoload"), "{why}");
    assert!(role().await.is_some());

    let component = folder.join("extension.wasm");
    let whole = std::fs::read(&component).unwrap();
    std::fs::write(&component, b"broken").unwrap();
    let broken = hyscribe_ext::Runtime::new(dir.path(), dir.path());
    let failed = uninstall(&writer, &broken, &found, &[], constants).await;
    std::fs::write(&component, whole).unwrap();
    let why = failed.unwrap_err();
    assert!(why.starts_with("it does not load: "), "{why}");
    assert!(role().await.is_some());

    let version = "UPDATE wp_options SET option_value = option_value + 1 \
        WHERE option_name = 'db_version'";
    sql(version).await;
    let failed = ran().await;
    sql(&version.replace("+ 1", "- 1")).await;
    assert!(failed.is_err());
    assert!(role().await.is_some());

    assert_eq!(ran().await, Ok(()));
    assert_eq!(role().await, None);
}

/// An option another extension's check did not run to its end on is neither
/// changed nor added by an extension's own write.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_unchecked_option_is_not_written() {
    use hyscribe_testkit::hooks::unrun;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_, live) = scratch(Theme::new(true), None).await;
    let checks = [
        ("pre_update_option", "blogname"),
        ("pre_update_option_blogname", "blogname"),
        ("sanitize_option_blogname", "blogname"),
        ("sanitize_option_ext_new", "ext_new"),
    ];
    for (hook, name) in checks {
        let kept = asked(&live, move |live| {
            let before = live.get_option(name).unwrap();
            hyscribe_model::hooks::scoped(&unrun(&[hook], None), || {
                live.update_option(name, text("Changed"), None).unwrap();
                live.add_option("ext_new", text("Added"), None).unwrap();
            });
            live.get_option(name).unwrap() == before
        });
        assert!(kept.await, "{hook}");
        let added = asked(&live, |live| live.delete_option("ext_new").unwrap());
        assert_eq!(added.await, hook != "sanitize_option_ext_new", "{hook}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_host_wait_ends_at_the_call_deadline() {
    use std::future::{pending, ready};
    use tokio::time::{Instant, sleep};

    let out = Err(DbError::out_of_time().to_string());
    assert_eq!(wait_for(None, ready(17)).await, Ok(17));
    assert_eq!(remaining(QUERY_TIME), QUERY_TIME);
    let now = Instant::now();
    let until = (now + QUERY_TIME).into_std();
    assert_eq!(wait_for(Some(until), ready(19)).await, Ok(19));
    assert_eq!(wait_for(Some(now.into_std()), ready(23)).await, out);
    // Work finishing inside OUTER_GRACE after the deadline completes so inner
    // database watchdogs and rollbacks end on the server before anything drops.
    let grace_work = async {
        sleep(QUERY_TIME + OUTER_GRACE / 2).await;
        29
    };
    assert_eq!(wait_for(Some(until), grace_work).await, Ok(29));
    assert_eq!(Instant::now(), now + QUERY_TIME + OUTER_GRACE / 2);
    // Work that never finishes is cut at deadline + OUTER_GRACE.
    let start = Instant::now();
    let until = (start + QUERY_TIME).into_std();
    assert_eq!(wait_for(Some(until), pending::<i32>()).await, out);
    assert_eq!(Instant::now(), start + QUERY_TIME + OUTER_GRACE);
    let expired_at = Instant::now().into_std();
    assert_eq!(wait_for(Some(expired_at), pending::<i32>()).await, out);
    let real = std::time::Instant::now() + std::time::Duration::from_millis(20);
    let bounded = hyscribe_ext::within_deadline(real, || remaining(QUERY_TIME));
    assert!(bounded <= std::time::Duration::from_millis(20));
}

/// A step of a call whose time is over is not begun.
#[test]
fn a_step_after_the_deadline_fails() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let step = || runtime.block_on(during_call(async { Ok::<_, DbError>(17) }));
    assert_eq!(step().unwrap(), 17);
    let late = hyscribe_ext::within_deadline(std::time::Instant::now(), step);
    let out = DbError::out_of_time().to_string();
    assert_eq!(late.unwrap_err().to_string(), out);
}

#[tokio::test(start_paused = true)]
async fn a_commit_started_in_time_keeps_its_result() {
    use tokio::time::{Instant, sleep};

    struct MockCommit {
        delay: std::time::Duration,
        outcome: Result<(), DbError>,
        committed: Arc<AtomicBool>,
        rolled_back: Arc<AtomicBool>,
    }

    impl Committable for MockCommit {
        async fn commit(self) -> Result<(), DbError> {
            sleep(self.delay).await;
            self.committed.store(true, Ordering::Relaxed);
            self.outcome
        }

        async fn rollback(self) {
            self.rolled_back.store(true, Ordering::Relaxed);
        }
    }

    let make = |outcome: Result<(), DbError>| {
        let committed = Arc::new(AtomicBool::new(false));
        let rolled_back = Arc::new(AtomicBool::new(false));
        let tx = MockCommit {
            delay: QUERY_TIME,
            outcome,
            committed: committed.clone(),
            rolled_back: rolled_back.clone(),
        };
        (tx, committed, rolled_back)
    };

    let now = Instant::now();
    let (tx, committed, rolled_back) = make(Ok(()));
    let expired = commit(Some(now.into_std()), tx).await.unwrap_err();
    assert_eq!(expired.to_string(), DbError::out_of_time().to_string());
    assert_eq!(Instant::now(), now);
    assert!(!committed.load(Ordering::Relaxed));
    assert!(rolled_back.load(Ordering::Relaxed));

    let until = now + QUERY_TIME / 2;
    let (tx, committed, rolled_back) = make(Ok(()));
    commit(Some(until.into_std()), tx).await.unwrap();
    assert!(Instant::now() > until);
    assert!(committed.load(Ordering::Relaxed));
    assert!(!rolled_back.load(Ordering::Relaxed));

    let until = Instant::now() + QUERY_TIME / 2;
    let (tx, committed, rolled_back) = make(Err(DbError::out_of_time()));
    assert!(commit(Some(until.into_std()), tx).await.is_err());
    assert!(Instant::now() > until);
    assert!(committed.load(Ordering::Relaxed));
    assert!(!rolled_back.load(Ordering::Relaxed));
}

/// The request's user is the one the REST API let in, else the page's, once
/// either is known.
#[test]
fn a_request_s_user_is_known_once_read() {
    let viewer = Viewer::default();
    assert_eq!(viewer.known(), None);
    viewer.log_in(7, false);
    assert_eq!(viewer.known(), Some(7));
    viewer.set(3, Arc::new(|_: &str, _: &[Value]| false));
    assert_eq!(viewer.known(), Some(3));
}
