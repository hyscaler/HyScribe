// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Settings saves against the write oracle (`reference/writes/actions-options.php`)
//! and the answers `reference/admin-saves/golden.sh` recorded.

use hyscribe_db::{Connection, Writer};
use hyscribe_phpser::{Key, Value, parse_str};
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use hyscribe_write::options::{Autoload, add_metadata, add_option, update_option};

use super::super::tests::Scratch;
use super::super::tests::unread::Unread;
use super::super::tests::{ANSWERS, CASES, SITE, acted, case_row, hs, settled, writer};
use super::super::{Handler, Stop, handler};
use super::*;
use crate::mail::tests::mailed;

/// The fixture's home URL, which the write oracle's site keeps.
const HOME: &str = "http://default-install.test";

/// One test of the module at a time: their actions write the same options.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn form(pairs: &[(&str, &str)]) -> Vec<(Key, Value)> {
    let pair = |(name, value): &(&str, &str)| {
        let key = Key::String(name.as_bytes().to_vec());
        (key, Value::String(value.as_bytes().to_vec()))
    };
    pairs.iter().map(pair).collect()
}

/// A request to hs-admin's `screen` past its checks, as user 1.
fn asked<'a>(screen: &'a str, get: &'a [(Key, Value)], post: &'a [(Key, Value)]) -> Asked<'a> {
    Asked {
        home: HOME,
        form: None,
        ..super::super::tests::asked(screen, get, post)
    }
}

/// The handler of `screen` (hs-admin's path) for `asked`.
fn screen_handler(screen: &str, asked: &Asked) -> Handler {
    let name = screen.trim_start_matches("/hs-admin/");
    handler(name, &hyscribe_admin::actions::action(name, asked)).unwrap()
}

/// The handler of `asked` on `screen`, as [`acted`].
async fn saved(
    writer: &Writer,
    conn: &mut Connection,
    screen: &str,
    asked: &Asked<'_>,
) -> Result<Answer, hyscribe_write::Error> {
    acted(
        writer,
        conn,
        (screen_handler(screen, asked), &Unread::default()),
        asked,
    )
    .await
}

/// A save in `screen` of `post` (and `get`) after `setup`, checked against
/// the write oracle's `golden`, answering with a redirect to `to`.
async fn check(
    golden: &str,
    setup: impl AsyncFnOnce(&mut Write<'_>),
    screen: &str,
    get: &[(Key, Value)],
    post: &[(Key, Value)],
    to: &str,
) {
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        setup(&mut write).await;
        write.commit().await.unwrap();
        Ok::<_, String>(())
    };
    let action = async |conn: &mut Connection, ()| {
        let answer = saved(&writer, conn, screen, &asked(screen, get, post)).await;
        match answer {
            Ok(Answer::Redirect(location)) if location == to => Ok(()),
            Ok(Answer::Redirect(location)) => Err(format!("{golden} went to {location}")),
            _ => Err(format!("{golden} did not redirect")),
        }
    };
    check_writes(&fixture_database(), golden, setup, action)
        .await
        .unwrap();
}

/// A save of the options page `page`, from its screen.
fn page_form(page: &str, pairs: &[(&str, &str)]) -> Vec<(Key, Value)> {
    let referer = format!("/hs-admin/options-{page}");
    let mut post = form(&[
        ("option_page", page),
        ("action", "update"),
        ("_wp_http_referer", &referer),
    ]);
    post.extend(form(pairs));
    post
}

async fn postname(write: &mut Write<'_>) {
    let structure = Value::String(b"/%postname%/".to_vec());
    update_option(write, "permalink_structure", &structure, None)
        .await
        .unwrap();
}

async fn pending(write: &mut Write<'_>) {
    let pending = Value::Array(form(&[
        ("hash", "0123456789abcdef0123456789abcdef"),
        ("newemail", "new@example.test"),
    ]));
    add_option(write, "adminhash", &pending, Some(Autoload::Off))
        .await
        .unwrap();
    let email = Value::String(b"new@example.test".to_vec());
    add_option(write, "new_admin_email", &email, None)
        .await
        .unwrap();
}

async fn none(_: &mut Write<'_>) {}

/// Pretty permalinks on a site no longer fresh.
async fn used(write: &mut Write<'_>) {
    postname(write).await;
    let used = Value::String(b"0".to_vec());
    update_option(write, "fresh_site", &used, None)
        .await
        .unwrap();
}

async fn migrating(write: &mut Write<'_>) {
    let required = Value::Bool(true);
    let option = "https_migration_required";
    update_option(write, option, &required, None).await.unwrap();
}

/// Every Settings save of the write oracle writes PHP's rows: the options
/// sanitized, the notices kept for the screen after, a pending admin email
/// with its key, the rewrite rules of a new home or front page, and a new
/// privacy policy draft.
#[tokio::test]
async fn saves_write_php_s_rows() {
    let _one = ONE.lock().await;
    let back = |page: &str| format!("/hs-admin/options-{page}?settings-updated=true");
    let post = page_form(
        "general",
        &[
            ("blogname", "An \"Oracle\" <b>site</b> & co"),
            ("blogdescription", " Just a tagline "),
            ("siteurl", "http://default-install.test"),
            ("home", "https://default-install.test/"),
            ("new_admin_email", "Oracle@Example.test"),
            ("users_can_register", "1"),
            ("default_role", "editor"),
            ("WPLANG", ""),
            ("timezone_string", "UTC+5.5"),
            ("date_format", "\\c\\u\\s\\t\\o\\m"),
            ("date_format_custom", "j F Y"),
            ("time_format", "H:i"),
            ("time_format_custom", "g:i A"),
            ("start_of_week", "0"),
            ("site_icon", "0"),
        ],
    );
    let options = "/hs-admin/options";
    check(
        "admin-options-general",
        used,
        options,
        &[],
        &post,
        &back("general"),
    )
    .await;
    // The new admin email is asked to confirm, by its key.
    let mails = mailed();
    assert_eq!(mails.len(), 1);
    assert!(mails[0].to.eq_ignore_ascii_case(b"oracle@example.test"));
    assert!(mails[0].subject.ends_with(b"] New Admin Email Address"));
    let message = String::from_utf8(mails[0].message.clone()).unwrap();
    assert!(
        message.contains("/hs-admin/options.php?adminhash="),
        "{message}"
    );
    assert!(message.contains("(admin)"), "{message}");
    let post = page_form(
        "general",
        &[
            ("blogname", "HyScribe Default Install"),
            ("siteurl", "default-install.test"),
            ("home", "http://example.test"),
            ("new_admin_email", "not an email"),
            ("timezone_string", "Mars/Base"),
            ("date_format", "F j, Y"),
            ("time_format", "g:i a"),
            ("start_of_week", "1"),
            ("default_role", "king"),
        ],
    );
    let golden = "admin-options-general-errors";
    check(golden, migrating, options, &[], &post, &back("general")).await;
    assert!(mailed().is_empty());
    // A Site Icon is saved as the absolute integer of what is posted.
    let post = page_form(
        "general",
        &[
            ("blogname", "HyScribe Default Install"),
            ("siteurl", "http://default-install.test"),
            ("home", "http://default-install.test"),
            ("new_admin_email", "admin@default-install.test"),
            ("timezone_string", "UTC"),
            ("date_format", "F j, Y"),
            ("time_format", "g:i a"),
            ("start_of_week", "1"),
            ("default_role", "subscriber"),
            ("site_icon", "00961"),
        ],
    );
    let golden = "admin-options-general-icon";
    check(golden, none, options, &[], &post, &back("general")).await;
    assert!(mailed().is_empty());
    // The mail server's fields are posted and ignored: `check_writes`
    // compares every changed row with the oracle's, which has none of them.
    let post = page_form(
        "writing",
        &[
            ("default_category", "2"),
            ("default_post_format", "aside"),
            ("mailserver_url", "mail.example.test<b>x</b>"),
            ("mailserver_port", "-995"),
            ("mailserver_login", "oracle@example.test"),
            ("mailserver_pass", "a <secret>"),
            ("default_email_category", "1"),
            (
                "ping_sites",
                "https://rpc.pingomatic.com/\n\n  http://example.test/x  \njavascript:alert(1)",
            ),
        ],
    );
    check(
        "admin-options-writing",
        none,
        options,
        &[],
        &post,
        &back("writing"),
    )
    .await;
    let post = page_form(
        "reading",
        &[
            ("posts_per_page", "-7"),
            ("posts_per_rss", "0"),
            ("rss_use_excerpt", "1"),
            ("show_on_front", "page"),
            ("page_on_front", "2"),
            ("page_for_posts", "0"),
            ("blog_public", "0"),
        ],
    );
    check(
        "admin-options-reading",
        postname,
        options,
        &[],
        &post,
        &back("reading"),
    )
    .await;
    let post = page_form(
        "discussion",
        &[
            ("default_comment_status", "open"),
            ("require_name_email", "1"),
            ("comment_max_links", "-3"),
            ("moderation_keys", "spam\n spam \n\nviagra"),
            ("disallowed_keys", "\n"),
            ("close_comments_days_old", "14.5"),
            ("thread_comments", "1"),
            ("thread_comments_depth", "7"),
            ("comments_per_page", "x"),
            ("default_comments_page", "oldest"),
            ("comment_order", "desc"),
            ("avatar_rating", "PG"),
            ("avatar_default", "identicon"),
        ],
    );
    let golden = "admin-options-discussion";
    check(golden, none, options, &[], &post, &back("discussion")).await;
    let post = page_form(
        "media",
        &[
            ("thumbnail_size_w", "200"),
            ("thumbnail_size_h", "x"),
            ("medium_size_w", "300"),
            ("medium_size_h", "300"),
            ("large_size_w", "2048"),
            ("large_size_h", "1024.9"),
        ],
    );
    check(
        "admin-options-media",
        none,
        options,
        &[],
        &post,
        &back("media"),
    )
    .await;
    let post = page_form("privacy", &[("blog_public", "0")]);
    check(
        "admin-options-privacy",
        none,
        options,
        &[],
        &post,
        &back("privacy"),
    )
    .await;
    let post = form(&[
        ("selection", "custom"),
        ("permalink_structure", "archives//%post_id%#"),
        ("category_base", "topics/ "),
        ("tag_base", "#"),
        ("wp_random_base", "//any#/base"),
    ]);
    let to = format!("{HOME}/hs-admin/options-permalink?settings-updated=true");
    let screen = "/hs-admin/options-permalink";
    check("admin-options-permalink", none, screen, &[], &post, &to).await;
    let general = format!("{HOME}/hs-admin/options-general?updated=true");
    let get = form(&[("adminhash", "0123456789abcdef0123456789abcdef")]);
    let confirmed = format!("{general}&admin_email_updated=true");
    check(
        "admin-options-adminhash",
        pending,
        options,
        &get,
        &[],
        &confirmed,
    )
    .await;
    // The old address is told of the change.
    let mails = mailed();
    let to: Vec<&[u8]> = mails.iter().map(|mail| &mail.to[..]).collect();
    assert_eq!(to, [&b"admin@default-install.test"[..]]);
    assert!(mails[0].subject.ends_with(b"] Admin Email Changed"));
    let get = form(&[("dismiss", "new_admin_email")]);
    check(
        "admin-options-dismiss",
        pending,
        options,
        &get,
        &[],
        &general,
    )
    .await;
    assert!(mailed().is_empty());
    // All Settings: what `page_options` names, each once, the old admin
    // email told of its change.
    let all = |pairs: &[(&str, &str)]| {
        let mut post = form(&[
            ("option_page", "options"),
            ("action", "update"),
            ("_wp_http_referer", "/hs-admin/options"),
        ]);
        post.extend(form(pairs));
        post
    };
    let listed =
        "blogname, blogdescription,admin_email,oracle_new,oracle_unsent,posts_per_page,blogname";
    let post = all(&[
        ("page_options", listed),
        ("blogname", " All <i>settings</i> & co "),
        ("blogdescription", "Two\nlines "),
        ("admin_email", "Oracle@Example.test"),
        ("oracle_new", "  kept as text "),
        ("posts_per_page", "-4"),
        ("oracle_other", "not listed"),
    ]);
    let back = "/hs-admin/options?settings-updated=true";
    check("admin-options-all", none, options, &[], &post, back).await;
    let mails = mailed();
    let to: Vec<&[u8]> = mails.iter().map(|mail| &mail.to[..]).collect();
    assert_eq!(to, [&b"admin@default-install.test"[..]]);
    assert!(mails[0].subject.ends_with(b"] Admin Email Changed"));
    let post = all(&[("blogname", "Unsaved")]);
    check("admin-options-all-none", none, options, &[], &post, back).await;
    assert!(mailed().is_empty());
}

/// The new privacy policy page, whose ID the editor link carries.
#[tokio::test]
async fn the_privacy_policy_draft_is_php_s() {
    let _one = ONE.lock().await;
    let writer = writer().await;
    let action = async |conn: &mut Connection, ()| {
        let post = form(&[("action", "create-privacy-page")]);
        let screen = "/hs-admin/options-privacy";
        let answer = saved(&writer, conn, screen, &asked(screen, &[], &post)).await;
        let Ok(Answer::Redirect(to)) = answer else {
            return Err("no redirect".into());
        };
        let edit = format!("{HOME}/hs-admin/post?post=");
        let id = to
            .strip_prefix(&edit)
            .and_then(|to| to.strip_suffix("&action=edit"));
        match id.map(str::parse::<u64>) {
            Some(Ok(_)) => Ok(()),
            _ => Err(to),
        }
    };
    let setup = async |_: &mut Connection| Ok::<_, String>(());
    let report = check_writes(&fixture_database(), "admin-privacy-create", setup, action).await;
    report.unwrap();
}

/// The Settings saves of `reference/admin-saves/golden.sh` answer as PHP
/// did on the oracle, whose configuration sets the addresses; its new
/// policy page's ID is the oracle's, so that one is checked above.
#[tokio::test]
async fn saves_answer_as_php() {
    let _one = ONE.lock().await;
    let urls = vec![("home", SITE.to_string()), ("siteurl", SITE.to_string())];
    let writer = writer().await.with_urls(urls);
    let mut answered = 0;
    for row in ANSWERS.lines().filter(|row| row.starts_with("options-")) {
        let [case, _, php_location, _] = row.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{row}");
        };
        let fields = case_row(CASES, case).unwrap();
        let (target, body) = (hs(fields[2]), hs(fields[3]));
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        let get = parse_str(query.as_bytes()).as_array().unwrap().to_vec();
        let body = if body == "-" { "" } else { &body };
        let post = parse_str(body.as_bytes()).as_array().unwrap().to_vec();
        let screen = format!("/hs-admin/{path}");
        let asked = super::super::tests::asked(&screen, &get, &post);
        let handler = screen_handler(&screen, &asked);
        let mut write = writer.begin().await.unwrap();
        if case == "options-adminhash-good" {
            pending(&mut write).await;
        }
        let Ok(Answer::Redirect(to)) = handler(&mut write, &asked, &Unread::default()).await else {
            panic!("{case}: no redirect");
        };
        assert_eq!(to, hs(php_location), "{case}");
        answered += 1;
    }
    assert_eq!(answered, 21);
}

/// What a save of `post` (and `get`) on `screen` answers after `setup`, in
/// one action that is rolled back: the redirect, or `None` when not ported.
async fn answer(
    setup: &[(&str, Value)],
    screen: &str,
    get: &[(Key, Value)],
    post: &[(Key, Value)],
) -> Option<String> {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    for (option, value) in setup {
        update_option(&mut write, option, value, None)
            .await
            .unwrap();
    }
    let asked = asked(screen, get, post);
    match screen_handler(screen, &asked)(&mut write, &asked, &Unread::default()).await {
        Ok(Answer::Redirect(to)) => Some(to),
        Err(Stop::Failed(Error::Unported(_))) => None,
        Err(Stop::Failed(err)) => panic!("{screen}: {err:?}"),
        _ => panic!("{screen}: neither a redirect nor unported"),
    }
}

/// What PHP stops on, or goes on to a screen not ported after, answers 501;
/// what an old site's lists add is saved.
#[tokio::test]
async fn unported_saves() {
    let _one = ONE.lock().await;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let options = "/hs-admin/options";
    let general = |pairs: &[(&str, &str)]| page_form("general", pairs);
    // All Settings' `page_options` as a list, with a name that is not
    // UTF-8, or naming a protected option.
    let mut listed = form(&[("action", "update")]);
    listed.push((
        Key::String(b"page_options".to_vec()),
        Value::Array(Vec::new()),
    ));
    assert_eq!(answer(&[], options, &[], &listed).await, None);
    let mut latin = form(&[("action", "update")]);
    latin.push((
        Key::String(b"page_options".to_vec()),
        Value::String(b"caf\xe9".to_vec()),
    ));
    assert_eq!(answer(&[], options, &[], &latin).await, None);
    let protected = form(&[
        ("action", "update"),
        ("page_options", "blogname,alloptions"),
    ]);
    assert_eq!(answer(&[], options, &[], &protected).await, None);
    let unregistered = form(&[("action", "update"), ("page_options", "blogname")]);
    let saved = answer(&[], options, &[], &unregistered).await;
    let all = Some("/hs-admin/options?settings-updated=true");
    assert_eq!(saved.as_deref(), all);
    // No notice goes to an admin email that was empty.
    let email = form(&[
        ("action", "update"),
        ("page_options", "admin_email"),
        ("admin_email", "new@example.test"),
    ]);
    let empty = [("admin_email", text(""))];
    assert_eq!(answer(&empty, options, &[], &email).await.as_deref(), all);
    let mut zones = general(&[]);
    zones.push((
        Key::String(b"timezone_string".to_vec()),
        Value::Array(form(&[("0", "x")])),
    ));
    assert_eq!(answer(&[], options, &[], &zones).await, None);
    // An unknown zone keeps a stored one; an empty list is no zone.
    let back = Some("/hs-admin/options-general?settings-updated=true".to_string());
    let london = [("timezone_string", text("Europe/London"))];
    let mars = general(&[("timezone_string", "Mars/Base")]);
    assert_eq!(answer(&london, options, &[], &mars).await, back);
    let mut empty = general(&[]);
    empty.push((
        Key::String(b"timezone_string".to_vec()),
        Value::Array(Vec::new()),
    ));
    assert_eq!(answer(&[], options, &[], &empty).await, back);
    let named = general(&[("timezone_string", "Europe/London")]);
    assert_eq!(answer(&[], options, &[], &named).await, back);
    // A list where PHP saves any value is saved serialized.
    let mut listed = page_form("discussion", &[]);
    listed.push((
        Key::String(b"comments_notify".to_vec()),
        Value::Array(form(&[("0", "1")])),
    ));
    let discussed = "/hs-admin/options-discussion?settings-updated=true";
    assert_eq!(
        answer(&[], options, &[], &listed).await.as_deref(),
        Some(discussed)
    );
    let language = [("WPLANG", text("de_DE"))];
    let english = general(&[("WPLANG", "")]);
    assert_eq!(answer(&language, options, &[], &english).await, None);
    let latin = [("blog_charset", text("ISO-8859-1"))];
    let reading = page_form("reading", &[]);
    assert_eq!(answer(&latin, options, &[], &reading).await, None);
    let old = [("initial_db_version", text("30000"))];
    let writing = page_form("writing", &[("use_smilies", "1")]);
    let back = "/hs-admin/options-writing?settings-updated=true";
    assert_eq!(
        answer(&old, options, &[], &writing).await.as_deref(),
        Some(back)
    );
    // A pending change without its key, and a key that is not it.
    let keyless = [("adminhash", Value::Array(form(&[("newemail", "a@b.test")])))];
    let get = form(&[("adminhash", "0123")]);
    assert_eq!(answer(&keyless, options, &get, &[]).await, None);
    let keyed = [(
        "adminhash",
        Value::Array(form(&[("hash", "4567"), ("newemail", "a@b.test")])),
    )];
    let not_updated = format!("{HOME}/hs-admin/options-general?updated=false");
    assert_eq!(answer(&keyed, options, &get, &[]).await, Some(not_updated));
    let permalinks = "/hs-admin/options-permalink";
    let base = form(&[("category_base", "topics")]);
    assert_eq!(answer(&[], permalinks, &[], &base).await, None);
    let mut listed = form(&[("tag_base", "")]);
    listed.push((
        Key::String(b"permalink_structure".to_vec()),
        Value::Array(Vec::new()),
    ));
    assert_eq!(answer(&[], permalinks, &[], &listed).await, None);
}

/// The error a save stopped with; PHP's `wp_die()` fails the test.
fn failed<T>(stop: Stop<T>) -> Error {
    match stop {
        Stop::Failed(err) => err,
        Stop::Died(_) => panic!("died"),
    }
}

/// A save's statements fail one at a time: each answers the database's error.
#[tokio::test]
async fn saves_fail_at_each_statement() {
    let _one = ONE.lock().await;
    let writer = writer().await;
    let saves = [
        (
            "/hs-admin/options",
            page_form("general", &[("home", "https://x.test")]),
        ),
        (
            "/hs-admin/options",
            page_form("reading", &[("page_on_front", "2")]),
        ),
        ("/hs-admin/options", page_form("media", &[])),
        (
            "/hs-admin/options",
            form(&[
                ("option_page", "options"),
                ("action", "update"),
                ("page_options", "admin_email"),
                ("admin_email", "new@example.test"),
            ]),
        ),
        (
            "/hs-admin/options-permalink",
            form(&[("permalink_structure", "/%postname%/")]),
        ),
        (
            "/hs-admin/options-permalink",
            form(&[("permalink_structure", "/archives/")]),
        ),
        (
            "/hs-admin/options-privacy",
            form(&[("action", "create-privacy-page")]),
        ),
    ];
    for (screen, post) in saves {
        let asked = asked(screen, &[], &post);
        let handler = screen_handler(screen, &asked);
        let saved = settled(async |budget| {
            let mut write = writer.begin().await?;
            write.fail_after(budget);
            handler(&mut write, &asked, &Unread::default())
                .await
                .map_err(failed)
        });
        assert!(saved.await.is_ok(), "{screen}");
    }
    for get in [
        form(&[("adminhash", "0123456789abcdef0123456789abcdef")]),
        form(&[("dismiss", "new_admin_email")]),
    ] {
        let asked = asked("/hs-admin/options", &get, &[]);
        let handler = screen_handler("options", &asked);
        let saved = settled(async |budget| {
            let mut write = writer.begin().await?;
            let pending = Value::Array(form(&[
                ("hash", "0123456789abcdef0123456789abcdef"),
                ("newemail", "new@example.test"),
            ]));
            update_option(&mut write, "adminhash", &pending, None).await?;
            write.fail_after(budget);
            handler(&mut write, &asked, &Unread::default())
                .await
                .map_err(failed)
        });
        assert!(saved.await.is_ok());
    }
}

#[tokio::test]
async fn media_saves_paths_only_when_already_custom() {
    let _one = ONE.lock().await;
    let writer = writer().await;
    let post = page_form(
        "media",
        &[
            ("upload_path", " <b>files</b> "),
            ("upload_url_path", " https://cdn.test/<u> "),
        ],
    );
    let asked = asked("/hs-admin/options", &[], &post);
    for (path, url, editable) in [
        ("", "", false),
        ("wp-content/uploads", "", false),
        ("0", "0", false),
        ("photos", "", true),
        ("wp-content/uploads", "https://old.test", true),
    ] {
        let mut write = writer.begin().await.unwrap();
        for (name, value) in [("upload_path", path), ("upload_url_path", url)] {
            let value = Value::String(value.into());
            update_option(&mut write, name, &value, None).await.unwrap();
        }
        let saved = update(&mut write, &asked, &Unread::default()).await;
        assert!(matches!(saved, Ok(Answer::Redirect(_))));
        let folder = write.option_value("upload_path").await.unwrap().unwrap();
        let base = write
            .option_value("upload_url_path")
            .await
            .unwrap()
            .unwrap();
        let expected = if editable { "files" } else { path };
        assert_eq!(folder, expected.as_bytes());
        let expected = if editable {
            "https://cdn.test/<u>"
        } else {
            url
        };
        assert_eq!(base, expected.as_bytes());
    }
}

/// Sites installed before database 32453 also save the Writing screen's
/// formatting options; later ones do not.
#[tokio::test]
async fn old_sites_save_formatting() {
    let _one = ONE.lock().await;
    let writer = writer().await;
    let post = page_form("writing", &[("use_smilies", "0")]);
    let asked = asked("/hs-admin/options", &[], &post);
    for (initial, smilies) in [("32452", "0"), ("32453", "1")] {
        let mut write = writer.begin().await.unwrap();
        let version = Value::String(initial.as_bytes().to_vec());
        update_option(&mut write, "initial_db_version", &version, None)
            .await
            .unwrap();
        let saved = update(&mut write, &asked, &Unread::default()).await;
        assert!(matches!(saved, Ok(Answer::Redirect(_))), "{initial}");
        let stored = write.option_value("use_smilies").await.unwrap();
        assert_eq!(stored.as_deref(), Some(smilies.as_bytes()), "{initial}");
    }
}

/// The rest of the requests' shapes: an offset west of UTC, a site that
/// pings nobody, a base PHP stops on, and a key that cannot be made.
#[tokio::test]
async fn other_requests() {
    let _one = ONE.lock().await;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let options = "/hs-admin/options";
    let west = page_form("general", &[("timezone_string", "UTC-3")]);
    let general = "/hs-admin/options-general?settings-updated=true";
    assert_eq!(
        answer(&[], options, &[], &west).await.as_deref(),
        Some(general)
    );
    let private = [("blog_public", text("0"))];
    let writing = page_form("writing", &[]);
    let back = "/hs-admin/options-writing?settings-updated=true";
    assert_eq!(
        answer(&private, options, &[], &writing).await.as_deref(),
        Some(back)
    );
    let mut base = form(&[("permalink_structure", "/%postname%/")]);
    base.push((Key::String(b"tag_base".to_vec()), Value::Array(Vec::new())));
    let permalinks = "/hs-admin/options-permalink";
    assert_eq!(answer(&[], permalinks, &[], &base).await, None);
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let email = text("new@example.test");
    let failed = new_admin_email(&mut write, &email, Err(std::io::Error::other("no"))).await;
    assert!(matches!(failed, Err(Error::Random(_))));
}

/// `options.php` posting a registered setting its default, with no row
/// stored, writes what `update_option()` does: `get_option()` answers the
/// default, so the same value changes nothing and no row is added, while a
/// value that differs, as a string does from an integer, adds the row.
#[tokio::test]
async fn a_posted_registered_default_writes_what_update_option_writes() {
    let _one = ONE.lock().await;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let registered = |name: &str, default: Value| {
        let args = Value::Array(vec![(Key::String(b"default".to_vec()), default)]);
        (name.to_string(), args)
    };
    let dispatch = hyscribe_testkit::hooks::settings(vec![
        registered("ext_same", text("given")),
        registered("ext_other", text("given")),
        registered("ext_int", Value::Int(5)),
    ]);
    let post = form(&[
        ("action", "update"),
        (
            "page_options",
            "ext_same,ext_other,ext_int,ext_unregistered",
        ),
        ("ext_same", "given"),
        ("ext_other", "changed"),
        ("ext_int", "5"),
        ("ext_unregistered", "x"),
    ]);
    let screen = "/hs-admin/options";
    let writer = writer().await;
    let run = async {
        let mut write = writer.begin().await.unwrap();
        let asked = asked(screen, &[], &post);
        let saved = screen_handler(screen, &asked)(&mut write, &asked, &Unread::default()).await;
        assert!(matches!(saved, Ok(Answer::Redirect(_))));
        let mut rows = Vec::new();
        for name in ["ext_same", "ext_other", "ext_int", "ext_unregistered"] {
            rows.push(write.option_value(name).await.unwrap());
        }
        rows
    };
    let rows = hyscribe_model::hooks::within(Some(dispatch), run).await;
    assert_eq!(
        rows,
        [
            None,
            Some(b"changed".to_vec()),
            Some(b"5".to_vec()),
            Some(b"x".to_vec()),
        ]
    );
}

/// A Settings save shows to the next read of the option it wrote.
#[tokio::test(flavor = "multi_thread")]
async fn a_settings_save_shows_to_the_next_read() {
    let saves = Scratch::load().await;
    let name = async || saves.db.option("blogname").await.unwrap();
    let post = "option_page=general&action=update&blogname=Renamed\
        &new_admin_email=admin%40default-install.test&default_role=subscriber\
        &timezone_string=UTC%2B0&date_format=F+j%2C+Y&time_format=g%3Ai+a&start_of_week=1";
    let site = Unread::default();
    let handler = handler("options", b"update").unwrap();
    let save = saves.run((handler, &site), ("", post));
    let (was, now) = hyscribe_testkit::cache::through(&saves.db, name, save).await;
    assert_ne!(was, now);
    assert_eq!(now.as_deref(), Some(&b"Renamed"[..]));
}

/// `load-options-permalink.php` fires at the start of the Permalinks save,
/// before anything is read from it, for a save that goes on to its redirect
/// and one that does not.
#[tokio::test(flavor = "multi_thread")]
async fn the_permalinks_save_fires_its_load_hook() {
    let _one = ONE.lock().await;
    let recorder = hyscribe_testkit::hooks::Recorder::new(&[], &[]);
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
    let screen = "/hs-admin/options-permalink";
    for post in [
        form(&[("permalink_structure", "/%postname%/")]),
        form(&[("category_base", "topics")]),
    ] {
        let before = recorder.fired().len();
        let run = answer(&[], screen, &[], &post);
        hyscribe_model::hooks::within(Some(dispatch.clone()), run).await;
        let fired = recorder.fired();
        let hooks = fired[before..]
            .iter()
            .filter(|(name, ..)| name == "load-options-permalink.php");
        assert_eq!(hooks.count(), 1);
    }
}

/// The test plugin's widgets, bar items and Permalinks fields follow the
/// logged in user's capabilities and the screen, with the load action
/// fired before the section is printed.
#[tokio::test(flavor = "multi_thread")]
async fn extension_admin_surfaces_follow_the_user_and_screen() {
    use std::sync::Arc;

    use axum::http::{StatusCode, header};
    use tower::ServiceExt;

    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let users = include_str!("../../../../../../reference/rest/users.sql");
    let sql = format!(
        "{users}\n\
         UPDATE wp_options SET option_value = 'a:1:{{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}}' WHERE option_name = 'active_plugins'; \
         INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_admin', 'probe', 'auto');"
    );
    hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path().join("plugins");
    crate::extensions::tests::install(&plugins);
    let (site, admin) = crate::admin::tests::logged_in(&db.name, dir.path()).await;
    let writer = Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = Arc::new(
        Arc::into_inner(site)
            .unwrap()
            .with_writer(writer)
            .with_extensions(&plugins, &plugins),
    );
    let page = async |path: &str, cookies: &str| {
        let request = axum::http::Request::builder()
            .uri(path)
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, cookies)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = crate::live(Arc::clone(&site))
            .oneshot(request)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        crate::admin::tests::page_of(response).await
    };
    let author = crate::tests::private_views::logged_in(&site, "author").await;
    let subscriber = crate::tests::private_views::logged_in(&site, "subscriber").await;
    for (cookies, edit, manage) in [
        (&admin, true, true),
        (&author, true, false),
        (&subscriber, false, false),
    ] {
        let dashboard = page("/hs-admin/index", cookies).await;
        for (widget, shown) in [
            ("ext_widget", edit),
            ("ext_widget_side", edit),
            ("ext_widget_late", manage),
        ] {
            let body = format!("id=\"{widget}-body\">Widget {widget}</p>");
            assert_eq!(dashboard.contains(&body), shown, "{widget}");
        }
        let front = page("/", cookies).await;
        for (html, on_front) in [(&dashboard, false), (&front, true)] {
            for (node, shown) in [
                ("ext-bar", edit),
                ("ext-bar-child", edit),
                ("ext-bar-late", on_front),
                ("ext-bar-admin", !on_front && manage),
            ] {
                let id = format!("id='wp-admin-bar-{node}'");
                assert_eq!(html.contains(&id), shown, "{node} front={on_front}");
            }
        }
    }
    let permalink = page("/hs-admin/options-permalink", &admin).await;
    assert!(permalink.contains("name=\"ext_permalink_base\" id=\"ext_permalink_base\""));
    assert!(permalink.contains("name=\"ext_permalink_tag\" id=\"ext_permalink_tag\""));
    assert!(
        permalink.contains("<p class=\"ext-permalink-section\">Ext permalink settings (1)</p>")
    );
    let discussion = page("/hs-admin/options-discussion", &admin).await;
    assert!(
        !discussion.contains("ext_permalink_base") && !discussion.contains("ext-permalink-section")
    );
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}

/// A post in the transaction, as `wp_insert_post()` makes it.
async fn made(
    write: &mut Write<'_>,
    (status, kind): (&str, &str),
    (parent, place): (u64, u64),
) -> u64 {
    if kind == "attachment" {
        // `wp_insert_post()` takes an attachment from an upload only.
        let fields = write.post(1).await.unwrap().unwrap();
        let fields = hyscribe_db::PostFields {
            parent,
            status: status.into(),
            post_type: kind.into(),
            ..fields
        };
        let id = 880_000 + place;
        return write.insert_post_with_id(id, &fields).await.unwrap();
    }
    let ctx = context(1, HOME, HOME, Default::default());
    // "trash:draft" is a post trashed from a draft, as `wp_trash_post()` keeps it.
    let (status, was) = status.split_once(':').unwrap_or((status, ""));
    let args = PostArgs {
        title: b"A page".to_vec(),
        status: status.into(),
        post_type: kind.into(),
        parent,
        ..PostArgs::default()
    };
    let id = wp_insert_post(write, &ctx, args).await.unwrap();
    if !was.is_empty() {
        let was = Value::String(was.as_bytes().to_vec());
        let kept = "_wp_trash_meta_status";
        add_metadata(write, Meta::Post, id, kept, &was, true)
            .await
            .unwrap();
    }
    id
}

/// What "Use This Page" does with `chosen` (the form's field, if any) over
/// a site whose option held `previous`, for a user who `can` and a theme
/// that has menus or not: the saved option and the notice shown.
async fn chosen_page(
    (previous, chosen): (i64, Option<Value>),
    (can, menus): (bool, bool),
    posts: &[(&str, &str, usize)],
) -> (i64, Vec<String>) {
    let _one = ONE.lock().await;
    let _turn = hyscribe_testkit::writes::turn().await;
    Unread::can(can, menus);
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let option = Value::Int(previous);
    update_option(&mut write, "wp_page_for_privacy_policy", &option, None)
        .await
        .unwrap();
    let mut ids = vec![0];
    for (status, kind, parent) in posts {
        let id = match *kind {
            "stray" => 0,
            _ => made(&mut write, (status, kind), (ids[*parent], ids.len() as u64)).await,
        };
        ids.push(id);
    }
    if let Some(&(_, _, stray)) = posts.iter().find(|(_, kind, _)| *kind == "stray") {
        // Attachments no API call makes: a parent that is gone, itself, a loop.
        let template = write.post(ids[stray]).await.unwrap().unwrap();
        for (id, parent) in [
            (888_001, 888_001),
            (888_002, 777_777),
            (888_003, 888_004),
            (888_004, 888_003),
        ] {
            let fields = hyscribe_db::PostFields {
                parent,
                status: "inherit".into(),
                ..template.clone()
            };
            write.insert_post_with_id(id, &fields).await.unwrap();
        }
    }
    let mut post = form(&[("action", "set-privacy-page")]);
    post.extend(chosen.map(|chosen| (Key::String(b"page_for_privacy_policy".to_vec()), chosen)));
    // A chosen post is named by its place in `posts`, from 1.
    for (_, value) in &mut post {
        let place = value.as_bytes().and_then(|bytes| bytes.strip_prefix(b"#"));
        if let Some(place) = place {
            let id = ids[std::str::from_utf8(place)
                .unwrap()
                .parse::<usize>()
                .unwrap()];
            *value = Value::String(id.to_string().into_bytes());
        }
    }
    let screen = "/hs-admin/options-privacy";
    let asked = asked(screen, &[], &post);
    let answer = screen_handler(screen, &asked)(&mut write, &asked, &Unread::default()).await;
    let Ok(Answer::PrivacySaved(shown)) = answer else {
        panic!("not the screen again");
    };
    let saved = get_option(&mut write, "wp_page_for_privacy_policy").await;
    // PHP keeps no notice: the screen is shown in the same answer.
    let kept = get_option(&mut write, "_transient_settings_errors").await;
    assert!(matches!(kept, Ok(Value::Bool(false))), "{kept:?}");
    let note = format!("{} {}", shown.kind, shown.message);
    assert_eq!(saved.unwrap().to_int(), shown.page);
    (shown.page, vec![note])
}
fn named(id: &str) -> Option<Value> {
    Some(Value::String(id.as_bytes().to_vec()))
}

/// A published page chosen where the menus can be followed to: the notice
/// links the Customizer's menus, and the option holds the page.
#[tokio::test(flavor = "multi_thread")]
async fn a_published_page_chosen_asks_to_update_the_menus() {
    let posts = [("publish", "page", 0)];
    let (saved, notes) = chosen_page((0, named("#1")), (true, true), &posts).await;
    assert!(saved > 0);
    let link = "http://default-install.test/hs-admin/customize?autofocus%5Bpanel%5D=nav_menus";
    let message = format!(
        "Privacy Policy page setting updated successfully. Remember to <a href=\"{link}\">update your menus</a>!"
    );
    assert_eq!(notes, [format!("success {message}")]);
}

/// Without the right to edit menus, a theme with menus, or a published
/// page, the plain notice says it, whatever the page is.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_chosen_otherwise_says_it_was_updated() {
    let plain = ["success Privacy Policy page updated successfully."];
    let draft = [("draft", "page", 0)];
    let published = [("publish", "page", 0)];
    for (chosen, can, posts) in [
        ("#1", (false, true), &published[..]),
        ("#1", (true, false), &published[..]),
        ("#1", (true, true), &draft[..]),
        ("999999999", (true, true), &published[..]),
        ("-5", (true, true), &published[..]),
    ] {
        let (_, notes) = chosen_page((0, named(chosen)), can, posts).await;
        assert_eq!(notes, plain, "{chosen} {can:?}");
    }
}

/// Clearing the page, or choosing none where none was set, as PHP words it,
/// and a field that is missing or a list is read as `(int)` reads it.
#[tokio::test(flavor = "multi_thread")]
async fn no_page_chosen_removes_it_or_says_none_is_set() {
    let cases = [
        ((7, named("0")), (0, "success Privacy Policy page removed.")),
        ((7, None), (0, "success Privacy Policy page removed.")),
        ((7, named("")), (0, "success Privacy Policy page removed.")),
        (
            (0, named("0")),
            (0, "info No Privacy Policy page is currently set."),
        ),
        (
            (0, None),
            (0, "info No Privacy Policy page is currently set."),
        ),
        (
            (0, Some(Value::Array(vec![(Key::Int(0), Value::Int(1))]))),
            (1, "success Privacy Policy page updated successfully."),
        ),
    ];
    for (given, (saved, note)) in cases {
        let label = format!("{given:?}");
        let (now, notes) = chosen_page(given, (true, false), &[]).await;
        assert_eq!((now, notes), (saved, vec![note.to_string()]), "{label}");
    }
}

/// A post of the test: its status, its type and the place of its parent.
type Made = (&'static str, &'static str, usize);

/// An attachment chosen is as published as `get_post_status()` says: its
/// own status when private, trash or auto-draft is not, its parent's when
/// it inherits, and published without a parent, a parent that is gone, or
/// itself as its parent, and the status a trashed parent had.
#[tokio::test(flavor = "multi_thread")]
async fn an_attachment_chosen_follows_its_parent_s_status() {
    let linked = |notes: &[String]| notes[0].contains("update your menus");
    for chosen in ["888001", "888002", "888003"] {
        let strays = [("publish", "attachment", 0), ("publish", "stray", 1)];
        let (_, notes) = chosen_page((0, named(chosen)), (true, true), &strays).await;
        assert!(linked(&notes), "{chosen}");
    }
    let attachment = |status: &'static str, parent: usize| (status, "attachment", parent);
    let cases: [(&str, Vec<Made>, bool); 13] = [
        ("#1", vec![attachment("private", 0)], false),
        ("#1", vec![attachment("trash", 0)], false),
        ("#1", vec![attachment("auto-draft", 0)], false),
        (
            "#2",
            vec![("trash:draft", "page", 0), attachment("inherit", 1)],
            false,
        ),
        (
            "#2",
            vec![("trash:0", "page", 0), attachment("inherit", 1)],
            true,
        ),
        (
            "#2",
            vec![("trash:publish", "page", 0), attachment("inherit", 1)],
            true,
        ),
        (
            "#2",
            vec![("trash:private", "page", 0), attachment("inherit", 1)],
            false,
        ),
        ("#1", vec![attachment("draft", 0)], true),
        ("#1", vec![attachment("inherit", 0)], true),
        (
            "#2",
            vec![("publish", "page", 0), attachment("inherit", 1)],
            true,
        ),
        (
            "#2",
            vec![("draft", "page", 0), attachment("inherit", 1)],
            false,
        ),
        (
            "#3",
            vec![
                ("publish", "page", 0),
                attachment("inherit", 1),
                attachment("inherit", 2),
            ],
            true,
        ),
        (
            "#2",
            vec![("trash", "page", 0), attachment("inherit", 1)],
            true,
        ),
    ];
    for (chosen, posts, shown) in cases {
        let (_, notes) = chosen_page((0, named(chosen)), (true, true), &posts).await;
        assert_eq!(linked(&notes), shown, "{chosen} {posts:?}");
    }
}

/// "Use This Page" fails at each statement it makes, down a chain of
/// attachments and on a trashed parent's kept status.
#[tokio::test(flavor = "multi_thread")]
async fn the_privacy_page_save_fails_at_each_statement() {
    let _one = ONE.lock().await;
    let _turn = hyscribe_testkit::writes::turn().await;
    Unread::can(true, true);
    let writer = writer().await;
    let attachment = |parent: usize| ("inherit", "attachment", parent);
    let chains: [Vec<Made>; 3] = [
        vec![("publish", "page", 0), attachment(1), attachment(2)],
        vec![("trash:publish", "page", 0), attachment(1)],
        vec![("publish", "page", 0)],
    ];
    let screen = "/hs-admin/options-privacy";
    for posts in chains {
        let saved = settled(async |budget| {
            let mut write = writer.begin().await?;
            let mut ids = vec![0];
            for (status, kind, parent) in &posts {
                let place = (ids[*parent], ids.len() as u64);
                ids.push(made(&mut write, (status, kind), place).await);
            }
            let chosen = ids[ids.len() - 1].to_string();
            let post = form(&[
                ("action", "set-privacy-page"),
                ("page_for_privacy_policy", &chosen),
            ]);
            let asked = asked(screen, &[], &post);
            write.fail_after(budget);
            let handler = screen_handler(screen, &asked);
            handler(&mut write, &asked, &Unread::default())
                .await
                .map_err(failed)
        });
        assert!(saved.await.is_ok(), "{posts:?}");
    }
}
