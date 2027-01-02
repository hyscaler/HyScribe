// SPDX-License-Identifier: AGPL-3.0-or-later

//! The posts' and pages' writes (MVP 4.3): PHP's answers to
//! `reference/rest/post-writes.list` sent over HTTP to `wordpress_saves`
//! with a writer, as a visitor and each role, the database loaded afresh
//! after each request that wrote; and the rows each write makes, against
//! the write oracle on the fixture.

use crate::mail::tests::{mailed, outbox, php_mails, printed};
use hyscribe_config::{Database, Mode};
use hyscribe_db::Writer;
use hyscribe_render::date::{Zone, stored_unix};
use hyscribe_rest::{Outcome, Pending, Plan, Save};
use hyscribe_testkit::writes::{check_writes, load_default_install};
use hyscribe_testkit::{fixture_database, rest_cases};
use hyscribe_write::terms::Taxonomy::PostTag;
use sqlx::Connection as _;
#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(windows)]
use std::os::windows::fs::symlink_file as symlink;

use super::*;
use crate::admin::saves::tests::types::marks;
use sha2::{Digest, Sha256};

/// The scratch database the writing tests reload.
pub(crate) fn saves() -> Database {
    Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    }
}

/// `wordpress_saves` as the default install with `reference/rest/users.sql`'s
/// users, as the oracle recorded over it.
pub(super) async fn fresh() {
    fresh_with("").await;
}

/// A connection to `wordpress_saves`.
pub(super) async fn saves_conn() -> sqlx::MySqlConnection {
    let db = saves();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    sqlx::MySqlConnection::connect_with(&options).await.unwrap()
}

/// The one value `sql` selects from `wordpress_saves`.
async fn stored(sql: &'static str, id: u64) -> String {
    let query = sqlx::query_scalar::<_, Vec<u8>>(sql).bind(id);
    let value = query.fetch_one(&mut saves_conn().await).await.unwrap();
    String::from_utf8(value).unwrap()
}

/// [`fresh`] with a list's `state`, its statements before `-- cleanup`.
pub(crate) async fn fresh_with(state: &str) {
    load_default_install(&saves()).await.unwrap();
    let mut conn = saves_conn().await;
    let users = include_str!("../../../../../reference/rest/users.sql");
    let state = state.split("\n-- cleanup\n").next().unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe([users, state].concat()))
        .execute(&mut conn)
        .await
        .unwrap();
}

/// The rows of the global styles post 4 and its term, of the site editor's
/// saves.
pub(super) fn styles_rows() -> Vec<&'static str> {
    let edits = include_str!("../../../../../reference/site-edits/content.sql");
    let rows = [
        "`wp_posts` VALUES (4,",
        "`wp_terms` VALUES (2,",
        "`wp_term_taxonomy` VALUES (2,",
        "`wp_term_relationships` VALUES (4,",
    ];
    let of_styles = |line: &&str| rows.iter().any(|start| line.contains(start));
    let styles: Vec<_> = edits.lines().filter(of_styles).collect();
    assert_eq!(styles.len(), 4);
    styles
}

/// [`fresh_with`] over the Theme Test Data of `dump`.
async fn loaded_ttd(dump: &str, state: &str) {
    hyscribe_testkit::writes::load_theme_test_data(&saves(), dump)
        .await
        .unwrap();
    let users = include_str!("../../../../../reference/rest/users.sql");
    let state = state.split("\n-- cleanup\n").next().unwrap();
    let mut conn = saves_conn().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe([users, state].concat()))
        .execute(&mut conn)
        .await
        .unwrap();
}

/// [`saves_site`] with uploads into `uploads`, which a media delete needs.
pub(super) async fn uploading(dir: &std::path::Path, uploads: &std::path::Path) -> Arc<Site> {
    let site = Arc::into_inner(saves_site(dir).await).unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    Arc::new(site.with_uploads(crate::Uploads::new(uploads.into(), 2 << 20, limits)))
}

/// The oracle's site over `wordpress_saves`, with sessions in `dir` and a
/// writer.
pub(super) async fn saves_site(dir: &std::path::Path) -> Arc<Site> {
    saves_site_in(dir, false).await
}

/// [`saves_site`] under `/%postname%/` permalinks when `pretty`.
pub(super) async fn saves_site_in(dir: &std::path::Path, pretty: bool) -> Arc<Site> {
    let db = crate::Db::connect(&saves()).await.unwrap();
    let home = Some("http://127.0.0.1:8081".to_string());
    let site = Arc::new(Site::load(db, home.clone(), home).await.unwrap());
    let site = Arc::into_inner(on(site, pretty, dir)).unwrap();
    let writer = Writer::open(&saves(), Mode::Primary).await.unwrap();
    Arc::new(site.with_writer(writer))
}

/// The dates of `body` from `start` to `end` as `%now%`, as the golden
/// keeps them.
pub(super) fn now_masked(body: &str, (start, end): (i64, i64)) -> String {
    let shaped = |date: &[u8]| {
        date.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            10 => *b == b'T',
            13 | 16 => *b == b':',
            _ => b.is_ascii_digit(),
        })
    };
    let mut out = String::new();
    let mut rest = body;
    while let Some(date) = rest.get(..19) {
        let unix = stored_unix(&date.replace('T', " "), Zone::Utc);
        if shaped(date.as_bytes()) && (start..=end).contains(&unix) {
            out.push_str("%now%");
            rest = rest.get(19..).unwrap_or_default();
            continue;
        }
        let next = rest.chars().next().unwrap();
        out.push(next);
        rest = rest.get(next.len_utf8()..).unwrap_or_default();
    }
    out + rest
}

/// `body` with its links to the login and hs-admin's screens at PHP's files.
fn links_as_php(body: String) -> String {
    let body = body.replace("\\/hs-login", "\\/wp-login.php");
    ["profile", "comment"].iter().fold(body, |body, screen| {
        let (ours, php) = (
            format!("\\/hs-admin\\/{screen}"),
            format!("\\/wp-admin\\/{screen}.php"),
        );
        body.replace(&ours, &php)
    })
}

/// `body`'s log out links' nonces as `%logout_nonce%`, as the golden keeps
/// them.
pub(super) fn logout_masked(body: &str) -> String {
    let mut parts = body.split("action=logout&");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (link, nonce) = part.split_once("_wpnonce=").unwrap();
        out.push_str(&format!("action=logout&{link}_wpnonce=%logout_nonce%"));
        out.push_str(nonce.get(10..).unwrap());
    }
    out
}

/// `body` with each preview link's nonce as `%preview_nonce%`, as the
/// golden keeps it.
fn preview_masked(body: &str) -> String {
    let key = "preview_nonce=";
    let mut parts = body.split(key);
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        out.push_str(key);
        out.push_str("%preview_nonce%");
        out.push_str(part.get(10..).unwrap_or_default());
    }
    out
}

/// PHP's answers to the posts' and pages' writes, for a visitor and every
/// role: those that write leave the rows PHP leaves (the write oracle
/// tests below), so the next request starts from the database afresh. The
/// body PHP takes with `meta` is planned like any other.
#[tokio::test(flavor = "multi_thread")]
async fn post_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/post-writes.tsv");
    assert_eq!(writes_match_php(golden, "", &[]).await, (6 * 31, 0));
}

/// Form posts whose text is not valid UTF-8 are refused as PHP's `wpdb`
/// refuses them, and an `id` below 1 is not found; control bytes in the
/// names of a write's query and form change neither the write nor a
/// header (`reference/rest/invalid-input.list`).
#[tokio::test(flavor = "multi_thread")]
async fn invalid_input_is_refused_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/invalid-input.tsv");
    assert_eq!(writes_match_php(golden, "", &[]).await, (6 * 12, 0));
}

/// PHP's answers with shortcodes, embeds, RSS, login and comment blocks and
/// duotone in what they render, over `reference/rest/rendered.sql`: each
/// post read alone, for editing and in lists, its autosaves and revisions,
/// the media's and the pattern's, and their saves, as every identity.
#[tokio::test(flavor = "multi_thread")]
async fn rendered_content_matches_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/rendered.tsv");
    let state = include_str!("../../../../../reference/rest/rendered.sql");
    assert_eq!(writes_match_php(golden, state, &[]).await, (6 * 70, 0));
}

/// The same over the Theme Test Data's posts and page with such content.
#[tokio::test(flavor = "multi_thread")]
async fn rendered_theme_test_data_matches_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/rendered-ttd.tsv");
    let dump = std::fs::read_to_string(hyscribe_testkit::writes::THEME_TEST_DATA).unwrap();
    let state = include_str!("../../../../../reference/rest/rendered.sql");
    // A calendar block marks today, so the day is the one of the recording.
    let clock = include_str!("../../../../hyscribe-rest/tests/golden/rendered-ttd.clock");
    let answers = answers_match_php(golden, state, &[], Some(&dump));
    let matched = crate::tests::PINNED_NOW
        .scope(clock.trim().parse().unwrap(), answers)
        .await;
    assert_eq!(matched, (6 * 34, 0));
}

/// PHP's answers to the navigation menus' and synced patterns' writes, over
/// `reference/rest/site-writes.sql`, those flagged `refused` answered 501.
#[tokio::test(flavor = "multi_thread")]
async fn site_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/site-writes.tsv");
    let state = include_str!("../../../../../reference/rest/site-writes.sql");
    // Meta PHP refuses only after the write, to those who may edit the
    // pattern.
    let editors: &[&str] = &["administrator", "editor"];
    let unported = [
        (r#"{"meta":{"wp_pattern_sync_status":"bogus"}}"#, editors),
        (r#"{"meta":{"wp_pattern_sync_status":null}}"#, editors),
    ];
    assert_eq!(
        writes_match_php(golden, state, &unported).await,
        (6 * 30, 2 * 2)
    );
}

/// PHP's answers to the block editor's saves as its JavaScript sends them,
/// over `reference/rest/editor-saves.sql` (MVP 5.2).
#[tokio::test(flavor = "multi_thread")]
async fn editor_saves_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/editor-saves.tsv");
    let state = include_str!("../../../../../reference/rest/editor-saves.sql");
    assert_eq!(writes_match_php(golden, state, &[]).await, (6 * 37, 0));
}

/// PHP's answers to the themes reads whose links create the active theme's
/// global styles post (`reference/rest/theme-writes.list`), for a visitor and
/// every role, the post made by the first read that needs it.
#[tokio::test(flavor = "multi_thread")]
async fn theme_reads_create_the_styles_post_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/theme-writes.tsv");
    let state = include_str!("../../../../../reference/rest/theme-writes.sql");
    assert_eq!(writes_match_php(golden, state, &[]).await, (6 * 12, 0));
}

/// PHP's answers to the navigation fallback route over a site without a
/// menu (`reference/rest/navigation-fallback.list`) for a visitor and every
/// role: the administrator's read makes the menu, and the editor, who may
/// not edit theme options, is refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_navigation_fallback_route_writes_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/navigation-fallback.tsv");
    let state = include_str!("../../../../../reference/rest/navigation-fallback.sql");
    assert_eq!(writes_match_php(golden, state, &[]).await, (6 * 15, 0));
}

/// The same route over a site with menus answers the newest published one
/// and writes nothing (`reference/rest/navigation-fallback-existing.list`).
#[tokio::test(flavor = "multi_thread")]
async fn the_navigation_fallback_route_finds_the_newest_menu_as_php() {
    let golden =
        include_str!("../../../../hyscribe-rest/tests/golden/navigation-fallback-existing.tsv");
    let state = include_str!("../../../../../reference/rest/navigation-fallback-existing.sql");
    assert_eq!(writes_match_php(golden, state, &[]).await, (6 * 17, 0));
}

/// A navigation fallback read makes the `wp_navigation` post row for row as
/// PHP does, by the user who asks (`rest-navigation-fallback-*`), nothing
/// when a statement fails part way; a read that finds a menu writes none.
#[tokio::test(flavor = "multi_thread")]
async fn the_navigation_fallback_read_writes_the_post_as_php() {
    use crate::outbound::tests::{golden, golden_new_posts};
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let target = "/?rest_route=/wp-block-editor/v1/navigation-fallback";
    let mut pending = planned(&site, "GET", target, "").await;
    for case in [
        "rest-navigation-fallback-default",
        "rest-navigation-fallback-classic",
    ] {
        let post = hyscribe_render::Classic {
            title: golden(case, "post_title"),
            name: golden(case, "post_name"),
            content: golden(case, "post_content"),
        };
        let write = hyscribe_rest::Write::NavigationFallback(Some(Box::new(post)));
        // Over a site without a menu the plan is the page list, as the oracle's default.
        if case.ends_with("default") {
            assert_eq!(pending.plan.write, write, "{case}");
        }
        pending.plan.write = write;
        // The oracle's setup made the classic menus' items, as posts of their own.
        let setup = async |conn: &mut hyscribe_db::Connection| {
            let row = "INSERT INTO wp_posts (post_author, post_content, post_title, post_excerpt, \
                post_status, post_name, post_type, to_ping, pinged, post_content_filtered) \
                VALUES (1, '', '', '', 'publish', '', 'nav_menu_item', '', '', '')";
            for _ in 1..golden_new_posts(case) {
                let inserted = sqlx::query(row).execute(&mut *conn).await;
                inserted.map_err(|err| err.to_string())?;
            }
            Ok(())
        };
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            let ctx = crate::rest::writes::context(&site, &pending.plan, now());
            let outcome = acted(conn, &pending.plan, &ctx).await;
            assert!(matches!(outcome, Outcome::Written(id) if id != 0), "{case}");
            Ok(())
        };
        let report = check_writes(&fixture_database(), case, setup, action).await;
        report.unwrap();
    }
    // A menu found is written as nothing.
    pending.plan.write = hyscribe_rest::Write::NavigationFallback(None);
    let ctx = crate::rest::writes::context(&site, &pending.plan, now());
    let writer = Writer::open(&saves(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let outcome = crate::rest::writes::act(
        writer.begin().await,
        &pending.plan,
        (&ctx, &[], &[]),
        outbox(),
    )
    .await;
    assert_eq!(outcome.unwrap(), Outcome::Written(0));
}

/// PHP's answers to the media's updates and deletes
/// (`reference/rest/media-writes.list`) for a visitor and every role, over
/// `reference/rest/media-writes.sql`, with the featured images and parents
/// they set and the batches of them.
#[tokio::test(flavor = "multi_thread")]
async fn media_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/media-writes.tsv");
    let state = include_str!("../../../../../reference/rest/media-writes.sql");
    // PHP saves a `post` the user may not edit, which
    // `a_file_moves_to_a_post_the_user_may_edit` has refused: the
    // administrator's and the editor's `{"post":99999}`, missing, the editor's
    // `{"post":3}`, the privacy policy page only an administrator may edit,
    // and the author's `{"post":1}` and `{"post":9306}`, others' posts.
    let missing = "\t7b22706f7374223a39393939397d";
    let policy = "\t7b22706f7374223a337d";
    let others = ["\t7b22706f7374223a317d", "\t7b22706f7374223a393330367d"];
    let refused = |line: &str| {
        let (editor, author) = (line.starts_with("editor\t"), line.starts_with("author\t"));
        line.contains("\t200\t")
            && (line.ends_with(missing)
                || editor && line.ends_with(policy)
                || author && others.iter().any(|post| line.ends_with(post)))
    };
    let golden: Vec<&str> = golden.lines().filter(|line| !refused(line)).collect();
    assert_eq!(
        writes_match_php(&golden.join("\n"), state, &[]).await,
        (6 * 86 - 5, 0)
    );
}

/// PHP's answers with `MEDIA_TRASH` on (`reference/rest/media-trash.list`):
/// a delete moves the attachment to the trash, and a status brings it back.
#[tokio::test(flavor = "multi_thread")]
async fn media_trash_matches_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/media-trash.tsv");
    let state = include_str!("../../../../../reference/rest/media-trash.sql");
    let constants = hyscribe_config::Constants {
        media_trash: true,
        ..hyscribe_config::Constants::default()
    };
    assert_eq!(writes_with(golden, state, constants).await, (6 * 32, 0));
}

/// `serialize()` of the metadata the oracle's attachment has, its folder as
/// `%ym%`.
const ORACLE_METADATA: &str = r#"a:6:{s:5:"width";i:1200;s:6:"height";i:800;s:4:"file";s:18:"%ym%/oracle.jpg";s:8:"filesize";i:345678;s:5:"sizes";a:2:{s:6:"medium";a:5:{s:4:"file";s:18:"oracle-300x200.jpg";s:5:"width";i:300;s:6:"height";i:200;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:12345;}s:9:"thumbnail";a:5:{s:4:"file";s:18:"oracle-150x150.jpg";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:5432;}}s:10:"image_meta";a:12:{s:8:"aperture";s:1:"0";s:6:"credit";s:0:"";s:6:"camera";s:0:"";s:7:"caption";s:0:"";s:17:"created_timestamp";s:1:"0";s:9:"copyright";s:0:"";s:12:"focal_length";s:1:"0";s:3:"iso";s:1:"0";s:13:"shutter_speed";s:1:"0";s:5:"title";s:0:"";s:11:"orientation";s:1:"0";s:8:"keywords";a:0:{}}}"#;

/// What an oracle attachment is made with, besides the rows of its own.
#[derive(Clone, Copy, PartialEq)]
enum Extras {
    /// Nothing.
    None,
    /// A comment, and the image as post 1's featured image.
    Used,
    /// [`Extras::Used`], in the trash with its trash meta.
    UsedTrashed,
    /// Only in the trash.
    Trashed,
}

/// What a case of the oracle sets up besides its attachment 9301.
#[derive(Clone, Copy)]
enum Also {
    /// Nothing.
    Nothing,
    /// A second attachment, 9302.
    Other,
    /// A second attachment, 9302, an edit of the first.
    EditRoot,
    /// The attachment trashed, as `wp_trash_post()` leaves it.
    Trashed,
    /// The attachment is a custom logo and the Site Logo, or a next one is.
    Logo(u64),
    /// Options that name it, as strings.
    Options(&'static [(&'static str, &'static str)]),
    /// The attachment's URL as the header image, or another's.
    Header(bool),
    /// The attachment's URL as the background image, with a color.
    Background,
    /// The attachment's URL as this mod, the only one, with the Site Logo of
    /// another file, in a theme with a custom logo or without.
    Last(&'static str, bool),
}

impl Also {
    /// The options this sets for an attachment whose URL is `url`, in the
    /// order PHP sets them.
    fn options(self, url: &str) -> Vec<(String, String)> {
        let mods = "theme_mods_twentytwentyfive".to_string();
        let len = url.len();
        match self {
            Also::Logo(logo) => vec![
                ("site_logo".into(), logo.to_string()),
                (
                    mods,
                    format!(r#"a:2:{{s:11:"custom_logo";i:{logo};s:11:"header_text";i:0;}}"#),
                ),
            ],
            Also::Options(options) => options
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            Also::Header(true) => vec![(
                mods,
                format!(
                    r#"a:2:{{s:12:"header_image";s:{len}:"{url}";s:17:"header_image_data";O:8:"stdClass":5:{{s:13:"attachment_id";i:9301;s:3:"url";s:{len}:"{url}";s:13:"thumbnail_url";s:{len}:"{url}";s:5:"width";i:1200;s:6:"height";i:800;}}}}"#
                ),
            )],
            Also::Header(false) => {
                let other = "http://127.0.0.1:8081/wp-content/uploads/other.jpg";
                let size = other.len();
                vec![(
                    mods,
                    format!(
                        r#"a:2:{{s:12:"header_image";s:{size}:"{other}";s:16:"background_image";s:{size}:"{other}";}}"#
                    ),
                )]
            }
            Also::Background => vec![(
                mods,
                format!(
                    r#"a:2:{{s:16:"background_image";s:{len}:"{url}";s:16:"background_color";s:6:"ffffff";}}"#
                ),
            )],
            Also::Last(name, _) => vec![
                ("site_logo".into(), "9302".into()),
                (
                    mods,
                    format!(r#"a:1:{{s:{}:"{name}";s:{len}:"{url}";}}"#, name.len()),
                ),
            ],
            _ => Vec::new(),
        }
    }
}

/// The oracle's `$media_attachment( $args, $parent )` as attachment `id`
/// (`reference/writes/actions-media-rest.php`), with `extras`.
async fn oracle_attachment(
    write: &mut hyscribe_db::Write<'_>,
    ctx: &hyscribe_write::posts::Context,
    (id, parent, name): (u64, u64, Option<&str>),
    extras: Extras,
) -> Result<(), hyscribe_write::Error> {
    use hyscribe_write::options::{Meta, add_metadata, update_metadata};
    let args = hyscribe_write::posts::PostArgs {
        import_id: id,
        title: b"A write oracle picture".to_vec(),
        content: b"Its description".to_vec(),
        excerpt: b"Its caption".to_vec(),
        mime_type: "image/jpeg".into(),
        author: Some(1),
        parent,
        name: name.map(|name| name.as_bytes().to_vec()),
        ..hyscribe_write::posts::PostArgs::default()
    };
    let month = hyscribe_render::date::format_unix("Y/m", ctx.now, Zone::Utc);
    let file = format!("{month}/oracle.jpg");
    let id = hyscribe_write::posts::wp_insert_attachment(write, ctx, args, &file).await?;
    let any = Value::String(Vec::new());
    let metadata =
        hyscribe_phpser::unserialize(ORACLE_METADATA.replace("%ym%", &month).as_bytes()).unwrap();
    let backups = hyscribe_phpser::unserialize(
        br#"a:1:{s:9:"full-orig";a:3:{s:5:"width";i:1200;s:6:"height";i:800;s:4:"file";s:15:"oracle-orig.jpg";}}"#,
    )
    .unwrap();
    let alt = Value::String(b"Old alt".to_vec());
    for (key, value) in [
        ("_wp_attachment_metadata", &metadata),
        ("_wp_attachment_image_alt", &alt),
        ("_wp_attachment_backup_sizes", &backups),
    ] {
        update_metadata(write, Meta::Post, id, key, value, &any).await?;
    }
    if extras == Extras::None {
        return Ok(());
    }
    if matches!(extras, Extras::Used | Extras::UsedTrashed) {
        let comment = hyscribe_db::CommentFields {
            post_id: id,
            author: b"A reader".to_vec(),
            date: "2026-01-01 00:00:00".into(),
            date_gmt: "2026-01-01 00:00:00".into(),
            content: b"A comment.".to_vec(),
            approved: "1".into(),
            comment_type: "comment".into(),
            ..hyscribe_db::CommentFields::default()
        };
        write.insert_comment(&comment).await?;
        let image = Value::Int(i64::try_from(id).unwrap());
        add_metadata(write, Meta::Post, 1, "_thumbnail_id", &image, false).await?;
    }
    if extras == Extras::UsedTrashed {
        let status = Value::String(b"inherit".to_vec());
        add_metadata(
            write,
            Meta::Post,
            id,
            "_wp_trash_meta_status",
            &status,
            false,
        )
        .await?;
        let time = Value::Int(ctx.now);
        add_metadata(write, Meta::Post, id, "_wp_trash_meta_time", &time, false).await?;
    }
    Ok(())
}

/// What an update of the oracle's attachment is sent as.
const UPDATE: &str = r#"{"title":"<b>New</b> <script>x()</script>title","caption":"A <em>caption</em><iframe src=\"https://example.test/\"></iframe>","description":{"raw":"<p onclick=\"y()\">Described</p>"},"alt_text":"  A <b>new</b>\talt  ","post":2,"slug":"renamed picture","comment_status":"closed","ping_status":"closed","template":""}"#;

/// Each media update and delete leaves the rows PHP's leave
/// (`reference/writes/actions-media-rest.php`), and a delete the files
/// `wp_delete_attachment_files()` names, each on an attachment of its own.
#[tokio::test(flavor = "multi_thread")]
async fn media_writes_are_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let _comments = crate::admin::tests::COMMENT_ROWS.lock().await;
    let media = |id: u64| format!("/?rest_route=/wp/v2/media/{id}");
    let force = |id: u64, force: &str| format!("/?rest_route=/wp/v2/media/{id}&force={force}");
    let (taken, id) = (9300, 9301);
    let cases: Vec<(&str, &'static str, String, &str, Extras, bool, Also)> = vec![
        (
            "rest-media-update",
            "POST",
            media(id),
            UPDATE,
            Extras::None,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-update-private",
            "PATCH",
            media(id),
            r#"{"status":"private","post":0,"date":"2026-01-02T03:04:05"}"#,
            Extras::None,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-update-alt",
            "PUT",
            media(id),
            r#"{"alt_text":""}"#,
            Extras::None,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-update-slug",
            "POST",
            media(id),
            r#"{"slug":"taken-slug"}"#,
            Extras::None,
            true,
            Also::Nothing,
        ),
        (
            "rest-media-update-draft",
            "POST",
            media(id),
            r#"{"status":"draft","slug":"a-draft-slug","author":1}"#,
            Extras::None,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-update-trashed",
            "POST",
            media(id),
            r#"{"title":"Renamed in the trash"}"#,
            Extras::Trashed,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-delete",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-delete-trashed",
            "DELETE",
            force(id, "1"),
            "",
            Extras::UsedTrashed,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-delete-unattached",
            "DELETE",
            force(id, "true"),
            "",
            Extras::None,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-update-featured",
            "POST",
            media(id),
            r#"{"featured_media":9302,"title":"Titled"}"#,
            Extras::None,
            false,
            Also::Other,
        ),
        (
            "rest-media-update-parent-negative",
            "POST",
            media(id),
            r#"{"post":-1}"#,
            Extras::None,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-delete-media-trash",
            "DELETE",
            media(id),
            "",
            Extras::None,
            false,
            Also::Nothing,
        ),
        (
            "rest-media-restore-media-trash",
            "POST",
            media(id),
            r#"{"status":"publish"}"#,
            Extras::None,
            false,
            Also::Trashed,
        ),
        (
            "rest-media-delete-logo",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Logo(9301),
        ),
        (
            "rest-media-delete-logo-other",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Logo(9302),
        ),
        (
            "rest-media-delete-site-logo",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Options(&[("site_logo", "9301")]),
        ),
        (
            "rest-media-delete-logo-kept-mod",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Options(&[
                ("site_logo", "9302"),
                (
                    "theme_mods_twentytwentyfive",
                    r#"a:2:{s:11:"custom_logo";i:9301;s:11:"header_text";i:0;}"#,
                ),
            ]),
        ),
        (
            "rest-media-delete-logo-kept-last",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Options(&[
                ("site_logo", "9302"),
                (
                    "theme_mods_twentytwentyfive",
                    r#"a:1:{s:11:"custom_logo";i:9301;}"#,
                ),
            ]),
        ),
        (
            "rest-media-delete-logo-other-mod",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Options(&[
                ("site_logo", "9301"),
                (
                    "theme_mods_twentytwentyfive",
                    r#"a:2:{s:11:"custom_logo";i:9302;s:11:"header_text";i:0;}"#,
                ),
            ]),
        ),
        (
            "rest-media-delete-logo-no-mod",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Options(&[
                ("site_logo", "9301"),
                (
                    "theme_mods_twentytwentyfive",
                    r#"a:1:{s:11:"header_text";i:0;}"#,
                ),
            ]),
        ),
        (
            "rest-media-delete-site-icon",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Options(&[("site_icon", "9301")]),
        ),
        (
            "rest-media-delete-header",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Header(true),
        ),
        (
            "rest-media-delete-header-other",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Header(false),
        ),
        (
            "rest-media-delete-background",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Background,
        ),
        (
            "rest-media-delete-header-last",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Last("header_image", true),
        ),
        (
            "rest-media-delete-background-last",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Last("background_image", true),
        ),
        (
            "rest-media-delete-header-last-plain",
            "DELETE",
            force(id, "true"),
            "",
            Extras::Used,
            false,
            Also::Last("header_image", false),
        ),
        (
            "rest-media-delete-edit-root",
            "DELETE",
            force(id, "true"),
            "",
            Extras::None,
            false,
            Also::EditRoot,
        ),
    ];
    for (golden, method, target, body, extras, taken_name, also) in cases {
        fresh_with("").await;
        let dir = tempfile::tempdir().unwrap();
        let site = saves_site(dir.path()).await;
        let constants = hyscribe_config::Constants {
            media_trash: golden.ends_with("-media-trash"),
            ..hyscribe_config::Constants::default()
        };
        let site = Arc::new(Arc::into_inner(site).unwrap().with_constants(constants));
        let unattached = golden.ends_with("unattached");
        let parent = u64::from(!unattached);
        let trash = matches!(extras, Extras::Trashed | Extras::UsedTrashed);
        let attachments = async |conn: &mut hyscribe_db::Connection, writer: &Writer| {
            let ctx = hyscribe_write::posts::Context {
                user: 1,
                can_publish: true,
                home: b"http://127.0.0.1:8081".to_vec(),
                upload_host: b"127.0.0.1:8081".to_vec(),
                unfiltered_html: false,
                is_admin: false,
                constants: hyscribe_config::Constants::default(),
                now: now(),
            };
            let shown = |err: hyscribe_write::Error| format!("{err:?}");
            let mut write = writer
                .begin_on(conn)
                .await
                .map_err(|err| format!("{err:?}"))?;
            if taken_name {
                let named = (taken, parent, Some("taken-slug"));
                let first = oracle_attachment(&mut write, &ctx, named, Extras::None);
                first.await.map_err(shown)?;
            }
            let oracle = (id, parent, None);
            let second = oracle_attachment(&mut write, &ctx, oracle, extras);
            second.await.map_err(shown)?;
            if matches!(also, Also::Other | Also::EditRoot) {
                let other = oracle_attachment(&mut write, &ctx, (9302, parent, None), Extras::None);
                other.await.map_err(shown)?;
            }
            if matches!(also, Also::EditRoot) {
                let root = Value::Int(i64::try_from(id).unwrap());
                let key = "_wp_attachment_edit_root_id";
                let added = hyscribe_write::options::add_metadata(
                    &mut write,
                    hyscribe_write::options::Meta::Post,
                    9302,
                    key,
                    &root,
                    false,
                );
                added.await.map_err(|err| format!("{err:?}"))?;
            }
            if matches!(also, Also::Trashed) {
                let trashed = hyscribe_write::posts::wp_trash_post(&mut write, &ctx, id);
                trashed.await.map_err(shown)?;
            }
            write.commit().await.map_err(|err| format!("{err:?}"))?;
            let month = hyscribe_render::date::format_unix("Y/m", ctx.now, Zone::Utc);
            let url = format!("http://127.0.0.1:8081/wp-content/uploads/{month}/oracle.jpg");
            for (name, value) in also.options(&url) {
                let sql = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES (?, ?, 'auto') ON DUPLICATE KEY UPDATE option_value = VALUES(option_value)";
                let added = sqlx::query(sql)
                    .bind(name)
                    .bind(value)
                    .execute(&mut *conn)
                    .await;
                added.map_err(|err| format!("{err:?}"))?;
            }
            // PHP's constant gives the site the address its URLs are made from.
            if matches!(also, Also::Header(_) | Also::Background | Also::Last(..)) {
                let sql = "UPDATE wp_options SET option_value = 'http://127.0.0.1:8081' WHERE option_name = 'siteurl'";
                let moved = sqlx::query(sql).execute(&mut *conn).await;
                moved.map_err(|err| format!("{err:?}"))?;
            }
            if trash {
                let sql = "UPDATE wp_posts SET post_status = 'trash' WHERE ID = ?";
                let trashed = sqlx::query(sql).bind(id).execute(&mut *conn).await;
                trashed.map_err(|err| format!("{err:?}"))?;
            }
            Ok::<_, String>(())
        };
        let saves_writer = Writer::open(&saves(), Mode::Primary)
            .await
            .unwrap()
            .unwrap();
        let mut conn = saves_conn().await;
        attachments(&mut conn, &saves_writer).await.unwrap();
        let pending = planned(&site, method, &target, body).await;
        let setup = async |conn: &mut hyscribe_db::Connection| {
            let writer = Writer::open(&fixture_database(), Mode::Primary)
                .await
                .unwrap()
                .unwrap();
            attachments(conn, &writer).await
        };
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            let ctx = crate::rest::writes::context(&site, &pending.plan, now());
            let logo = matches!(also, Also::Last(_, true)).then_some("custom-logo");
            let theme = hyscribe_testkit::hooks::theme(logo);
            let write = acted(conn, &pending.plan, &ctx);
            match hyscribe_model::hooks::within(Some(theme), write).await {
                Outcome::Written(_) => {}
                Outcome::Deleted(deleted, files) => {
                    assert_eq!(deleted, id, "{golden}");
                    let own = |path: &str, within: &str| (path.into(), within.into());
                    let month = hyscribe_render::date::format_unix("Y/m", now(), Zone::Utc);
                    let names: Vec<(Vec<u8>, Vec<u8>)> = vec![
                        own(&format!("{month}/oracle-300x200.jpg"), &month),
                        own(&format!("{month}/oracle-150x150.jpg"), &month),
                        own(&format!("{month}/oracle-orig.jpg"), &month),
                        own(&format!("{month}/oracle.jpg"), ""),
                    ];
                    assert_eq!(files, names, "{golden}");
                }
                other => panic!("{golden}: {other:?}"),
            }
            Ok(())
        };
        let report = check_writes(&fixture_database(), golden, setup, action).await;
        report.unwrap();
    }
}

/// A themes read whose links name the global styles post writes the rows
/// PHP's does (`rest-themes-global-styles`), and nothing when a statement
/// fails part way.
#[tokio::test(flavor = "multi_thread")]
async fn a_themes_read_creates_the_styles_post_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let pending = planned(&site, "GET", "/?rest_route=/wp/v2/themes&status=active", "").await;
    let nothing = async |_: &mut hyscribe_db::Connection| Ok::<_, String>(());
    let action = async |conn: &mut hyscribe_db::Connection, ()| {
        let ctx = crate::rest::writes::context(&site, &pending.plan, now());
        let outcome = acted(conn, &pending.plan, &ctx).await;
        assert!(matches!(outcome, Outcome::Written(_)));
        Ok(())
    };
    let golden = "rest-themes-global-styles";
    let report = check_writes(&fixture_database(), golden, nothing, action).await;
    report.unwrap();
}

/// An attachment's delete planned while it was there and acted once it is
/// gone is refused as PHP's `wp_delete_post()` returning false is.
#[tokio::test(flavor = "multi_thread")]
async fn a_media_delete_of_a_gone_attachment_is_refused() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with(include_str!(
        "../../../../../reference/rest/media-writes.sql"
    ))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let target = "/?rest_route=/wp/v2/media/9301&force=true";
    let pending = planned(&site, "DELETE", target, "").await;
    // The fixture database has no such attachment.
    let ctx = crate::rest::writes::context(&site, &pending.plan, now());
    let fixture = Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let outcome = crate::rest::writes::act(
        fixture.begin().await,
        &pending.plan,
        (&ctx, &[], &[]),
        outbox(),
    )
    .await;
    assert_eq!(outcome.unwrap(), Outcome::Refused("rest_cannot_delete"));
}

/// The status and body of the administrator's `method target` sent to
/// `site` with their cookie.
async fn as_administrator(site: &Arc<Site>, method: &str, target: &str) -> (StatusCode, String) {
    let (cookie, nonce) = log_in_as(site, "admin", 1).await;
    let request = axum::http::Request::builder()
        .method(method)
        .uri(target)
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookie)
        .header("x-wp-nonce", nonce);
    let response = send(site, request, "").await;
    (response.status(), body(response).await)
}

/// A user deleted without an heir takes their media along, the files once
/// the rows are committed; on a site with no uploads folder the rows alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_delete_removes_their_media_s_files() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let state = include_str!("../../../../../reference/rest/media-writes.sql");
    let (sessions, uploads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let folder = uploads.path().join("2026/11");
    std::fs::create_dir_all(&folder).unwrap();
    let names = ["oracle-one.jpg", "oracle-one-300x200.jpg", "unrelated.jpg"];
    for name in names {
        std::fs::write(folder.join(name), name).unwrap();
    }
    for stored in [false, true] {
        fresh_with(state).await;
        sqlx::raw_sql("UPDATE wp_posts SET post_author = 702 WHERE ID = 9301")
            .execute(&mut saves_conn().await)
            .await
            .unwrap();
        let site = match stored {
            true => uploading(sessions.path(), uploads.path()).await,
            false => saves_site(sessions.path()).await,
        };
        let target = "/?rest_route=/wp/v2/users/702&force=true&reassign=false";
        let (status, text) = as_administrator(&site, "DELETE", target).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        assert_eq!(posts_with(9301).await, 0);
        assert_eq!(
            names.map(|name| folder.join(name).exists()),
            [!stored, !stored, true]
        );
    }
}

/// How many posts of `wordpress_saves` have the ID `id`.
async fn posts_with(id: u64) -> i64 {
    let sql = "SELECT COUNT(*) FROM wp_posts WHERE ID = ?";
    let count = sqlx::query_scalar::<_, i64>(sql).bind(id);
    count.fetch_one(&mut saves_conn().await).await.unwrap()
}

/// The rows of the menu item `id` in `wordpress_saves`: its post's title,
/// status, order and title attribute, its `_menu_item_*` meta and its menus.
async fn item_rows(id: u64) -> (String, Vec<(String, String)>, Vec<u64>) {
    let mut conn = saves_conn().await;
    let post = concat!(
        "SELECT CONCAT_WS('|', post_title, post_status, menu_order, post_excerpt, ",
        "post_content) FROM wp_posts WHERE ID = ?"
    );
    let post = sqlx::query_scalar::<_, Vec<u8>>(post).bind(id);
    let post = String::from_utf8(post.fetch_one(&mut conn).await.unwrap()).unwrap();
    let meta = concat!(
        "SELECT meta_key, CAST(meta_value AS BINARY) FROM wp_postmeta ",
        "WHERE post_id = ? ORDER BY meta_key"
    );
    let meta = sqlx::query_as::<_, (String, Vec<u8>)>(meta).bind(id);
    let meta = meta.fetch_all(&mut conn).await.unwrap();
    let meta = meta
        .into_iter()
        .map(|(key, value)| (key, String::from_utf8(value).unwrap()))
        .collect();
    let terms = "SELECT term_taxonomy_id FROM wp_term_relationships WHERE object_id = ?";
    let terms = sqlx::query_scalar::<_, u64>(terms).bind(id);
    (post, meta, terms.fetch_all(&mut conn).await.unwrap())
}

/// A classic menu's item is written as the Menus screen writes it: the same
/// rows a custom link has there, a menu that is none refused, an update
/// keeping what it is not given, and a delete only forced, which removes
/// the item with its meta.
#[tokio::test(flavor = "multi_thread")]
async fn menu_items_are_written_as_the_menus_screen_writes_them() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with(concat!(
        "INSERT INTO `wp_terms` VALUES (870,'Plain','plain',0);\n",
        "INSERT INTO `wp_term_taxonomy` VALUES (870,870,'nav_menu','',0,0);\n",
    ))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let items_left = || async {
        let sql = "SELECT COUNT(*) FROM wp_posts WHERE post_type = 'nav_menu_item'";
        let left = sqlx::query_scalar::<_, i64>(sql);
        left.fetch_one(&mut saves_conn().await).await.unwrap()
    };
    // A menu that is none is `invalid_menu_id`, before anything is written.
    let base = "/?rest_route=/wp/v2/menu-items&title=Home&url=http://example.org/";
    let (status, text) = as_administrator(&site, "POST", &format!("{base}&menus=999")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{text}");
    assert!(text.contains("invalid_menu_id"), "{text}");
    assert_eq!(items_left().await, 0);
    let create = format!("{base}&menus=870&target=_blank&attr_title=Tip");
    let (status, text) = as_administrator(&site, "POST", &create).await;
    assert_eq!(status, StatusCode::CREATED, "{text}");
    let id = "SELECT ID FROM wp_posts WHERE post_type = 'nav_menu_item'";
    let id = sqlx::query_scalar::<_, u64>(id);
    let id = id.fetch_one(&mut saves_conn().await).await.unwrap();
    let (post, meta, menus) = item_rows(id).await;
    assert_eq!(post, "Home|publish|1|Tip|");
    let meta: Vec<_> = meta.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let object_id = id.to_string();
    assert_eq!(
        meta,
        [
            ("_menu_item_classes", r#"a:1:{i:0;s:0:"";}"#),
            ("_menu_item_menu_item_parent", "0"),
            ("_menu_item_object", "custom"),
            ("_menu_item_object_id", object_id.as_str()),
            ("_menu_item_target", "_blank"),
            ("_menu_item_type", "custom"),
            ("_menu_item_url", "http://example.org/"),
            ("_menu_item_xfn", ""),
        ]
    );
    assert_eq!(menus, [870]);
    let title = r#""title":{"raw":"Home","rendered":"Home"}"#;
    assert!(text.contains(title), "{text}");
    // An update changes only what it is given, and keeps the menu.
    let update = format!("/?rest_route=/wp/v2/menu-items/{id}&title=Renamed");
    let (status, text) = as_administrator(&site, "POST", &update).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let (post, meta, menus) = item_rows(id).await;
    assert_eq!(post, "Renamed|publish|1|Tip|");
    assert_eq!(menus, [870]);
    assert!(meta.contains(&("_menu_item_target".into(), "_blank".into())));
    assert!(meta.contains(&("_menu_item_url".into(), "http://example.org/".into())));
    // A statement that fails part way leaves the item as it was.
    let again = format!("/?rest_route=/wp/v2/menu-items/{id}&title=Again");
    let pending = planned(&site, "POST", &again, "").await;
    let ctx = crate::rest::writes::context(&site, &pending.plan, now());
    let outcome = acted(&mut saves_conn().await, &pending.plan, &ctx).await;
    assert!(matches!(outcome, Outcome::Written(written) if written == id));
    assert_eq!(item_rows(id).await.0, "Again|publish|1|Tip|");
    // A description `wpdb` refuses is the write's last error, and no item is
    // made.
    let mut refused = pending.plan.clone();
    refused.write = hyscribe_rest::Write::MenuItem(Box::new(hyscribe_rest::MenuSave {
        menu: 870,
        kind: b"custom".to_vec(),
        title: b"Bad".to_vec(),
        url: b"http://example.org/".to_vec(),
        description: b"x\xffy".to_vec(),
        ..hyscribe_rest::MenuSave::default()
    }));
    let outcome = acted(&mut saves_conn().await, &refused, &ctx).await;
    let said = "WordPress database error: Processing the value for the following field failed: \
                post_content. The supplied value may be too long or contains invalid data.";
    assert!(
        matches!(&outcome, Outcome::InvalidText(last_error) if last_error == said),
        "{outcome:?}"
    );
    assert_eq!(items_left().await, 1);
    // An item stored first, without a position, is written at 1, and classes
    // stored as no array are kept as their text.
    for sql in [
        "UPDATE wp_posts SET menu_order = 0 WHERE post_type = 'nav_menu_item'",
        "UPDATE wp_postmeta SET meta_value = 'plain' WHERE meta_key = '_menu_item_classes'",
    ] {
        let conn = &mut saves_conn().await;
        sqlx::raw_sql(sql).execute(conn).await.unwrap();
    }
    hyscribe_db::cache::flush(&saves());
    let pending = planned(&site, "POST", &again, "").await;
    let hyscribe_rest::Write::MenuItem(save) = &pending.plan.write else {
        panic!("not a menu item's write")
    };
    assert_eq!((save.position, save.classes.as_slice()), (1, &b"plain"[..]));
    // Menu items have no Trash.
    let delete = format!("/?rest_route=/wp/v2/menu-items/{id}");
    let (status, text) = as_administrator(&site, "DELETE", &delete).await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{text}");
    assert!(text.contains("rest_trash_not_supported"), "{text}");
    assert_eq!(items_left().await, 1);
    let stale = planned(&site, "POST", &again, "").await;
    let forced = format!("{delete}&force=true");
    let (status, text) = as_administrator(&site, "DELETE", &forced).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(
        text.starts_with(r#"{"deleted":true,"previous":{"#),
        "{text}"
    );
    assert_eq!(items_left().await, 0);
    let left = "SELECT COUNT(*) FROM wp_postmeta WHERE post_id = ?";
    let left = sqlx::query_scalar::<_, i64>(left).bind(id);
    assert_eq!(left.fetch_one(&mut saves_conn().await).await.unwrap(), 0);
    // An update planned before the item went is refused as no item's.
    let ctx = crate::rest::writes::context(&site, &stale.plan, now());
    let outcome = acted(&mut saves_conn().await, &stale.plan, &ctx).await;
    let code = "update_nav_menu_item_failed";
    assert!(matches!(outcome, Outcome::Failed(refused, _, 400) if refused == code));
    assert_eq!(items_left().await, 0);
}

/// A comment said twice is refused as `comment_duplicate` with a 409, as
/// the comments controller answers `wp_allow_comment()`'s error.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_said_twice_is_a_conflict() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let create = "/?rest_route=/wp/v2/comments&post=1&content=Said%20twice";
    let (status, text) = as_administrator(&site, "POST", create).await;
    assert_eq!(status, StatusCode::CREATED, "{text}");
    let (status, text) = as_administrator(&site, "POST", create).await;
    assert_eq!(status, StatusCode::CONFLICT, "{text}");
    assert!(text.contains("\"code\":\"comment_duplicate\""), "{text}");
}

/// A duplicate or a flood keeps the message its filter gave, a duplicate
/// with a 409 and a flood with a 400, as the comments controller answers
/// the `WP_Error` of `wp_allow_comment()`.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_comment_keeps_its_filtered_message() {
    use hyscribe_phpser::Value;
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let body = r#"{"post":1,"content":"Filtered"}"#;
    let pending = planned(&site, "POST", "/?rest_route=/wp/v2/comments", body).await;
    let ctx = crate::rest::writes::context(&site, &pending.plan, now());
    let text = |said: &str| Value::String(said.as_bytes().to_vec());
    let cases = [
        (
            [
                ("duplicate_comment_id", Value::Int(1)),
                ("comment_duplicate_message", text("Again")),
            ],
            Outcome::Failed("comment_duplicate", "Again".into(), 409),
        ),
        (
            [
                ("wp_is_comment_flood", Value::Bool(true)),
                ("comment_flood_message", text("Wait")),
            ],
            Outcome::Failed("comment_flood", "Wait".into(), 400),
        ),
    ];
    for (answers, refused) in cases {
        let hooks: Arc<dyn hyscribe_model::hooks::Dispatch> =
            hyscribe_testkit::hooks::Recorder::new(&answers, &[]);
        let mut conn = saves_conn().await;
        let outcome = acted(&mut conn, &pending.plan, &ctx);
        let outcome = hyscribe_model::hooks::within(Some(hooks), outcome).await;
        assert_eq!(outcome, refused);
        let Outcome::Failed(code, message, status) = refused.clone() else {
            panic!("not refused")
        };
        let asked = ("POST", "/?rest_route=/wp/v2/comments", body);
        let (got, text) = answered(&site, asked, refused).await;
        assert_eq!(got, status);
        let said = format!(r#"{{"code":"{code}","message":"{message}""#);
        assert!(text.starts_with(&said), "{text}");
    }
    let sql = "SELECT COUNT(*) FROM wp_comments WHERE comment_content = 'Filtered'";
    let count = sqlx::query_scalar::<_, i64>(sql);
    assert_eq!(count.fetch_one(&mut saves_conn().await).await.unwrap(), 0);
}

/// A media delete's files go once its rows are committed, those of the
/// attachment and not a link out of its folder or another file; without an
/// uploads folder it is not ported and writes nothing; and with MEDIA_TRASH
/// on, only a forced one deletes.
#[tokio::test(flavor = "multi_thread")]
async fn a_media_delete_removes_its_files_once_it_commits() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let state = include_str!("../../../../../reference/rest/media-writes.sql");
    fresh_with(state).await;
    let (sessions, uploads, outside) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let folder = uploads.path().join("2026/11");
    std::fs::create_dir_all(&folder).unwrap();
    let names = [
        "oracle-one.jpg",
        "oracle-one-300x200.jpg",
        "oracle-one-orig.jpg",
        "unrelated.jpg",
    ];
    for name in names {
        std::fs::write(folder.join(name), name).unwrap();
    }
    // The 150 by 150 size is a link to a file outside the uploads.
    std::fs::write(outside.path().join("kept.jpg"), "kept").unwrap();
    let link = folder.join("oracle-one-150x150.jpg");
    symlink(outside.path().join("kept.jpg"), &link).unwrap();
    let target = "/?rest_route=/wp/v2/media/9301&force=true";
    // No uploads folder: not ported, and nothing written.
    let plain = saves_site(sessions.path()).await;
    let (status, text) = as_administrator(&plain, "DELETE", target).await;
    assert_eq!((status, text.as_str()), (StatusCode::NOT_IMPLEMENTED, ""));
    assert_eq!(posts_with(9301).await, 1);
    assert!(folder.join("oracle-one.jpg").exists());
    // MEDIA_TRASH on: a delete that is not forced moves it to the trash and
    // leaves its files.
    let site = uploading(sessions.path(), uploads.path()).await;
    let constants = hyscribe_config::Constants {
        media_trash: true,
        ..hyscribe_config::Constants::default()
    };
    let trashing = Arc::new(Arc::into_inner(site).unwrap().with_constants(constants));
    let unforced = "/?rest_route=/wp/v2/media/9301";
    let (status, _) = as_administrator(&trashing, "DELETE", unforced).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(posts_with(9301).await, 1);
    assert!(folder.join("oracle-one.jpg").exists());
    // Forced, it deletes the rows and then the files.
    let site = uploading(sessions.path(), uploads.path()).await;
    // With MEDIA_TRASH off, an unforced delete is PHP's own refusal.
    let (status, text) = as_administrator(&site, "DELETE", unforced).await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    assert!(text.contains("rest_trash_not_supported"), "{text}");
    assert_eq!(posts_with(9301).await, 1);
    assert_eq!(
        as_administrator(&site, "DELETE", target).await.0,
        StatusCode::OK
    );
    assert_eq!(posts_with(9301).await, 0);
    for name in &names[..3] {
        assert!(!folder.join(name).exists(), "{name}");
    }
    assert!(folder.join("unrelated.jpg").exists());
    assert!(link.is_symlink() && outside.path().join("kept.jpg").exists());
}

/// PHP's answers to batches (`reference/rest/batch.list`) as a visitor, an
/// author and the administrator, their writes made one after the other,
/// those flagged `refused` answered 501; `hyscribe-rest` replays every role.
#[tokio::test(flavor = "multi_thread")]
async fn batches_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/batch.tsv");
    let who = ["visitor\t", "author\t", "administrator\t"];
    let golden: Vec<&str> = golden
        .lines()
        .filter(|line| who.iter().any(|who| line.starts_with(who)))
        .collect();
    // The menu items' create the golden marks `refused` is ported now: it
    // is answered as PHP answers it.
    let golden = golden.join("\n").replace("refused", "ported");
    assert_eq!(writes_match_php(&golden, "", &[]).await, (3 * 28, 0));
}

/// The default install's sidebars and widgets, which PHP stores as it reads
/// them for one who may, are read as PHP answers them where the site has a
/// writer; without one they answer 501, as the golden's `refused` says.
#[tokio::test(flavor = "multi_thread")]
async fn default_widgets_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/widgets-default.tsv");
    let golden = golden.replace("refused", "stored");
    assert_eq!(writes_match_php(&golden, "", &[]).await, (6 * 6, 0));
}

/// The cases of `golden`, recorded over `state`, sent over HTTP as each
/// identity: how many there are and how many answered 501, as those
/// flagged `refused` and the bodies of `unported` must, to the identities
/// listed with them or to all for none; a body may have the request's target before it.
async fn writes_match_php(
    golden: &str,
    state: &str,
    unported: &[(&str, &[&str])],
) -> (usize, usize) {
    answers_match_php(golden, state, unported, None).await
}

/// [`writes_match_php`] over a site with `constants`.
async fn writes_with(
    golden: &str,
    state: &str,
    constants: hyscribe_config::Constants,
) -> (usize, usize) {
    answers_from(golden, state, &[], (None, constants, None)).await
}

/// [`writes_match_php`] over the Theme Test Data when `ttd` is its dump,
/// whose golden holds the bodies' hashes.
async fn answers_match_php(
    golden: &str,
    state: &str,
    unported: &[(&str, &[&str])],
    ttd: Option<&str>,
) -> (usize, usize) {
    answers_from(
        golden,
        state,
        unported,
        (ttd, hyscribe_config::Constants::default(), None),
    )
    .await
}

/// [`answers_match_php`] over a site with `constants` and the extensions
/// installed in `plugins`.
pub(super) async fn answers_from(
    golden: &str,
    state: &str,
    unported: &[(&str, &[&str])],
    (ttd, constants, plugins): (
        Option<&str>,
        hyscribe_config::Constants,
        Option<&std::path::Path>,
    ),
) -> (usize, usize) {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let load = async || match ttd {
        Some(dump) => loaded_ttd(dump, state).await,
        None => fresh_with(state).await,
    };
    load().await;
    let dir = tempfile::tempdir().unwrap();
    let uploads = tempfile::tempdir().unwrap();
    // One runtime for every case: each site made anew would compile the
    // extensions again.
    let runtime = plugins.map(|plugins| Arc::new(hyscribe_ext::Runtime::new(plugins, plugins)));
    let site_of = async || {
        let site = uploading(dir.path(), uploads.path()).await;
        let site = Arc::into_inner(site).unwrap().with_constants(constants);
        Arc::new(match &runtime {
            Some(runtime) => site.with_shared_runtime(Arc::clone(runtime)),
            None => site,
        })
    };
    let mut site = site_of().await;
    let mut logins = Vec::new();
    for (who, login, id) in [
        ("administrator", "admin", 1),
        ("editor", "editor", 701),
        ("author", "author", 702),
        ("contributor", "contributor", 703),
        ("subscriber", "subscriber", 704),
    ] {
        let (cookie, nonce) = log_in_as(&site, login, id).await;
        let masks = sent_nonces(&site, id, &cookie, &nonce).await;
        logins.push((who, (cookie, nonce), masks));
    }
    let visitor = Vec::new();
    let cases = rest_cases(golden);
    let mut refused = 0;
    for case in &cases {
        let sent = String::from_utf8(case.sent.clone()).unwrap();
        // The oracle filters the option, which the writes read stored.
        let pretty = case.flag("pretty");
        if pretty {
            let structure = "UPDATE wp_options SET option_value = '/%postname%/' WHERE option_name = 'permalink_structure'";
            let mut conn = saves_conn().await;
            sqlx::query(structure).execute(&mut conn).await.unwrap();
            hyscribe_db::cache::flush(&saves());
            site = site_of().await;
        }
        let mut request = axum::http::Request::builder()
            .method(case.method.as_str())
            .uri(case.target.as_str())
            .header(header::HOST, "127.0.0.1:8081")
            // PHP's requests come from 127.0.0.1, as the oracle's plugin says.
            .extension(crate::Peer([127, 0, 0, 1].into()));
        let login = logins.iter().find(|(who, ..)| *who == case.who);
        let masks = match login {
            Some((_, (cookie, nonce), masks)) => {
                request = request
                    .header(header::COOKIE, cookie)
                    .header("x-wp-nonce", nonce);
                masks
            }
            None => &visitor,
        };
        for (flag, kind) in [
            ("json", "application/json"),
            ("form", "application/x-www-form-urlencoded"),
        ] {
            if case.flag(flag) {
                request = request.header(header::CONTENT_TYPE, kind);
            }
        }
        for (flag, method) in [("override", "DELETE"), ("put", "PUT")] {
            if case.flag(flag) {
                request = request.header("x-http-method-override", method);
            }
        }
        let start = now();
        let response = match plugins {
            // The extensions run on the requests of the site served live.
            Some(_) => {
                let request = request.body(Body::from(sent.clone())).unwrap();
                let live = crate::live(Arc::clone(&site));
                live.oneshot(request).await.unwrap()
            }
            None => send(&site, request, &sent).await,
        };
        let what = format!("{} {} {} {sent}", case.who, case.method, case.target);
        // A body alone, or with the target of the request before it.
        let with_target = format!("{} {sent}", case.target);
        let unported = unported.iter().any(|(body, whos)| {
            (*body == sent || *body == with_target)
                && (whos.is_empty() || whos.contains(&case.who.as_str()))
        });
        if case.flag("refused") || unported {
            assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{what}");
            refused += 1;
            // A write rolled back has still used the ID it took.
            if plugins.is_some() {
                load().await;
                site = site_of().await;
            }
            continue;
        }
        let status = response.status();
        assert_eq!(status.as_u16(), case.status, "{what}");
        // A deliberate difference: a low role is shown less than PHP shows
        // it (`RestCase::kept_private`), so only the status is PHP's.
        if case.kept_private() {
            continue;
        }
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(kept(response.headers(), masks), php, "{what}");
        let ours = unnonced(&body(response).await, masks);
        let ours = logout_masked(&preview_masked(&now_masked(&ours, (start, now()))));
        let ours = links_as_php(ours);
        let php = String::from_utf8_lossy(&case.body).replace(CREDIT[0], CREDIT[1]);
        let ours = match ttd.is_some() || case.flag("hash") {
            true => Sha256::digest(ours.replace(CREDIT[1], CREDIT[0]))
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            false => ours,
        };
        let at = ours
            .bytes()
            .zip(php.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let from = at.saturating_sub(80);
        assert_eq!(ours.get(from..), php.get(from..), "{what}");
        // Connections opened before the tables were loaded again can
        // refuse them (1412), so the site connects afresh too. A `meta`
        // PHP refuses answers an error once the user is written.
        let meta_refused = sent.contains(r#""meta":"#);
        let caches = case.flag("caches");
        if (status.is_success() || meta_refused || pretty) && !caches {
            load().await;
            site = site_of().await;
        }
    }
    (cases.len(), refused)
}

/// The writes of the posts of an extension's types, their revisions and
/// autosaves, answer as PHP's (`reference/rest/own-post-writes.list`) with the
/// test extension running: the editor holds none of the types' capabilities,
/// user 703 the tickets' alone, and the author those of their own tickets.
#[tokio::test(flavor = "multi_thread")]
async fn own_post_writes_are_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/own-post-writes.tsv");
    let state = include_str!("../../../../../reference/rest/own-post-writes.sql");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    // `POST /wp/v2/ext_closed` was recorded as `refused` before an extension's
    // types took core's categories; the golden holds PHP's full answer for it.
    let golden = golden.replace("\tjson,restore,refused\t", "\tjson,restore\t");
    let answered = answers_from(&golden, state, &[], over).await;
    assert_eq!(answered, (6 * 74, 6));
}

/// The terms of the taxonomies the test extension registers, read, written and
/// embedded in its posts, answer as PHP's (`reference/rest/own-terms.list`): the
/// kinds with core's capabilities, the labels with their own, and a taxonomy
/// not in REST with no route.
#[tokio::test(flavor = "multi_thread")]
async fn own_terms_are_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/own-terms.tsv");
    let state = include_str!("../../../../../reference/rest/own-terms.sql");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 96, 0));
}

/// The taxonomies an extension registers for posts and pages, in their fields,
/// links, filters, descriptions and saves (`reference/rest/core-taxes.list`).
#[tokio::test(flavor = "multi_thread")]
async fn taxonomies_on_core_s_types_are_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/core-taxes.tsv");
    let state = include_str!("../../../../../reference/rest/core-taxes.sql");
    let plugins = tempfile::tempdir().unwrap();
    let manifest = crate::admin::saves::plugins::tests::classic::core_types();
    crate::extensions::tests::install_as(plugins.path(), &manifest);
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 59, 0));
}

/// Posts, pages and an extension's posts are listed by the terms under
/// others, by every term and by either of several as PHP lists them
/// (`reference/rest/term-filters.list`).
#[tokio::test(flavor = "multi_thread")]
async fn posts_are_filtered_by_terms_as_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/term-filters.tsv");
    let state = include_str!("../../../../../reference/rest/term-filters.sql");
    let plugins = tempfile::tempdir().unwrap();
    let manifest = crate::admin::saves::plugins::tests::classic::core_types();
    crate::extensions::tests::install_as(plugins.path(), &manifest);
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 65, 0));
}

/// Types and taxonomies the test extension registers twice, past the filters
/// of their arguments and of the routes of their items, answer as PHP's
/// (`reference/rest/own-again.list`).
#[tokio::test(flavor = "multi_thread")]
async fn own_types_registered_again_are_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/own-again.tsv");
    let state = include_str!("../../../../../reference/rest/own-again.sql");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 34, 0));
}

/// What the editor of an extension's types asks before it opens, as
/// `reference/rest/own-editor.list` records it: the descriptions of their
/// routes and taxonomies, their templates, views, actions and fields.
#[tokio::test(flavor = "multi_thread")]
async fn own_routes_are_described_as_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/own-editor.tsv");
    let state = include_str!("../../../../../reference/rest/own-editor.sql");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 27, 0));
}

/// The block patterns and categories the extension registers and takes out
/// on `init`, on the REST API and where a page and a template part name them
/// (`reference/rest/own-patterns.list`).
#[tokio::test(flavor = "multi_thread")]
async fn own_block_patterns_are_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/own-patterns.tsv");
    let state = include_str!("../../../../../reference/rest/own-patterns.sql");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 5, 0));
}

/// The variations of core's blocks for the extension's post types and
/// taxonomies (`reference/rest/own-variations.list`).
#[tokio::test(flavor = "multi_thread")]
async fn own_types_have_variations_as_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/own-variations.tsv");
    let state = include_str!("../../../../../reference/rest/own-variations.sql");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 4, 0));
}

/// The meta the test extension registers for its tickets, written over REST
/// (`reference/rest/own-meta.list`): what PHP takes, what it refuses once the
/// post is written, and what it makes of rows whose value is NULL.
#[tokio::test(flavor = "multi_thread")]
async fn own_meta_is_written_as_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/own-meta.tsv");
    let state = include_str!("../../../../../reference/rest/own-meta.sql");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 58, 0));
}

/// The user meta the test extension registers in its `ext_user_meta` state is
/// what the users' routes are given, and none of it reaches the posts'.
#[tokio::test(flavor = "multi_thread")]
async fn the_users_routes_are_given_the_user_meta_extensions_registered() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = r#"a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}"#;
    fresh_with(&format!(
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_user_meta', '1', 'on');\n\
         UPDATE wp_options SET option_value = '{active}' WHERE option_name = 'active_plugins';"
    ))
    .await;
    let plugins = crate::admin::saves::plugins::tests::approved();
    let (dir, uploads) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let site = Arc::into_inner(uploading(dir.path(), uploads.path()).await).unwrap();
    let runtime = hyscribe_ext::Runtime::new(plugins.path(), plugins.path());
    let mut site = site.with_runtime(runtime);
    site.running = crate::extensions::request(&site, "/");
    assert!(site.running.is_some());
    let site = Arc::new(site);
    let (handle, read) = (Handle::current(), Arc::clone(&site));
    let kept = tokio::task::spawn_blocking(move || {
        let rest = Rest::new(LoginReads::new(&read, handle, now()), &read, 0, None);
        let rest: &dyn hyscribe_rest::Site = &rest;
        (rest.registered_user_meta(), rest.registered_meta())
    })
    .await
    .unwrap();
    let (users, posts) = kept;
    let keys: Vec<_> = users.iter().map(|meta| meta.key.as_str()).collect();
    assert_eq!(keys, ["_ext_bio"]);
    assert_eq!(users[0].subtype, "");
    assert!(posts.iter().all(|meta| meta.key != "_ext_bio"));
    // A write that names it is not ported, for a new user and a stored one.
    let new = r#"{"username":"nick","email":"nick@example.test","password":"pw","meta":{"_ext_bio":"Ada"}}"#;
    for (method, target, body) in [
        ("POST", "/?rest_route=/wp/v2/users", new),
        (
            "PUT",
            "/?rest_route=/wp/v2/users/1",
            r#"{"meta":{"_ext_bio":"Ada"}}"#,
        ),
    ] {
        let status = as_admin(
            &site,
            (method, target, body),
            (b"", None),
            |rest, request| {
                let answered = hyscribe_rest::answer(rest, request).served();
                answered.map(|served| served.status)
            },
        );
        assert_eq!(status.await, Some(501), "{method}");
    }
}

/// Core's meta whose value is NULL, read and written over
/// (`reference/rest/null-meta.list`).
#[tokio::test(flavor = "multi_thread")]
async fn null_meta_is_shown_and_written_as_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/null-meta.tsv");
    let state = include_str!("../../../../../reference/rest/null-meta.sql");
    let answered = writes_match_php(golden, state, &[]).await;
    assert_eq!(answered, (6 * 26, 0));
}

/// The scheduled tickets of the test extension, and its type with core's
/// categories (`reference/rest/own-more.list`).
#[tokio::test(flavor = "multi_thread")]
async fn own_scheduled_and_filed_posts_are_php_s() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/own-more.tsv");
    let state = include_str!("../../../../../reference/rest/own-more.sql");
    let plugins = crate::admin::saves::plugins::tests::approved();
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 23, 0));
}

/// The posts of taxonomies with a default term, which a published one with no
/// other gets, and the terms themselves (`reference/rest/default-terms.list`).
#[tokio::test(flavor = "multi_thread")]
async fn posts_get_the_default_terms_php_gives() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/default-terms.tsv");
    let state = include_str!("../../../../../reference/rest/default-terms.sql");
    let plugins = tempfile::tempdir().unwrap();
    let manifest = crate::admin::saves::plugins::tests::classic::core_types();
    crate::extensions::tests::install_as(plugins.path(), &manifest);
    let constants = hyscribe_config::Constants::default();
    let over = (None, constants, Some(plugins.path()));
    let answered = answers_from(golden, state, &[], over).await;
    assert_eq!(answered, (6 * 26, 0));
}

/// A ticket of the test extension, 970, which each write of
/// `reference/writes/actions-rest-own.php` starts from or beside, is written
/// row for row as PHP writes it, and nothing when a statement fails part way.
#[tokio::test(flavor = "multi_thread")]
async fn own_posts_are_written_as_php_s() {
    use hyscribe_rest::Write as Planned;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let target = "/?rest_route=/wp/v2/posts";
    let mut pending = planned(&site, "POST", target, r#"{"title":"x"}"#).await;
    let text = |text: &str| Some(text.as_bytes().to_vec());
    let save = |id: u64| Save {
        id,
        post_type: "ext_ticket".into(),
        ..Save::default()
    };
    let red = || vec![("ext_ticket_kind", vec![2])];
    let notes = || vec![("footnotes", Value::String(b"[]".to_vec()))];
    let saved = |save: Save| Planned::Save(Box::new(save));
    let edited = || Save {
        title: text("Autosaved"),
        content: text("Its content, later."),
        ..save(970)
    };
    let writes = [
        (
            "rest-own-create",
            "publish",
            saved(Save {
                title: text("A REST ticket"),
                content: text("Its text."),
                excerpt: text("Short"),
                status: Some("publish".into()),
                comment_status: Some("closed".into()),
                date: Some(("2026-01-02 03:04:05".into(), "2026-01-02 03:04:05".into())),
                edit_date: true,
                registered_terms: red(),
                meta: notes(),
                ..save(0)
            }),
        ),
        (
            "rest-own-create-draft",
            "publish",
            saved(Save {
                title: text("A REST draft"),
                slug: text("a-ext_ticket"),
                ..save(0)
            }),
        ),
        (
            "rest-own-create-private",
            "publish",
            saved(Save {
                title: text("A private ticket"),
                status: Some("private".into()),
                ..save(0)
            }),
        ),
        (
            "rest-own-update",
            "publish",
            saved(Save {
                title: text("Renamed"),
                registered_terms: vec![("ext_ticket_kind", Vec::new())],
                ..save(970)
            }),
        ),
        (
            "rest-own-update-meta",
            "publish",
            saved(Save {
                content: text("Noted."),
                meta: notes(),
                ..save(970)
            }),
        ),
        (
            "rest-own-publish",
            "draft",
            saved(Save {
                status: Some("publish".into()),
                ..save(970)
            }),
        ),
        (
            "rest-own-schedule",
            "draft",
            saved(Save {
                status: Some("publish".into()),
                date: Some(("2030-01-02 03:04:05".into(), "2030-01-02 03:04:05".into())),
                edit_date: true,
                ..save(970)
            }),
        ),
        (
            "rest-own-create-data",
            "publish",
            saved(Save {
                title: text("A \"REST\" draft"),
                ..save(0)
            }),
        ),
        (
            "rest-own-update-data",
            "publish",
            saved(Save {
                title: text("Renamed"),
                ..save(970)
            }),
        ),
        (
            "rest-own-meta-data",
            "publish",
            saved(Save {
                content: text("Noted."),
                meta: notes(),
                ..save(970)
            }),
        ),
        ("rest-own-trash-data", "publish", Planned::Trash(970)),
        ("rest-own-trash", "publish", Planned::Trash(970)),
        ("rest-own-delete", "publish", Planned::Delete(970)),
        (
            "rest-own-autosave",
            "publish",
            Planned::Autosave(Box::new(edited())),
        ),
        (
            "rest-own-autosave-draft",
            "draft",
            Planned::Autosave(Box::new(edited())),
        ),
    ];
    let writer = Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let types = crate::admin::saves::tests::types::registered();
    let ticket = types.into_iter().find(|own| own.name == "ext_ticket");
    let ticket = crate::rest::writes::taken(&ticket.unwrap());
    let own = [("ext_ticket".to_string(), ticket)];
    for (golden, status, write) in writes {
        pending.plan.write = write;
        let setup = async |conn: &mut hyscribe_db::Connection| {
            let posts = [(970, "ext_ticket", status)];
            let kinds = [(970, "Red")];
            crate::admin::saves::posts::tests::own_posts(&writer, conn, (&posts, &kinds)).await
        };
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            let mut plan = pending.plan.clone();
            if let Planned::Save(save) = &mut plan.write {
                for (_, terms) in save.registered_terms.iter_mut() {
                    let red = "SELECT term_id FROM wp_terms WHERE name = 'Red'";
                    let red: u64 = sqlx::query_scalar(red).fetch_one(&mut *conn).await.unwrap();
                    terms.iter_mut().for_each(|term| *term = red);
                }
            }
            let ctx = crate::rest::writes::context(&site, &plan, now());
            // Its counts read the types the extension registered.
            let marks = match golden.ends_with("-data") {
                true => marks(),
                false => crate::admin::saves::tests::types::request(),
            };
            let outcome = acted_with(conn, &plan, (&ctx, &own, &[]));
            let outcome = hyscribe_model::hooks::within(Some(marks), outcome).await;
            assert!(matches!(outcome, Outcome::Written(_)), "{golden}");
            Ok(())
        };
        let report = check_writes(&fixture_database(), golden, setup, action).await;
        report.unwrap_or_else(|err| panic!("{golden}: {err}"));
    }
}

/// `target` asked of `site` by user 1 with the JSON `body`, from the
/// address and user agent of `client`: what `then` makes of the request.
async fn as_admin<T: Send + 'static>(
    site: &Arc<Site>,
    asked: (&'static str, &str, &str),
    client: (&'static [u8], Option<&'static [u8]>),
    then: impl FnOnce(&Rest, &hyscribe_rest::Request) -> T + Send + 'static,
) -> T {
    as_user(site, 1, asked, client, then).await
}

/// [`as_admin`], asked by the user `user`.
async fn as_user<T: Send + 'static>(
    site: &Arc<Site>,
    user: u64,
    (method, target, body): (&'static str, &str, &str),
    client: (&'static [u8], Option<&'static [u8]>),
    then: impl FnOnce(&Rest, &hyscribe_rest::Request) -> T + Send + 'static,
) -> T {
    let (site, handle) = (Arc::clone(site), Handle::current());
    let (target, body) = (target.to_string(), body.to_string());
    tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, handle, now());
        reads.act_as(user, Vec::new());
        let nonce = reads.nonce("wp_rest");
        let rest = Rest::new(reads, &site, user, None);
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        let get = parse_str(query.as_bytes()).as_array().unwrap().to_vec();
        let route = hyscribe_phpser::lookup(&get, "rest_route")
            .unwrap()
            .to_php_string();
        let request = hyscribe_rest::Request {
            method,
            route: &route,
            uri: path.as_bytes(),
            get: &get,
            post: &[],
            cookie_user: user,
            origin: None,
            nonce: Some(nonce.as_bytes()),
            own_nonce: None,
            host: None,
            now: 0,
            client: None,
            remote_addr: client.0,
            postpass: None,
            user_agent: client.1,
            method_override: None,
            content_type: Some(b"application/json"),
            body: body.as_bytes(),
        };
        then(&rest, &request)
    })
    .await
    .unwrap()
}

/// `target` asked of `site` by user 1 with the JSON `body`, past its
/// checks: the write it plans.
pub(super) async fn planned(
    site: &Arc<Site>,
    method: &'static str,
    target: &str,
    body: &str,
) -> Pending {
    let then = |rest: &Rest, request: &hyscribe_rest::Request| match hyscribe_rest::answer(
        rest, request,
    ) {
        hyscribe_rest::Answer::Write(pending) => *pending,
        hyscribe_rest::Answer::Served(served) | hyscribe_rest::Answer::Fatal(served) => {
            let body = String::from_utf8_lossy(&served.body);
            let route = String::from_utf8_lossy(request.route);
            panic!("{} {route}: {body}", served.status)
        }
    };
    as_admin(site, (method, target, body), (b"", None), then).await
}

/// The answer to `target` asked as [`planned`] once the write came to
/// `outcome`: its status and body.
async fn answered(
    site: &Arc<Site>,
    asked: (&'static str, &str, &str),
    outcome: Outcome,
) -> (u16, String) {
    let then = move |rest: &Rest, request: &hyscribe_rest::Request| {
        let hyscribe_rest::Answer::Write(pending) = hyscribe_rest::answer(rest, request) else {
            panic!("served at once")
        };
        let served = hyscribe_rest::written(rest, request, *pending, outcome)
            .served()
            .unwrap();
        (served.status, String::from_utf8(served.body).unwrap())
    };
    as_admin(site, asked, (b"", None), then).await
}

/// What `plan` writes on `conn`, once each statement budget short of it
/// has failed and rolled back.
async fn acted(
    conn: &mut hyscribe_db::Connection,
    plan: &Plan,
    ctx: &hyscribe_write::posts::Context,
) -> Outcome {
    acted_with(conn, plan, (ctx, &[], &[])).await
}

/// [`acted`] with the extensions' post types `acting` holds.
async fn acted_with(
    conn: &mut hyscribe_db::Connection,
    plan: &Plan,
    acting: crate::rest::writes::Acting<'_>,
) -> Outcome {
    let fixture = fixture_database();
    let writer = Writer::open(&fixture, Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut budget = 0;
    loop {
        let mut write = writer.begin_on(conn).await;
        if let Ok(write) = &mut write {
            write.fail_after(budget);
        }
        match crate::rest::writes::act(write, plan, acting, outbox()).await {
            Err(hyscribe_write::Error::Db(err)) if err.to_string().contains("budget is spent") => {
                budget += 1;
            }
            outcome => return outcome.unwrap(),
        }
    }
}

/// Each write leaves the rows PHP's leaves (`reference/writes/actions-rest.php`),
/// and nothing when a statement fails part way.
#[tokio::test(flavor = "multi_thread")]
async fn post_writes_are_php_s() {
    // The editor's saves write the same rows of the fixture.
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let writes = [
        (
            "rest-posts-create",
            "POST",
            "/?rest_route=/wp/v2/posts",
            r#"{"title":"<b>Bold</b> <script>x()</script>title","content":"<p onclick=\"y()\">Para</p><script>bad()</script>","excerpt":"<em>Kept</em><iframe src=\"https://example.test/\"></iframe>","status":"publish","slug":"rest slug","comment_status":"closed","ping_status":"closed","categories":[1],"tags":[],"date":"2026-01-02T03:04:05","featured_media":0,"template":""}"#,
        ),
        (
            "rest-posts-create-draft",
            "POST",
            "/?rest_route=/wp/v2/posts",
            r#"{"title":"A REST draft","status":"draft","slug":"hello-world"}"#,
        ),
        (
            "rest-pages-create",
            "POST",
            "/?rest_route=/wp/v2/pages",
            r#"{"title":"A REST page","content":"<!-- wp:template-part {\"slug\":\"header\"} /-->","parent":2,"menu_order":3,"status":"publish"}"#,
        ),
        (
            "rest-posts-update",
            "POST",
            "/?rest_route=/wp/v2/posts/1",
            r#"{"title":"Hello again","content":"<!-- wp:paragraph -->\n<p>Changed</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:core/template-part {\"slug\":\"footer\"}   /-->","sticky":true,"categories":[1,999],"tags":[],"date_gmt":"2026-02-03T04:05:06Z"}"#,
        ),
        (
            "rest-posts-update-draft",
            "PATCH",
            "/?rest_route=/wp/v2/posts/1",
            r#"{"status":"draft","slug":"sample-page","date":null}"#,
        ),
        (
            "rest-pages-update",
            "PUT",
            "/?rest_route=/wp/v2/pages/2",
            r#"{"title":"Sample renamed","parent":0,"menu_order":5,"status":"private","password":"dropped","featured_media":1}"#,
        ),
        (
            "rest-posts-trash",
            "DELETE",
            "/?rest_route=/wp/v2/posts/1",
            "",
        ),
        (
            "rest-posts-delete",
            "DELETE",
            "/?rest_route=/wp/v2/posts/1&force=true",
            "",
        ),
        (
            "rest-pages-delete",
            "DELETE",
            "/?rest_route=/wp/v2/pages/2&force=1",
            "",
        ),
    ];
    for (golden, method, target, body) in writes {
        let pending = planned(&site, method, target, body).await;
        let nothing = async |_: &mut hyscribe_db::Connection| Ok::<_, String>(());
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            // The clock is read once the oracle's has started, as `%now%` counts from it.
            let ctx = crate::rest::writes::context(&site, &pending.plan, now());
            let outcome = acted(conn, &pending.plan, &ctx).await;
            assert!(matches!(outcome, Outcome::Written(_)), "{golden}");
            Ok(())
        };
        let report = check_writes(&fixture_database(), golden, nothing, action).await;
        report.unwrap();
    }
}

/// `wp_insert_post_data` changes what the posts controller writes of a new
/// post and of one it updates, handed what PHP hands it.
#[tokio::test(flavor = "multi_thread")]
async fn insert_data_callbacks_change_what_rest_writes() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let writes = [
        (
            "rest-posts-create-data",
            "/?rest_route=/wp/v2/posts",
            r#"{"title":"<b>\"Bold\"</b> <script>x()</script>","content":"Its text.","status":"publish"}"#,
        ),
        (
            "rest-posts-update-data",
            "/?rest_route=/wp/v2/posts/1",
            r#"{"title":"Hello again"}"#,
        ),
    ];
    for (golden, target, body) in writes {
        let pending = planned(&site, "POST", target, body).await;
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            let ctx = crate::rest::writes::context(&site, &pending.plan, now());
            let outcome = acted(conn, &pending.plan, &ctx);
            let outcome = hyscribe_model::hooks::within(Some(marks()), outcome).await;
            assert!(matches!(outcome, Outcome::Written(_)), "{golden}");
            Ok(())
        };
        let nothing = async |_: &mut hyscribe_db::Connection| Ok::<_, String>(());
        let report = check_writes(&fixture_database(), golden, nothing, action).await;
        report.unwrap_or_else(|err| panic!("{golden}: {err}"));
    }
}

/// The blocks an extension hooks, as the test extension's block types are
/// in the `blocks` state.
#[derive(Default)]
struct HookedBlocks {
    /// The context each call of `hooked_block_types` was handed.
    contexts: std::sync::Mutex<Vec<hyscribe_phpser::Value>>,
}

impl hyscribe_model::hooks::Dispatch for HookedBlocks {
    fn attached(&self, hook: &str) -> bool {
        hook == "hooked_block_types"
    }

    fn filter(
        &self,
        hook: &str,
        value: hyscribe_phpser::Value,
        args: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        if let (true, Some(context)) = (hook == "hooked_block_types", args.get(2)) {
            self.contexts.lock().unwrap().push(context.clone());
        }
        value
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}

    fn block_hooks(&self) -> Vec<(String, String, String)> {
        let hooked = "hyscribe-test/hooked";
        [
            ("core/post-title", "after"),
            ("core/post-content", "last_child"),
        ]
        .into_iter()
        .map(|(anchor, position)| (anchor.into(), position.into(), hooked.into()))
        .collect()
    }
}

/// A post saved with blocks an extension hooked, or with
/// `_wp_ignored_hooked_blocks` already in its meta, leaves the rows PHP's
/// save does: the meta written as PHP writes it (merged with what it held),
/// and the `ignoredHookedBlocks` of the anchors in the content.
#[tokio::test(flavor = "multi_thread")]
async fn saves_with_hooked_blocks_are_php_s() {
    use hyscribe_model::hooks::{Dispatch, scoped};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let body = r#"{"content":"<!-- wp:post-title /-->\n\n<!-- wp:paragraph -->\n<p>Hooked</p>\n<!-- /wp:paragraph -->"}"#;
    // Markup out of canonical form and a template part with no theme: what a
    // save stores when the algorithm runs with no block hooked.
    let plain = r#""<!-- wp:paragraph {\"b\":1,\"align\":\"left\"} -->\n<p class=\"has-text-align-left\">Plain</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:template-part {\"slug\":\"x\"} /-->""#;
    let updated = format!(r#"{{"content":{plain}}}"#);
    let created = format!(r#"{{"content":{plain},"title":"Canonical","status":"draft"}}"#);
    let kept = Some(r#"["hyscribe-test\/hooked"]"#);
    // Lists that repeat a type before another: `array_unique()` keeps the
    // keys of the first of each, a gap, and JSON writes an object.
    let repeats = r#"{"content":"<!-- wp:post-title {\"metadata\":{\"ignoredHookedBlocks\":[\"hyscribe-test/hooked\",\"hyscribe-test/hooked\",\"hyscribe-test/other\"]}} /-->\n\n<!-- wp:paragraph -->\n<p>Hooked</p>\n<!-- /wp:paragraph -->"}"#;
    let repeated =
        Some(r#"["hyscribe-test\/hooked","hyscribe-test\/hooked","hyscribe-test\/other"]"#);
    let one = "/?rest_route=/wp/v2/posts/1";
    let cases = [
        ("rest-posts-update-hooked", one, body, None, true),
        (
            "rest-posts-update-hooked-existing",
            one,
            body,
            Some(r#"["hyscribe-test\/other"]"#),
            true,
        ),
        ("rest-posts-update-ignored-kept", one, body, kept, false),
        (
            "rest-posts-update-canonical",
            one,
            updated.as_str(),
            None,
            false,
        ),
        (
            "rest-posts-update-canonical-kept",
            one,
            updated.as_str(),
            kept,
            false,
        ),
        ("rest-posts-update-ignored-gap", one, repeats, None, true),
        (
            "rest-posts-update-ignored-gap-meta",
            one,
            body,
            repeated,
            true,
        ),
        (
            "rest-posts-create-canonical",
            "/?rest_route=/wp/v2/posts",
            created.as_str(),
            None,
            false,
        ),
    ];
    for (golden, route, body, meta, hooked) in cases {
        fresh_with("").await;
        let insert = |meta: &str| {
            format!(
                "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, '_wp_ignored_hooked_blocks', '{}')",
                meta.replace('\\', "\\\\")
            )
        };
        if let Some(meta) = meta {
            let mut conn = saves_conn().await;
            sqlx::raw_sql(sqlx::AssertSqlSafe(insert(meta)))
                .execute(&mut conn)
                .await
                .unwrap();
        }
        hyscribe_db::cache::flush(&saves());
        let site = saves_site(dir.path()).await;
        let dispatch: Arc<dyn Dispatch> = Arc::new(HookedBlocks::default());
        let then = move |rest: &Rest, request: &hyscribe_rest::Request| {
            let answer = || hyscribe_rest::answer(rest, request);
            let answer = if hooked {
                scoped(&dispatch, answer)
            } else {
                answer()
            };
            match answer {
                hyscribe_rest::Answer::Write(pending) => *pending,
                _ => panic!("served at once"),
            }
        };
        let pending = as_admin(&site, ("POST", route, body), (b"", None), then).await;
        let ctx = crate::rest::writes::context(&site, &pending.plan, now());
        let setup = async |conn: &mut hyscribe_db::Connection| {
            sqlx::raw_sql(sqlx::AssertSqlSafe(
                "DELETE FROM wp_postmeta WHERE meta_key = '_wp_ignored_hooked_blocks'",
            ))
            .execute(&mut *conn)
            .await
            .map_err(|e| e.to_string())?;
            if let Some(meta) = meta {
                sqlx::raw_sql(sqlx::AssertSqlSafe(insert(meta)))
                    .execute(&mut *conn)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            Ok::<_, String>(())
        };
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            let outcome = acted(conn, &pending.plan, &ctx).await;
            assert!(matches!(outcome, Outcome::Written(_)), "{golden}");
            Ok(())
        };
        check_writes(&fixture_database(), golden, setup, action)
            .await
            .unwrap();
    }
}

/// `hooked_block_types` of a save is handed the stored post with the update
/// merged over it, as `update_ignored_hooked_blocks_postmeta()` merges them.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_hands_the_hooks_the_merged_post() {
    use hyscribe_model::hooks::{Dispatch, scoped};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    fresh_with("").await;
    hyscribe_db::cache::flush(&saves());
    let site = saves_site(dir.path()).await;
    let hooks = Arc::new(HookedBlocks::default());
    let dispatch: Arc<dyn Dispatch> = hooks.clone();
    let body = r#"{"title":"Merged title","status":"draft","author":1,"content":"<!-- wp:post-title /-->"}"#;
    let then = move |rest: &Rest, request: &hyscribe_rest::Request| match scoped(&dispatch, || {
        hyscribe_rest::answer(rest, request)
    }) {
        hyscribe_rest::Answer::Write(pending) => *pending,
        _ => panic!("served at once"),
    };
    as_admin(
        &site,
        ("POST", "/?rest_route=/wp/v2/posts/1", body),
        (b"", None),
        then,
    )
    .await;
    let contexts = hooks.contexts.lock().unwrap().clone();
    assert!(!contexts.is_empty());
    for context in contexts {
        let Value::Object { properties, .. } = &context else {
            panic!("a post object");
        };
        let field = |name| hyscribe_phpser::lookup(properties, name).map(Value::to_php_string);
        assert_eq!(field("post_title"), Some(b"Merged title".to_vec()));
        assert_eq!(field("post_status"), Some(b"draft".to_vec()));
        assert_eq!(field("post_author"), Some(b"1".to_vec()));
        assert_eq!(
            field("post_content"),
            Some(b"<!-- wp:post-title /-->".to_vec())
        );
        // What the update does not set is the stored post's.
        assert_eq!(field("ID"), Some(b"1".to_vec()));
        assert_eq!(field("post_type"), Some(b"post".to_vec()));
    }
}

/// The navigation menus' and synced patterns' writes leave the rows PHP's
/// leave, planned over `wordpress_saves` and written on the fixture, each
/// with `reference/rest/site-writes.sql`'s posts.
#[tokio::test(flavor = "multi_thread")]
async fn site_writes_are_php_s() {
    let state = include_str!("../../../../../reference/rest/site-writes.sql");
    let insert = state
        .lines()
        .find(|line| line.starts_with("INSERT INTO `wp_posts`"))
        .unwrap();
    let footer = r#"{"title":"Footer","content":"<!-- wp:navigation-link {\"label\":\"Home\",\"url\":\"http://127.0.0.1:8081/\",\"kind\":\"custom\"} /-->","status":"publish"}"#;
    let header = r#"{"title":"Header renamed","content":"<!-- wp:navigation-link {\"label\":\"Only\",\"url\":\"https://example.test/\",\"kind\":\"custom\"} /-->"}"#;
    let pattern = r#"{"title":"A pattern","content":"<!-- wp:paragraph -->\n<p>Reused</p>\n<!-- /wp:paragraph -->","status":"publish","date":"2026-01-02T03:04:05"}"#;
    let renamed = r#"{"title":"Renamed pattern","content":"<!-- wp:paragraph -->\n<p>Changed</p>\n<!-- /wp:paragraph -->"}"#;
    let navigation = "/?rest_route=/wp/v2/navigation";
    let blocks = "/?rest_route=/wp/v2/blocks";
    let writes = [
        ("rest-navigation-create", "POST", navigation.into(), footer),
        (
            "rest-navigation-update",
            "POST",
            format!("{navigation}/851"),
            header,
        ),
        (
            "rest-navigation-publish",
            "PUT",
            format!("{navigation}/852"),
            r#"{"status":"publish","slug":"header"}"#,
        ),
        (
            "rest-navigation-trash",
            "DELETE",
            format!("{navigation}/851"),
            "",
        ),
        (
            "rest-navigation-delete",
            "DELETE",
            format!("{navigation}/852&force=true"),
            "",
        ),
        ("rest-blocks-create", "POST", blocks.into(), pattern),
        (
            "rest-blocks-update",
            "POST",
            format!("{blocks}/853"),
            renamed,
        ),
        (
            "rest-blocks-publish",
            "PATCH",
            format!("{blocks}/854"),
            r#"{"status":"publish"}"#,
        ),
        ("rest-blocks-trash", "DELETE", format!("{blocks}/853"), ""),
        (
            "rest-blocks-delete",
            "DELETE",
            format!("{blocks}/854&force=1"),
            "",
        ),
    ];
    let bare = |golden: &str| golden.ends_with("-create");
    oracle_writes(state, insert, bare, &writes).await;
}

/// Each of `writes` leaves the rows PHP's leaves, planned over
/// `wordpress_saves` with `state` and written on the fixture after
/// `setup`'s statements, but where `bare` says a write starts without them.
async fn oracle_writes(
    state: &str,
    setup: &str,
    bare: fn(&str) -> bool,
    writes: &[(&str, &'static str, String, &str)],
) {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with(state).await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    for &(golden, method, ref target, body) in writes {
        let pending = planned(&site, method, target, body).await;
        let setup = async |conn: &mut hyscribe_db::Connection| {
            if !bare(golden) {
                let setup = sqlx::raw_sql(sqlx::AssertSqlSafe(setup));
                setup.execute(&mut *conn).await.unwrap();
            }
            Ok::<_, String>(())
        };
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            // Timed within the oracle's run, however long the plan took.
            let ctx = crate::rest::writes::context(&site, &pending.plan, now());
            let outcome = acted(conn, &pending.plan, &ctx).await;
            assert!(matches!(outcome, Outcome::Written(_)), "{golden}");
            Ok(())
        };
        let report = check_writes(&fixture_database(), golden, setup, action).await;
        report.unwrap();
    }
}

/// Each of `writes`, a golden of the write oracle and the request that
/// makes it, leaves the rows PHP's leaves, and nothing when a statement
/// fails part way.
async fn planned_writes_are_php_s(site: &Arc<Site>, writes: &[(&str, &'static str, &str, &str)]) {
    for &(golden, method, target, body) in writes {
        let pending = planned(site, method, target, body).await;
        let ctx = crate::rest::writes::context(site, &pending.plan, now());
        let nothing = async |_: &mut hyscribe_db::Connection| Ok::<_, String>(());
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            let outcome = acted(conn, &pending.plan, &ctx).await;
            let written = matches!(outcome, Outcome::Written(_) | Outcome::Cached(_));
            assert!(written, "{golden}");
            Ok(())
        };
        let report = check_writes(&fixture_database(), golden, nothing, action).await;
        report.unwrap();
    }
}

/// PHP's answers to the categories' and tags' writes, as
/// [`writes_match_php`] replays them.
#[tokio::test(flavor = "multi_thread")]
async fn term_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/term-writes.tsv");
    let state = include_str!("../../../../../reference/rest/term-writes.sql");
    let unported = [(r#"{"name":"Meta","meta":{}}"#, &[][..])];
    assert_eq!(
        writes_match_php(golden, state, &unported).await,
        (6 * 48, 6)
    );
}

/// PHP's answers to the comments' writes, as [`post_writes_match_php`]
/// replays them, from 127.0.0.1 with no user agent.
#[tokio::test(flavor = "multi_thread")]
async fn comment_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/comment-writes.tsv");
    let state = include_str!("../../../../../reference/rest/comment-writes.sql");
    // Meta PHP refuses once the comment is written, to those who may not
    // edit it.
    let meta = r#"{"post":1,"content":"Meta","meta":{"_wp_note_status":"resolved"}}"#;
    let unported = [(meta, &["author", "contributor", "subscriber"][..])];
    assert_eq!(
        writes_match_php(golden, state, &unported).await,
        (6 * 62, 3)
    );
}

/// PHP's answers to the notes and the comment meta
/// (`reference/rest/comment-notes.list`), as [`post_writes_match_php`]
/// replays them: a `_wp_note_status` PHP refuses once the comment is written
/// answers 501 to those who may edit the comment.
#[tokio::test(flavor = "multi_thread")]
async fn comment_notes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/comment-notes.tsv");
    let state = include_str!("../../../../../reference/rest/comment-notes.sql");
    let editors: &[&str] = &["administrator", "editor"];
    let others: &[&str] = &["author", "contributor", "subscriber"];
    let everyone: Vec<&str> = [editors, others].concat();
    // Some bodies are sent to more than one comment: with the target first.
    let bogus = r#"/?rest_route=/wp/v2/comments/11 {"meta":{"_wp_note_status":"bogus"}}"#;
    let reset = r#"/?rest_route=/wp/v2/comments/11 {"meta":{"_wp_note_status":null}}"#;
    let plain = r#"/?rest_route=/wp/v2/comments/10 {"meta":{"_wp_note_status":null}}"#;
    let unported = [
        (
            r#"{"post":1,"content":"Bogus","type":"note","meta":{"_wp_note_status":"bogus"}}"#,
            editors,
        ),
        (
            r#"{"post":1,"content":"Number","type":"note","meta":{"_wp_note_status":5}}"#,
            editors,
        ),
        (
            r#"{"post":1,"content":"Null","type":"note","meta":{"_wp_note_status":null}}"#,
            editors,
        ),
        (
            r#"{"post":1,"content":"Plain with meta","meta":{"_wp_note_status":"resolved"}}"#,
            others,
        ),
        (
            r#"{"post":1,"content":"Plain with null","meta":{"_wp_note_status":null}}"#,
            &everyone[..],
        ),
        (
            r#"{"post":1,"content":"Plain bogus","meta":{"_wp_note_status":"bogus"}}"#,
            &everyone[..],
        ),
        (bogus, editors),
        (reset, editors),
        (plain, editors),
    ];
    assert_eq!(
        writes_match_php(golden, state, &unported).await,
        (6 * 53, 3 * 2 + 3 + 5 + 5 + 3 * 2)
    );
}

/// The notes and the comment meta leave the rows PHP's leave
/// (`reference/writes/actions-rest.php`), each over
/// `reference/rest/comment-notes.sql`.
#[tokio::test(flavor = "multi_thread")]
async fn comment_notes_are_php_s() {
    let _rows = crate::admin::tests::COMMENT_ROWS.lock().await;
    let state = include_str!("../../../../../reference/rest/comment-notes.sql");
    let setup = state.split("\n-- cleanup\n").next().unwrap();
    let comments = "/?rest_route=/wp/v2/comments";
    let note = |rest: &str| format!(r#"{{"post":1,{rest},"type":"note"}}"#);
    let writes = [
        (
            "rest-notes-create",
            "POST",
            comments.to_string(),
            r#"{"post":1,"content":"A new note","type":"note"}"#.to_string(),
        ),
        (
            "rest-notes-reply",
            "POST",
            comments.to_string(),
            note(r#""parent":11,"content":"A reply","status":"approved""#),
        ),
        (
            "rest-notes-resolve",
            "POST",
            comments.to_string(),
            note(r#""parent":11,"content":"","meta":{"_wp_note_status":"resolved"}"#),
        ),
        (
            "rest-notes-held",
            "POST",
            comments.to_string(),
            note(r#""content":"Held","status":"hold""#),
        ),
        (
            "rest-notes-named",
            "POST",
            comments.to_string(),
            note(
                r#""content":"Named <b>one</b>","author_name":"Noter <i>x</i>","author_email":"noter@example.test","author_url":"https://noter.example.test/","author_ip":"10.0.0.9","date":"2026-01-02T03:04:05""#,
            ),
        ),
        (
            "rest-notes-update",
            "POST",
            format!("{comments}/11"),
            r#"{"content":"A note, edited"}"#.to_string(),
        ),
        (
            "rest-notes-meta",
            "POST",
            format!("{comments}/11"),
            r#"{"meta":{"_wp_note_status":"resolved"}}"#.to_string(),
        ),
        (
            "rest-notes-meta-reset",
            "POST",
            format!("{comments}/12"),
            r#"{"meta":{"_wp_note_status":null}}"#.to_string(),
        ),
        (
            "rest-notes-meta-same",
            "POST",
            format!("{comments}/12"),
            r#"{"meta":{"_wp_note_status":"resolved"}}"#.to_string(),
        ),
        (
            "rest-notes-trash",
            "DELETE",
            format!("{comments}/11"),
            String::new(),
        ),
        (
            "rest-notes-delete",
            "DELETE",
            format!("{comments}/11&force=true"),
            String::new(),
        ),
        (
            "rest-comments-meta",
            "POST",
            comments.to_string(),
            r#"{"post":1,"content":"Plain with meta","meta":{"_wp_note_status":"resolved"}}"#
                .to_string(),
        ),
        (
            "rest-comments-meta-update",
            "POST",
            format!("{comments}/10"),
            r#"{"meta":{"_wp_note_status":"resolved"}}"#.to_string(),
        ),
    ];
    let writes: Vec<_> = writes
        .iter()
        .map(|(golden, method, target, body)| (*golden, *method, target.clone(), body.as_str()))
        .collect();
    oracle_writes(state, setup, |_| false, &writes).await;
}

/// PHP's answers to the users' writes, as [`post_writes_match_php`]
/// replays them: a password of one's own answers 501.
#[tokio::test(flavor = "multi_thread")]
async fn user_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/user-writes.tsv");
    let logged_in = [
        "administrator",
        "editor",
        "author",
        "contributor",
        "subscriber",
    ];
    let unported = [
        (r#"{"password":"my-new-secret"}"#, &logged_in[..]),
        (r#"{"password":"new-secret"}"#, &["author"][..]),
    ];
    assert_eq!(writes_match_php(golden, "", &unported).await, (6 * 53, 6));
}

/// PHP's answers to the persisted preferences' writes over rows that
/// `user-preferences.sql` stores, as [`post_writes_match_php`] replays them.
#[tokio::test(flavor = "multi_thread")]
async fn user_preferences_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/user-preferences.tsv");
    let state = include_str!("../../../../../reference/rest/user-preferences.sql");
    assert_eq!(writes_match_php(golden, state, &[]).await, (6 * 11, 0));
}

/// PHP's answers to the settings' writes, as [`post_writes_match_php`]
/// replays them.
#[tokio::test(flavor = "multi_thread")]
async fn settings_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/settings-writes.tsv");
    assert_eq!(writes_match_php(golden, "", &[]).await, (6 * 19, 0));
}

/// The comments' writes leave the rows PHP's leave.
#[tokio::test(flavor = "multi_thread")]
async fn comment_writes_are_php_s() {
    let _rows = crate::admin::tests::COMMENT_ROWS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let writes = [
        (
            "rest-comments-create",
            "POST",
            "/?rest_route=/wp/v2/comments",
            r#"{"post":1,"parent":1,"content":"<p onclick=\"x()\">Hi</p> <a href=\"https://example.test/\">link</a>","author_name":"Named <b>one</b>","author_email":"named@example.test","author_url":"https://named.example.test/","date":"2026-01-02T03:04:05","status":"hold"}"#,
        ),
        (
            "rest-comments-update",
            "POST",
            "/?rest_route=/wp/v2/comments/1",
            r#"{"content":"Edited <script>x()</script>","author_name":"Renamed","status":"spam","date_gmt":"2026-02-03T04:05:06Z"}"#,
        ),
        (
            "rest-comments-trash",
            "DELETE",
            "/?rest_route=/wp/v2/comments/1",
            "",
        ),
        (
            "rest-comments-delete",
            "DELETE",
            "/?rest_route=/wp/v2/comments/1&force=true",
            "",
        ),
    ];
    planned_writes_are_php_s(&site, &writes).await;
}

/// The persisted preferences' writes leave the rows PHP's leave, as the
/// administrator's own (`users/me`): stored, changed and deleted.
#[tokio::test(flavor = "multi_thread")]
async fn user_preferences_are_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let target = "/?rest_route=/wp/v2/users/me";
    let set = (
        "rest-users-preferences",
        "POST",
        target,
        r#"{"meta":{"persisted_preferences":{"note":"it's \"q\" \\ \u00e9 <b>","core":{"editorMode":"visual"},"_modified":"2026-11-19T09:30:00.123Z"}}}"#,
    );
    planned_writes_are_php_s(&site, &[set]).await;
    // Stored before the plan is made: planned by hand over what it finds.
    let pending = planned(&site, "POST", target, "{}").await;
    let changed = r#"{"core":{"editorMode":"text"},"_modified":"2026-11-19T04:17:00.000Z"}"#;
    let stored = r#"a:2:{s:4:"core";a:1:{s:10:"editorMode";s:6:"visual";}s:9:"_modified";s:24:"2026-11-18T10:00:00.000Z";}"#;
    for (golden, value) in [
        ("rest-users-preferences-update", Some(changed)),
        ("rest-users-preferences-reset", None),
    ] {
        let value = value.map(|json| hyscribe_phpser::json_decode(json.as_bytes()).unwrap());
        let save = hyscribe_rest::UserSave {
            id: 1,
            preferences: Some(hyscribe_rest::Preferences {
                key: "wp_persisted_preferences".into(),
                value,
            }),
            ..hyscribe_rest::UserSave::default()
        };
        let mut plan = pending.plan.clone();
        plan.write = hyscribe_rest::Write::User(Box::new(save));
        let setup = async |conn: &mut hyscribe_db::Connection| {
            let insert = "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES (1, 'wp_persisted_preferences', ?)";
            sqlx::query(insert)
                .bind(stored)
                .execute(&mut *conn)
                .await
                .unwrap();
            Ok::<_, String>(())
        };
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            let ctx = crate::rest::writes::context(&site, &plan, now());
            assert_eq!(acted(conn, &plan, &ctx).await, Outcome::Written(1));
            Ok(())
        };
        let report = check_writes(&fixture_database(), golden, setup, action).await;
        report.unwrap();
    }
}

/// The users' writes leave the rows PHP's leave; the update and delete
/// are of an author the setup adds, the delete's post passed to user 1.
#[tokio::test(flavor = "multi_thread")]
async fn user_writes_are_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let create = (
        "rest-users-create",
        "POST",
        "/?rest_route=/wp/v2/users",
        r#"{"username":"newbie","email":"newbie@example.test","password":"secret-pass","name":"New Bie","first_name":"New","description":"<b>Hi</b><script>x()</script>","slug":"New Bie","roles":["editor","author"]}"#,
    );
    planned_writes_are_php_s(&site, &[create]).await;
    let writer = Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    // The oracle's author, the author of post 1 for the delete.
    let author = async |conn: &mut hyscribe_db::Connection, post: bool| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let some = |text: &str| Some(text.as_bytes().to_vec());
        let data = hyscribe_write::users::UserData {
            user_login: some("oracle-author"),
            user_pass: some("A pass phrase"),
            user_email: some("oracle-author@example.test"),
            role: some("author"),
            ..hyscribe_write::users::UserData::default()
        };
        let id = hyscribe_write::users::wp_insert_user(&mut write, &data);
        let id = id.await.unwrap();
        write.commit().await.unwrap();
        if post {
            let author = sqlx::query("UPDATE wp_posts SET post_author = ? WHERE ID = 1").bind(id);
            author.execute(&mut *conn).await.unwrap();
        }
        Ok::<_, String>(id)
    };
    let pending = planned(&site, "PUT", "/?rest_route=/wp/v2/categories/1", "{}").await;
    let some = |text: &str| Some(text.as_bytes().to_vec());
    let update = |id| hyscribe_rest::UserSave {
        id,
        display_name: some("Author Renamed"),
        nickname: some("Nick"),
        email: some("renamed@example.test"),
        url: some("https://a.example.test"),
        description: some("Bio <em>here</em>"),
        pass: some("new-secret"),
        roles: Some(vec![b"subscriber".to_vec()]),
        ..hyscribe_rest::UserSave::default()
    };
    // Another request deleted the person first.
    let mut gone = pending.plan.clone();
    gone.write = hyscribe_rest::Write::DeleteUser(99_999, None);
    let ctx = crate::rest::writes::context(&site, &gone, now());
    let mut conn = saves_conn().await;
    let refused = Outcome::Refused("rest_cannot_delete");
    assert_eq!(acted(&mut conn, &gone, &ctx).await, refused);
    drop(conn);
    for (golden, post) in [("rest-users-update", false), ("rest-users-delete", true)] {
        let mut plan = pending.plan.clone();
        let action = async |conn: &mut hyscribe_db::Connection, id| {
            plan.write = match post {
                false => hyscribe_rest::Write::User(Box::new(update(id))),
                true => hyscribe_rest::Write::DeleteUser(id, Some(1)),
            };
            let ctx = crate::rest::writes::context(&site, &plan, now());
            // No files: the person uploaded none.
            let done = match post {
                false => Outcome::Written(id),
                true => Outcome::Deleted(id, Vec::new()),
            };
            assert_eq!(acted(conn, &plan, &ctx).await, done);
            Ok(())
        };
        let setup = async |conn: &mut hyscribe_db::Connection| author(conn, post).await;
        let report = check_writes(&fixture_database(), golden, setup, action).await;
        report.unwrap();
    }
}

/// The write a request plans.
fn plan_of(rest: &Rest, request: &hyscribe_rest::Request) -> hyscribe_rest::Write {
    match hyscribe_rest::answer(rest, request) {
        hyscribe_rest::Answer::Write(pending) => pending.plan.write,
        hyscribe_rest::Answer::Served(served) | hyscribe_rest::Answer::Fatal(served) => {
            panic!("{}", String::from_utf8_lossy(&served.body))
        }
    }
}

/// A comment stored without a type.
const UNTYPED: &str = "INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url, comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_approved, comment_agent, comment_type) VALUES (90, 1, '', '', '', '', '2026-11-02 00:00:00', '2026-11-02 00:00:00', 'Untyped', '1', '', '');";

/// A comment's author URL longer than its column takes.
const LONG_URL: &str = concat!(
    r#"{"author_url":"https://x.test/"#,
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    r#""}"#
);

/// The errors PHP answers where a write function refused, which no
/// request of the goldens reaches.
#[tokio::test(flavor = "multi_thread")]
async fn refused_writes_are_answered_as_php_answers_them() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let terms = include_str!("../../../../../reference/rest/term-writes.sql");
    fresh_with(&format!("{terms}\n{UNTYPED}")).await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let error = |code: &str, message: &str, status: Option<u16>| {
        let data = status.map_or("null".to_string(), |status| {
            format!(r#"{{"status":{status}}}"#)
        });
        let code = format!(r#"{{"code":"{code}","message":"{message}","data":{data}}}"#);
        (status.unwrap_or(500), code)
    };
    let term = ("POST", "/?rest_route=/wp/v2/tags/2", r#"{"name":"x"}"#);
    for (code, message) in [
        ("invalid_term_name", "Invalid term name."),
        ("missing_parent", "Parent term does not exist."),
        ("invalid_term", "Empty Term."),
    ] {
        let refused = answered(&site, term, Outcome::Refused(code)).await;
        assert_eq!(refused, error(code, message, None));
    }
    let deleted = ("DELETE", "/?rest_route=/wp/v2/tags/2&force=1", "");
    let cannot = |what: &str| {
        error(
            "rest_cannot_delete",
            &format!("The {what} cannot be deleted."),
            Some(500),
        )
    };
    let refused = answered(&site, deleted, Outcome::Refused("rest_cannot_delete")).await;
    assert_eq!(refused, cannot("term"));
    let comment = (
        "POST",
        "/?rest_route=/wp/v2/comments",
        r#"{"post":1,"content":"x"}"#,
    );
    let flood = "You are posting comments too quickly. Slow down.";
    let refused = answered(&site, comment, Outcome::Refused("comment_flood")).await;
    assert_eq!(refused, error("comment_flood", flood, Some(400)));
    let edit = (
        "POST",
        "/?rest_route=/wp/v2/comments/1",
        r#"{"content":"x"}"#,
    );
    let refused = answered(&site, edit, Outcome::Refused("rest_comment_failed_edit")).await;
    assert_eq!(
        refused,
        error(
            "rest_comment_failed_edit",
            "Updating comment failed.",
            Some(500)
        )
    );
    let trash = ("DELETE", "/?rest_route=/wp/v2/comments/1", "");
    let refused = answered(&site, trash, Outcome::Refused("rest_cannot_delete")).await;
    assert_eq!(refused, cannot("comment"));
    let user = ("POST", "/?rest_route=/wp/v2/users/702", r#"{"name":"x"}"#);
    for (code, message) in [
        (
            "empty_user_login",
            "Cannot create a user with an empty login name.",
        ),
        (
            "user_login_too_long",
            "Username may not be longer than 60 characters.",
        ),
        ("invalid_username", "Sorry, that username is not allowed."),
        (
            "empty_user_nicename",
            "Cannot create a user with an empty nicename.",
        ),
        (
            "user_nicename_too_long",
            "Nicename may not be longer than 50 characters.",
        ),
        (
            "user_url_too_long",
            "User URL may not be longer than 100 characters.",
        ),
        ("invalid_user_id", "Invalid user ID."),
    ] {
        let refused = answered(&site, user, Outcome::Refused(code)).await;
        assert_eq!(refused, error(code, message, None));
    }
    let delete = (
        "DELETE",
        "/?rest_route=/wp/v2/users/704&force=1&reassign=1",
        "",
    );
    let refused = answered(&site, delete, Outcome::Refused("rest_cannot_delete")).await;
    assert_eq!(refused, cannot("user"));
    // Content without a raw text gives none, so an update keeps its own.
    let raw = (
        "POST",
        "/?rest_route=/wp/v2/comments/1",
        r#"{"content":{"rendered":"x"}}"#,
    );
    let write = as_admin(&site, raw, (b"", None), plan_of).await;
    let hyscribe_rest::Write::Comment(save) = write else {
        unreachable!()
    };
    assert_eq!(save.content, None);
    // Answered at once: an author by URL alone, and a slug another user has.
    for (asked, code) in [
        (
            (
                "POST",
                "/?rest_route=/wp/v2/comments",
                r#"{"post":1,"content":"x","author_name":"","author_url":"https://x.test"}"#,
            ),
            "rest_comment_author_data_required",
        ),
        (
            (
                "PATCH",
                "/?rest_route=/wp/v2/users/702",
                r#"{"slug":"editor"}"#,
            ),
            "rest_user_invalid_slug",
        ),
        (
            (
                "DELETE",
                "/?rest_route=/wp/v2/users/me&force=true&reassign=1&id=x",
                "",
            ),
            "rest_user_invalid_reassign",
        ),
        (
            ("DELETE", "/?rest_route=/wp/v2/tags/2&force=maybe", ""),
            "rest_invalid_param",
        ),
        (
            ("DELETE", "/?rest_route=/wp/v2/posts/1&force=maybe", ""),
            "rest_invalid_param",
        ),
        (
            ("DELETE", "/?rest_route=/wp/v2/comments/1&force=maybe", ""),
            "rest_invalid_param",
        ),
        (
            (
                "POST",
                "/?rest_route=/wp/v2/comments",
                r#"{"post":1,"content":"x","author_name":"","author_email":"e@example.test"}"#,
            ),
            "rest_comment_author_data_required",
        ),
        (
            (
                "POST",
                "/?rest_route=/wp/v2/comments/1",
                r#"{"author":999}"#,
            ),
            "rest_comment_invalid_author",
        ),
        (
            (
                "POST",
                "/?rest_route=/wp/v2/comments",
                r#"{"post":1,"content":"x","author":0}"#,
            ),
            "rest_comment_author_invalid",
        ),
        (
            ("POST", "/?rest_route=/wp/v2/comments/1", LONG_URL),
            "comment_author_url_column_length",
        ),
        (
            (
                "POST",
                "/?rest_route=/wp/v2/categories",
                r#"{"name":"x","parent":-1}"#,
            ),
            "rest_term_invalid",
        ),
    ] {
        let served = |rest: &Rest, request: &hyscribe_rest::Request| match hyscribe_rest::answer(
            rest, request,
        ) {
            hyscribe_rest::Answer::Served(served) | hyscribe_rest::Answer::Fatal(served) => {
                String::from_utf8(served.body).unwrap()
            }
            hyscribe_rest::Answer::Write(_) => unreachable!(),
        };
        let body = as_admin(&site, asked, (b"", None), served).await;
        assert!(body.contains(code), "{body}");
    }
    // A slug no other user has is planned.
    let slug = (
        "PATCH",
        "/?rest_route=/wp/v2/users/702",
        r#"{"slug":"fresh-slug"}"#,
    );
    as_admin(&site, slug, (b"", None), plan_of).await;
    // One's own role may be a role that edits users.
    let roles = (
        "POST",
        "/?rest_route=/wp/v2/users/1",
        r#"{"roles":["administrator","administrator"]}"#,
    );
    let write = as_admin(&site, roles, (b"", None), plan_of).await;
    let administrator = Some(vec![b"administrator".to_vec()]);
    assert!(matches!(write, hyscribe_rest::Write::User(save) if save.roles == administrator));
    // `/users/me` is the current user's, whatever ID a body gives.
    let me = (
        "POST",
        "/?rest_route=/wp/v2/users/me",
        r#"{"id":702,"first_name":"x"}"#,
    );
    let write = as_admin(&site, me, (b"", None), plan_of).await;
    assert!(matches!(write, hyscribe_rest::Write::User(save) if save.id == 1));
    let me = (
        "DELETE",
        "/?rest_route=/wp/v2/users/me&force=true&reassign=702",
        r#"{"id":704}"#,
    );
    let write = as_admin(&site, me, (b"", None), plan_of).await;
    assert_eq!(write, hyscribe_rest::Write::DeleteUser(1, Some(702)));
    // An author URL as long as its column takes is planned.
    let url = format!(r#"{{"author_url":"https://x.test/{}"}}"#, "a".repeat(185));
    let long = ("POST", "/?rest_route=/wp/v2/comments/1", url.as_str());
    as_admin(&site, long, (b"", None), plan_of).await;
    // An editor's comment skips the flood check, as a moderator's.
    let comment = (
        "POST",
        "/?rest_route=/wp/v2/comments",
        r#"{"post":1,"content":"x"}"#,
    );
    let hyscribe_rest::Write::Comment(save) =
        as_user(&site, 701, comment, (b"", None), plan_of).await
    else {
        unreachable!()
    };
    assert!(save.skip_flood);
    // A comment stored without a type is a comment.
    let untyped = (
        "POST",
        "/?rest_route=/wp/v2/comments/90",
        r#"{"type":"comment"}"#,
    );
    as_admin(&site, untyped, (b"", None), plan_of).await;
    // A comment takes the request's address and user agent.
    let client = (&b"192.0.2.1"[..], Some(&b"Agent/2.0"[..]));
    let plan = |rest: &Rest, request: &hyscribe_rest::Request| match hyscribe_rest::answer(
        rest, request,
    ) {
        hyscribe_rest::Answer::Write(pending) => pending.plan.write,
        _ => unreachable!(),
    };
    let write = as_admin(&site, comment, client, plan).await;
    let hyscribe_rest::Write::Comment(save) = write else {
        unreachable!()
    };
    assert_eq!(
        (&save.author_ip[..], save.agent.as_deref()),
        (&b"192.0.2.1"[..], Some(&b"Agent/2.0"[..]))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_new_rest_approval_mails_the_post_author() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let writer = site.writer.as_ref().unwrap();
    let uri = "/?rest_route=/wp/v2/comments/1";
    let _ = mailed();
    for (status, count) in [
        ("hold", 0),
        ("approved", 1),
        ("approved", 0),
        ("approve", 0),
    ] {
        let body = format!(r#"{{"status":"{status}"}}"#);
        let mut plan = planned(&site, "PUT", uri, &body).await.plan;
        plan.user = 701;
        let ctx = crate::rest::writes::context(&site, &plan, now());
        let saved =
            crate::rest::writes::act(writer.begin().await, &plan, (&ctx, &[], &[]), outbox())
                .await
                .unwrap();
        assert_eq!(saved, Outcome::Written(1));
        let notices = mailed();
        assert_eq!(notices.len(), count, "{status}");
        for mail in notices {
            assert_eq!(mail.to, b"admin@default-install.test");
            assert!(
                String::from_utf8(mail.message)
                    .unwrap()
                    .contains("?p=1#comment-1")
            );
        }
    }
}

/// What the write functions refuse past the checks, as another request
/// gets in first, and each status a comment's write may ask for.
#[tokio::test(flavor = "multi_thread")]
async fn writes_refused_past_their_checks() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let pending = planned(&site, "PUT", "/?rest_route=/wp/v2/categories/1", "{}").await;
    let writer = site.writer.as_ref().unwrap();
    let act = async |write: hyscribe_rest::Write| {
        let mut plan = pending.plan.clone();
        plan.write = write;
        let ctx = crate::rest::writes::context(&site, &plan, now());
        crate::rest::writes::act(writer.begin().await, &plan, (&ctx, &[], &[]), outbox())
            .await
            .unwrap()
    };
    let term = |id, name: &str, parent| {
        let save = hyscribe_rest::TermSave {
            taxonomy: "category",
            id,
            name: Some(name.as_bytes().to_vec()),
            parent,
            ..hyscribe_rest::TermSave::default()
        };
        hyscribe_rest::Write::Term(Box::new(save))
    };
    for (write, refused) in [
        (term(0, "<b></b>", None), "invalid_term_name"),
        (term(0, "Orphan", Some(999)), "missing_parent"),
        (term(999, "Gone", None), "invalid_term"),
    ] {
        assert_eq!(act(write).await, Outcome::Refused(refused));
    }
    let comment = |id, status: &str| {
        let save = hyscribe_rest::CommentSave {
            id,
            post_id: Some(1),
            author: Some(b"Reader".to_vec()),
            author_email: Some(b"reader@example.test".to_vec()),
            author_ip: b"192.0.2.9".to_vec(),
            content: (id == 0).then(|| format!("A comment to {status}").into_bytes()),
            status: Some(status.as_bytes().to_vec()),
            ..hyscribe_rest::CommentSave::default()
        };
        hyscribe_rest::Write::Comment(Box::new(save))
    };
    let failed = Outcome::Refused("rest_comment_failed_edit");
    assert_eq!(act(comment(999, "hold")).await, failed);
    let Outcome::Written(id) = act(comment(0, "trash")).await else {
        panic!("not written")
    };
    let approved = "SELECT comment_approved FROM wp_comments WHERE comment_ID = ?";
    assert_eq!(stored(approved, id).await, "trash");
    for (status, now) in [
        ("untrash", "0"),
        ("spam", "spam"),
        ("unspam", "0"),
        ("approved", "1"),
        ("approved", "1"),
        ("hold", "0"),
        ("approve", "1"),
        ("trash", "trash"),
        ("bogus", "trash"),
    ] {
        assert_eq!(act(comment(id, status)).await, Outcome::Written(id));
        assert_eq!(stored(approved, id).await, now, "{status}");
    }
    // An update's agent, parent and author, and a new comment's dates.
    let edit = hyscribe_rest::CommentSave {
        id,
        parent: Some(1),
        user_id: Some(704),
        agent: Some(b"Agent/3.0".to_vec()),
        ..hyscribe_rest::CommentSave::default()
    };
    act(hyscribe_rest::Write::Comment(Box::new(edit))).await;
    let row = "SELECT CONCAT_WS('|', comment_agent, comment_parent, user_id) FROM wp_comments WHERE comment_ID = ?";
    assert_eq!(stored(row, id).await, "Agent/3.0|1|704");
    let dated = hyscribe_rest::CommentSave {
        post_id: Some(1),
        author: Some(b"Dated".to_vec()),
        author_email: Some(b"dated@example.test".to_vec()),
        content: Some(b"Dated".to_vec()),
        date: Some(("2026-01-02 05:04:05".into(), "2026-01-02 03:04:05".into())),
        skip_flood: true,
        ..hyscribe_rest::CommentSave::default()
    };
    let Outcome::Written(dated) = act(hyscribe_rest::Write::Comment(Box::new(dated))).await else {
        panic!("not written")
    };
    let dates = "SELECT CONCAT_WS('|', comment_date, comment_date_gmt) FROM wp_comments WHERE comment_ID = ?";
    assert_eq!(
        stored(dates, dated).await,
        "2026-01-02 05:04:05|2026-01-02 03:04:05"
    );
    // A user's password and locale.
    let user = hyscribe_rest::UserSave {
        id: 704,
        pass: Some(b"new-secret".to_vec()),
        locale: Some(b"en_US".to_vec()),
        ..hyscribe_rest::UserSave::default()
    };
    assert_eq!(
        act(hyscribe_rest::Write::User(Box::new(user))).await,
        Outcome::Written(704)
    );
    let pass = stored("SELECT user_pass FROM wp_users WHERE ID = ?", 704).await;
    assert!(hyscribe_auth::check_password(
        b"new-secret",
        pass.as_bytes()
    ));
    let locale = "SELECT meta_value FROM wp_usermeta WHERE user_id = ? AND meta_key = 'locale'";
    assert_eq!(stored(locale, 704).await, "en_US");
    let flood = Outcome::Refused("comment_flood");
    assert_eq!(act(comment(0, "hold")).await, flood);
    // A text setting given an array, which sanitize_option() does not port.
    let setting = hyscribe_rest::Setting {
        option: "date_format".into(),
        value: Some(hyscribe_phpser::Value::Array(Vec::new())),
        default: None,
    };
    let save = hyscribe_rest::SettingsSave {
        options: vec![setting],
        invalid: None,
    };
    let mut plan = pending.plan.clone();
    plan.write = hyscribe_rest::Write::Settings(Box::new(save));
    let ctx = crate::rest::writes::context(&site, &plan, now());
    let unported =
        crate::rest::writes::act(writer.begin().await, &plan, (&ctx, &[], &[]), outbox()).await;
    assert!(matches!(unported, Err(hyscribe_write::Error::Unported(_))));
    fresh().await;
}

/// A user's update tells the user as PHP's REST API does, in
/// `reference/mail/run.php`'s `rest-user` saves, once written: nothing of
/// a write that a failed statement stopped.
#[tokio::test(flavor = "multi_thread")]
async fn user_updates_are_told_as_php_tells_them() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let writer = site.writer.as_ref().unwrap();
    let mut write = writer.begin().await.unwrap();
    let odd = hyscribe_write::users::UserData {
        user_login: Some(b"Tom O. Neil.".to_vec()),
        user_email: Some(br"o\'neil@example.test".to_vec()),
        user_pass: Some(b"a password".to_vec()),
        role: Some(b"subscriber".to_vec()),
        ..Default::default()
    };
    let id = hyscribe_write::users::wp_insert_user(&mut write, &odd)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let pass = r#""password":"another password""#;
    for (case, body) in [
        ("rest-user-name", r#"{"name":"Tom"}"#.to_string()),
        (
            "rest-user-same",
            format!(r#"{{{pass},"email":"o'neil@example.test"}}"#),
        ),
        (
            "rest-user",
            format!(r#"{{{pass},"email":"new'address@example.test","roles":["author"]}}"#),
        ),
    ] {
        let target = format!("/?rest_route=/wp/v2/users/{id}");
        let pending = planned(&site, "PUT", &target, &body).await;
        let ctx = crate::rest::writes::context(&site, &pending.plan, now());
        mailed();
        let mut budget = 0;
        let outcome = loop {
            let mut write = writer.begin().await;
            if let Ok(write) = &mut write {
                write.fail_after(budget);
            }
            match crate::rest::writes::act(write, &pending.plan, (&ctx, &[], &[]), outbox()).await {
                Err(hyscribe_write::Error::Db(err))
                    if err.to_string().contains("budget is spent") =>
                {
                    budget += 1;
                }
                outcome => break outcome.unwrap(),
            }
        };
        assert_eq!(outcome, Outcome::Written(id), "{case}");
        assert_eq!(printed(case, &mailed()), php_mails(case), "{case}");
    }
    fresh().await;
}

/// A setting not stored reads as its registered default, which a value
/// equal to it leaves unwritten, as `update_option()` compares them.
#[tokio::test(flavor = "multi_thread")]
async fn settings_not_stored_read_as_their_default() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with("DELETE FROM wp_options WHERE option_name = 'use_smilies';").await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let body = r#"{"use_smilies":true}"#;
    let pending = planned(&site, "POST", "/?rest_route=/wp/v2/settings", body).await;
    let ctx = crate::rest::writes::context(&site, &pending.plan, now());
    let writer = site.writer.as_ref().unwrap();
    let outcome = crate::rest::writes::act(
        writer.begin().await,
        &pending.plan,
        (&ctx, &[], &[]),
        outbox(),
    )
    .await;
    assert_eq!(outcome.unwrap(), Outcome::Cached(Vec::new()));
    fresh().await;
}

/// The terms' and settings' writes leave the rows PHP's leave.
#[tokio::test(flavor = "multi_thread")]
async fn term_and_settings_writes_are_php_s() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let writes = [
        (
            "rest-categories-create",
            "POST",
            "/?rest_route=/wp/v2/categories",
            r#"{"name":"News","description":"<b>Fresh</b> <script>x()</script>","slug":"the news","parent":1}"#,
        ),
        (
            "rest-categories-update",
            "PUT",
            "/?rest_route=/wp/v2/categories/1",
            r#"{"name":"Renamed","description":"Desc","slug":"renamed"}"#,
        ),
        (
            "rest-settings-update",
            "POST",
            "/?rest_route=/wp/v2/settings",
            r#"{"title":"New <b>title</b> & co","posts_per_page":null,"use_smilies":false,"start_of_week":"3","timezone":"Europe/Paris","site_logo":5,"language":""}"#,
        ),
    ];
    planned_writes_are_php_s(&site, &writes).await;
    // A tag the setup adds to post 1, deleted.
    let mut pending = planned(&site, "PUT", "/?rest_route=/wp/v2/categories/1", "{}").await;
    let writer = Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let setup = async |conn: &mut hyscribe_db::Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let args = hyscribe_write::terms::TermArgs::default();
        let tag = hyscribe_write::terms::wp_insert_term(&mut write, PostTag, b"Tagged", &args);
        let tag = tag.await.unwrap().term_id;
        let terms = [hyscribe_write::terms::TermRef::Id(tag)];
        let set = hyscribe_write::terms::wp_set_object_terms(&mut write, 1, &terms, PostTag, false);
        set.await.unwrap();
        write.commit().await.unwrap();
        Ok::<_, String>(tag)
    };
    let action = async |conn: &mut hyscribe_db::Connection, tag| {
        pending.plan.write = hyscribe_rest::Write::DeleteTerm("post_tag", tag);
        let ctx = crate::rest::writes::context(&site, &pending.plan, now());
        let outcome = acted(conn, &pending.plan, &ctx).await;
        assert_eq!(outcome, Outcome::Written(tag));
        Ok(())
    };
    let report = check_writes(&fixture_database(), "rest-tags-delete", setup, action).await;
    report.unwrap();
}

/// The posts controller ignores the error from handle_featured_media().
/// Post 9606 already has attachment 9605 as its thumbnail.
#[tokio::test(flavor = "multi_thread")]
async fn missing_and_unchanged_featured_images_leave_the_post_saved() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with(include_str!(
        "../../../../../reference/rest/editor-saves.sql"
    ))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let (cookie, nonce) = log_in_as(&site, "admin", 1).await;
    for (route, image, title) in [
        ("/9606", 99999, "Missing"),
        ("/9606", 9605, "Unchanged"),
        ("", 99999, "Created"),
    ] {
        let request = axum::http::Request::post(format!("/?rest_route=/wp/v2/posts{route}"))
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &cookie)
            .header("x-wp-nonce", &nonce)
            .header(header::CONTENT_TYPE, "application/json");
        let json = format!(r#"{{"featured_media":{image},"title":"{title}"}}"#);
        let response = send(&site, request, &json).await;
        let status = response.status();
        let response = body(response).await;
        let created = route.is_empty();
        assert_eq!(
            status.as_u16(),
            if created { 201 } else { 200 },
            "{response}"
        );
        let result = hyscribe_phpser::json_decode(response.as_bytes()).unwrap();
        let id = result.get_str("id").unwrap().to_int().unsigned_abs();
        let post = site.db.post(id).await.unwrap().unwrap();
        assert_eq!(post.title, title.as_bytes());
        let thumbnail = site.db.post_meta(id, "_thumbnail_id").await.unwrap();
        assert_eq!(thumbnail, (!created).then(|| b"9605".to_vec()));
        let shown = result.get_str("featured_media").unwrap().to_int();
        assert_eq!(shown, if created { 0 } else { 9605 });
    }
}

/// The block editor's saves leave the rows PHP's leave
/// (`reference/writes/actions-editor.php`), each over
/// `reference/rest/editor-saves.sql`.
#[tokio::test(flavor = "multi_thread")]
async fn editor_saves_are_php_s() {
    let state = include_str!("../../../../../reference/rest/editor-saves.sql");
    let setup = state.split("\n-- cleanup\n").next().unwrap();
    let para =
        |text: &str| format!(r#"<!-- wp:paragraph -->\n<p>{text}</p>\n<!-- /wp:paragraph -->"#);
    let hello = para(
        "Welcome to WordPress. This is your first post. Edit or delete it, then start writing!",
    );
    let (drafted, friends) = (para("Drafted in the editor."), para("For friends."));
    let post = |id: u64| format!("/?rest_route=/wp/v2/posts/{id}");
    let saves = [
        (
            "editor-save-draft",
            post(9601),
            format!(
                r#"{{"id":9601,"title":"First draft","content":"{drafted}","status":"draft"}}"#
            ),
        ),
        (
            "editor-publish",
            post(9601),
            format!(
                r#"{{"id":9601,"title":"Published from the editor","content":"{drafted}","status":"publish"}}"#
            ),
        ),
        (
            "editor-schedule",
            post(9601),
            format!(
                r#"{{"id":9601,"title":"Scheduled","content":"{drafted}","date":"2030-06-01T09:30:00","status":"future"}}"#
            ),
        ),
        (
            "editor-update",
            post(1),
            format!(
                r#"{{"id":1,"title":"Hello edited","content":"{}"}}"#,
                para("Edited in the editor.")
            ),
        ),
        (
            "editor-unschedule",
            post(9604),
            format!(
                r#"{{"id":9604,"status":"draft","date":null,"content":"{}"}}"#,
                para("Coming up.")
            ),
        ),
        (
            "editor-private",
            post(9606),
            format!(r#"{{"id":9606,"status":"private","password":"","content":"{friends}"}}"#),
        ),
        (
            "editor-featured-image",
            post(1),
            format!(r#"{{"id":1,"featured_media":9605,"content":"{hello}"}}"#),
        ),
        (
            "editor-format",
            post(1),
            format!(r#"{{"id":1,"format":"gallery","content":"{hello}"}}"#),
        ),
        (
            "editor-format-standard",
            post(9606),
            format!(r#"{{"id":9606,"format":"standard","content":"{friends}"}}"#),
        ),
        (
            "editor-terms",
            post(1),
            format!(r#"{{"id":1,"categories":[1,9602],"tags":[9601],"content":"{hello}"}}"#),
        ),
        (
            "editor-page-template",
            "/?rest_route=/wp/v2/pages/2".into(),
            r#"{"id":2,"template":"page-no-title","parent":9607}"#.into(),
        ),
    ];
    let writes: Vec<_> = saves
        .iter()
        .map(|(golden, target, body)| (*golden, "PUT", target.clone(), body.as_str()))
        .collect();
    oracle_writes(state, setup, |_| false, &writes).await;
}

/// PHP's answers to the block editor's saves with `meta` and of password
/// protected and sticky posts, over `reference/rest/editor-meta.sql`: what
/// PHP refuses of a footnotes value once the post is written answers 501 to
/// those who may edit the post.
#[tokio::test(flavor = "multi_thread")]
async fn editor_meta_saves_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/editor-meta.tsv");
    let state = include_str!("../../../../../reference/rest/editor-meta.sql");
    let editors: &[&str] = &["administrator", "editor"];
    let unported = [
        (r#"{"id":9702,"meta":{"footnotes":5}}"#, editors),
        (r#"{"id":9702,"meta":{"footnotes":["x"]}}"#, editors),
        (r#"{"id":9702,"meta":{"footnotes":true}}"#, editors),
        (
            r#"{"id":9702,"meta":{"footnotes":"[{\"content\":[\"x\"],\"id\":\"a\"}]"}}"#,
            editors,
        ),
    ];
    assert_eq!(
        writes_match_php(golden, state, &unported).await,
        (6 * 42, 4 * 2)
    );
}

/// A protected post is not made sticky with a post password cookie that is
/// not its password's.
#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_post_password_cookie_makes_no_post_sticky() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let state = include_str!("../../../../../reference/rest/editor-meta.sql");
    fresh_with(state).await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let (cookie, nonce) = log_in_as(&site, "admin", 1).await;
    let hash = crate::login::Names::new(&site).hash;
    let cookie = format!("{cookie}; wp-postpass_{hash}=%24P%24Bwhatever");
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/index.php?rest_route=/wp/v2/posts/9705&_locale=user")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookie)
        .header("x-wp-nonce", nonce)
        .header("x-http-method-override", "PUT")
        .header(header::CONTENT_TYPE, "application/json");
    let response = send(&site, request, r#"{"id":9705,"sticky":true}"#).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

/// The footnotes saves leave the rows PHP's leave, with the revisions they
/// make (`reference/writes/actions-editor.php`), each over
/// `reference/rest/editor-meta.sql`.
#[tokio::test(flavor = "multi_thread")]
async fn editor_meta_saves_are_php_s() {
    let state = include_str!("../../../../../reference/rest/editor-meta.sql");
    let setup = state.split("\n-- cleanup\n").next().unwrap();
    let meta = |footnotes: &str| format!(r#""meta":{{"footnotes":{footnotes}}}"#);
    let note = |id: &str, content: &str| {
        meta(&format!(
            r#""[{{\"content\":\"{content}\",\"id\":\"{id}\"}}]""#
        ))
    };
    let noted = r#"<!-- wp:paragraph -->\n<p>Noted again.</p>\n<!-- /wp:paragraph -->"#;
    let kses = meta(
        r#""[{\"content\":\"Bad <script>x()</script><em>ok</em> caf\\u00e9 / <a href=\\\"https://x.test/\\\" onclick=\\\"y()\\\">l</a>\",\"id\":\"AB 12!\"},{\"content\":\"\",\"id\":\"e\"},{\"content\":\"no id\"},{\"id\":\"no-content\"},{\"content\":\"kept\",\"id\":7}]""#,
    );
    let post = |id: u64| format!("/?rest_route=/wp/v2/posts/{id}");
    let saves = [
        (
            "editor-meta-footnotes",
            post(9701),
            format!(
                r#"{{"content":"<!-- wp:paragraph -->\n<p>Noted now.</p>\n<!-- /wp:paragraph -->",{}}}"#,
                note("n1", "A <b>note</b>")
            ),
        ),
        (
            "editor-meta-first",
            post(9701),
            format!("{{{}}}", note("n1", "First")),
        ),
        ("editor-meta-kses", post(9701), format!("{{{kses}}}")),
        (
            "editor-meta-changed",
            post(9702),
            format!("{{{}}}", note("a1", "New")),
        ),
        (
            "editor-meta-same",
            post(9702),
            format!("{{{}}}", note("a1", "Old")),
        ),
        (
            "editor-meta-content",
            post(9702),
            format!(r#"{{"content":"{noted}",{}}}"#, note("a1", "Newer")),
        ),
        (
            "editor-meta-reset",
            post(9702),
            format!("{{{}}}", meta("null")),
        ),
        (
            "editor-meta-empty",
            post(9702),
            format!("{{{}}}", meta(r#""""#)),
        ),
        (
            "editor-meta-page",
            "/?rest_route=/wp/v2/pages/9704".into(),
            format!("{{{}}}", note("g1", "On a page")),
        ),
        (
            "editor-meta-create",
            "/?rest_route=/wp/v2/posts".into(),
            format!(
                r#"{{"title":"Created","status":"draft",{}}}"#,
                note("b1", "Born")
            ),
        ),
        (
            "editor-meta-create-page",
            "/?rest_route=/wp/v2/pages".into(),
            format!(
                r#"{{"title":"A page","status":"draft",{}}}"#,
                note("c1", "Page born")
            ),
        ),
        (
            "editor-meta-pattern",
            "/?rest_route=/wp/v2/blocks/9707".into(),
            format!("{{{}}}", note("p1", "Pattern new")),
        ),
        (
            "editor-meta-pattern-reset",
            "/?rest_route=/wp/v2/blocks/9707".into(),
            r#"{"meta":{"footnotes":null,"wp_pattern_sync_status":"unsynced"}}"#.into(),
        ),
        (
            "editor-meta-create-pattern",
            "/?rest_route=/wp/v2/blocks".into(),
            r#"{"title":"Fresh pattern","status":"publish","meta":{"footnotes":"[{\"content\":\"Fresh\",\"id\":\"f1\"}]","wp_pattern_sync_status":"unsynced"}}"#.into(),
        ),
    ];
    let writes: Vec<_> = saves
        .iter()
        .map(|(golden, target, body)| (*golden, "POST", target.clone(), body.as_str()))
        .collect();
    oracle_writes(state, setup, |_| false, &writes).await;
}

/// PHP's answers to the autosaves, over `reference/rest/autosaves.sql`,
/// with `meta`, not ported for posts, answered 501.
#[tokio::test(flavor = "multi_thread")]
async fn autosaves_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/autosaves.tsv");
    let state = include_str!("../../../../../reference/rest/autosaves.sql");
    assert_eq!(writes_match_php(golden, state, &[]).await, (6 * 10, 6));
}

/// PHP's answers to the templates' and template parts' writes, over
/// `reference/rest/template-writes.sql`.
#[tokio::test(flavor = "multi_thread")]
async fn template_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/template-writes.tsv");
    let state = include_str!("../../../../../reference/rest/template-writes.sql");
    // A template its slug would title after the page it names, which the
    // read path does not port.
    let titled = r#"{"slug":"page-about-us","title":"page-about-us","content":"x"}"#;
    let single = r#"{"slug":"single-post-hello-world","title":"single-post-hello-world","status":"publish","is_wp_suggestion":true}"#;
    let archive = r#"{"slug":"category-uncategorized","title":"","description":"","status":"publish","is_wp_suggestion":true,"content":"x"}"#;
    let unported: [(&str, &[&str]); 3] = [
        (titled, &["administrator"]),
        (single, &["administrator"]),
        (archive, &["administrator"]),
    ];
    assert_eq!(
        writes_match_php(golden, state, &unported).await,
        (6 * 49, 3)
    );
}

/// PHP's answers to the global styles saves of
/// `reference/rest/global-styles-writes.list`, their insecure values gone.
#[tokio::test(flavor = "multi_thread")]
async fn global_styles_writes_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/global-styles-writes.tsv");
    let state = include_str!("../../../../../reference/rest/global-styles-writes.sql");
    assert_eq!(writes_match_php(golden, state, &[]).await, (6 * 16, 0));
}

/// The answers to what a write comes to past the goldens: a created
/// template not found, a template gone before its answer, a refusal of an
/// update, a revert or a delete, and an autosave of an empty draft, which
/// PHP refuses with an error of no status; and the plans not ported.
#[tokio::test(flavor = "multi_thread")]
async fn written_answers_past_the_goldens() {
    let state = include_str!("../../../../../reference/rest/template-writes.sql");
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with(state).await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let templates = |path: &str| format!("/?rest_route=/wp/v2/templates{path}");
    let index = templates("/twentytwentyfive//index");
    let cases = [
        (
            ("POST", templates(""), r#"{"slug":"lost","title":"Lost"}"#),
            Outcome::Written(1),
            (400, "rest_template_insert_error"),
        ),
        (
            ("POST", templates(""), r#"{"slug":"plain"}"#),
            Outcome::Refused("empty_content"),
            (400, "empty_content"),
        ),
        (
            (
                "POST",
                templates("/twentytwentyfive//my-custom"),
                r#"{"title":"x"}"#,
            ),
            Outcome::Refused("rest_cannot_delete"),
            (500, "rest_cannot_delete"),
        ),
        // Text `wpdb` refuses, which PHP answers as no template found.
        (
            (
                "POST",
                templates("/twentytwentyfive//my-custom"),
                r#"{"title":"x"}"#,
            ),
            Outcome::InvalidText(String::new()),
            (501, ""),
        ),
        (
            (
                "POST",
                "/?rest_route=/wp/v2/global-styles/741".to_string(),
                r#"{"title":"x"}"#,
            ),
            Outcome::InvalidText(String::new()),
            (501, ""),
        ),
        (
            ("DELETE", templates("/twentytwentyfive//my-custom"), ""),
            Outcome::Refused("rest_cannot_delete"),
            (500, "rest_cannot_delete"),
        ),
        (
            ("POST", index.clone(), r#"{"source":"theme"}"#),
            Outcome::Written(711),
            (200, r#""source":"custom""#),
        ),
        // Reverting a template already on its theme file deletes nothing and
        // answers the template, whatever the write says of post 0.
        (
            (
                "POST",
                templates("/twentytwentyfive//search"),
                r#"{"source":"theme"}"#,
            ),
            Outcome::Refused("rest_cannot_delete"),
            (200, r#""source":"theme""#),
        ),
    ];
    for ((method, target, body), outcome, (status, code)) in cases {
        let (found, text) = answered(&site, (method, &target, body), outcome).await;
        let what = format!("{method} {target} {body}");
        assert_eq!(found, status, "{what}");
        assert!(text.contains(code), "{what}");
    }
    let unported = [
        // A template its slug would title after the page it names.
        (
            "POST",
            templates(""),
            r#"{"slug":"page-sample-page","content":"x"}"#,
        ),
        // Reverting a template with no theme file.
        (
            "POST",
            templates("/twentytwentyfive//my-custom"),
            r#"{"source":"theme"}"#,
        ),
        // A pattern the theme does not have.
        (
            "POST",
            templates(""),
            r#"{"slug":"x","content":"<!-- wp:pattern {\"slug\":\"core/x\"} /-->"}"#,
        ),
    ];
    let (cookie, nonce) = log_in(&site).await;
    for (method, target, body) in unported {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(&target)
            .header(header::COOKIE, &cookie)
            .header("x-wp-nonce", &nonce)
            .header(header::CONTENT_TYPE, "application/json");
        let response = send(&site, request, body).await;
        assert_eq!(
            response.status(),
            StatusCode::NOT_IMPLEMENTED,
            "{target} {body}"
        );
    }
    let autosaves = include_str!("../../../../../reference/rest/autosaves.sql");
    fresh_with(autosaves).await;
    let site = saves_site(dir.path()).await;
    let page = "/?rest_route=/wp/v2/pages/863/autosaves";
    let empty = answered(
        &site,
        ("POST", page, "{}"),
        Outcome::Refused("empty_content"),
    );
    assert_eq!(empty.await, (501, String::new()));
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/?rest_route=/wp/v2/blocks/853/autosaves")
        .header(header::COOKIE, &cookie)
        .header("x-wp-nonce", &nonce)
        .header(header::CONTENT_TYPE, "application/json");
    let meta = r#"{"meta":{"wp_pattern_sync_status":"partial"}}"#;
    fresh_with(include_str!(
        "../../../../../reference/rest/site-writes.sql"
    ))
    .await;
    let site = saves_site(dir.path()).await;
    let response = send(&site, request, meta).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    // A pattern, which is not viewable, has no preview link.
    let pattern = r#"{"title":"Pattern autosaved"}"#;
    let target = "/?rest_route=/wp/v2/blocks/853/autosaves";
    let login = (cookie.clone(), nonce.clone());
    let (status, text) = sent_as(&site, &login, ("POST", target, pattern)).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    fresh().await;
}

/// The administrator's `method target` with the JSON `body` sent to
/// `site`, logged in as the cookie and nonce say: its status and body.
async fn sent_as(
    site: &Arc<Site>,
    (cookie, nonce): &(String, String),
    (method, target, sent): (&str, &str, &str),
) -> (StatusCode, String) {
    let request = axum::http::Request::builder()
        .method(method)
        .uri(target)
        .header(header::COOKIE, cookie)
        .header("x-wp-nonce", nonce)
        .header(header::CONTENT_TYPE, "application/json");
    let response = send(site, request, sent).await;
    let status = response.status();
    (status, body(response).await)
}

/// Templates past the goldens, over `reference/rest/template-writes.sql`
/// with a template its slug would title, which reads 501, and one naming a
/// pattern the theme does not have: what PHP answers with its errors, and
/// what is not ported, 501, before anything is written.
#[tokio::test(flavor = "multi_thread")]
async fn template_writes_past_the_goldens() {
    let state = include_str!("../../../../../reference/rest/template-writes.sql");
    let more = "INSERT INTO wp_posts (ID, post_author, post_content, post_title, post_excerpt, \
        post_status, post_name, post_type, to_ping, pinged, post_content_filtered) VALUES \
        (770, 1, 'x', '', '', 'publish', 'single-post-hello-world', 'wp_template', '', '', ''), \
        (771, 1, '<!-- wp:pattern {\"slug\":\"core/x\"} /-->', 'Odd', '', 'publish', 'my-odd', \
        'wp_template', '', '', ''); \
        INSERT INTO wp_term_relationships VALUES (770, 711, 0), (771, 711, 0);\n-- cleanup\n";
    // Counts hooks fired in the whole process, so no other writing test runs.
    let _saves = crate::admin::tests::SAVES.alone().await;
    fresh_with(&format!(
        "{}{more}",
        state.split("\n-- cleanup\n").next().unwrap()
    ))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let login = log_in(&site).await;
    let at = |path: &str| format!("/?rest_route=/wp/v2/{path}");
    let foreign = r#"{"content":"<!-- wp:pattern {\"slug\":\"core/x\"} /-->"}"#;
    let cases = [
        (
            "POST",
            at("templates/twentytwentyfive//single-post-hello-world"),
            r#"{"title":"x"}"#,
            501,
        ),
        (
            "DELETE",
            at("templates/twentytwentyfive//single-post-hello-world"),
            "",
            501,
        ),
        (
            "DELETE",
            at("templates/twentytwentyfive//my-odd&force=true"),
            "",
            501,
        ),
        (
            "POST",
            at("templates/twentytwentyfive//my-custom"),
            foreign,
            501,
        ),
        (
            "PATCH",
            at("templates/twentytwentyfive//my-custom"),
            r#"{"author":999}"#,
            400,
        ),
        (
            "POST",
            at("templates/twentytwentyfive//my-custom"),
            r#"{"content":{}}"#,
            200,
        ),
        (
            "PATCH",
            at("template-parts/twentytwentyfive//header"),
            r#"{"title":"Head"}"#,
            200,
        ),
    ];
    for (method, target, body, status) in cases {
        let (found, text) = sent_as(&site, &login, (method, &target, body)).await;
        assert_eq!(found.as_u16(), status, "{method} {target} {body}: {text}");
    }
    // `rest_after_insert_{$post_type}` fires once a template or part is
    // written, as the write tests one at a time leave it alone.
    let fired = || {
        let fired = hyscribe_model::hooks::FIRED.lock().unwrap();
        fired
            .iter()
            .filter(|hook| hook.starts_with("rest_after_insert_wp_template"))
            .count()
    };
    let before = fired();
    let parts = at("template-parts");
    let created = (
        "POST",
        parts.as_str(),
        r#"{"slug":"fired","title":"Fired"}"#,
    );
    assert_eq!(sent_as(&site, &login, created).await.0, StatusCode::CREATED);
    assert_eq!(fired(), before + 1);
    fresh().await;
}

/// Autosaves past the goldens: a template, which an autosave does not
/// port, and the author's draft emptied, which PHP refuses with an error of
/// no status; an empty template is no template.
#[tokio::test(flavor = "multi_thread")]
async fn autosaves_past_the_goldens() {
    let state = include_str!("../../../../../reference/rest/autosaves.sql");
    let unlocked = format!(
        "{}\nDELETE FROM wp_postmeta WHERE post_id = 866;\n-- cleanup\n",
        state.split("\n-- cleanup\n").next().unwrap()
    );
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with(&unlocked).await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let login = log_in(&site).await;
    let autosaves = "/?rest_route=/wp/v2/posts/866/autosaves";
    for (body, status) in [
        (r#"{"template":"single"}"#, 501),
        (r#"{"title":""}"#, 501),
        (r#"{"template":"","title":"Kept"}"#, 200),
    ] {
        let (found, text) = sent_as(&site, &login, ("POST", autosaves, body)).await;
        assert_eq!(found.as_u16(), status, "{body}: {text}");
    }
    // A form's text that is not UTF-8, which `wpdb` refuses.
    let (cookie, nonce) = &login;
    let request = axum::http::Request::builder()
        .method("POST")
        .uri(autosaves)
        .header(header::COOKIE, cookie)
        .header("x-wp-nonce", nonce)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    let response = send(&site, request, "title=a%FFb").await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    fresh().await;
}

/// The INSERTs of a list's `state`, which a write oracle action adds first.
fn inserts(state: &str) -> String {
    let lines = state
        .lines()
        .filter(|line| line.starts_with("INSERT INTO "));
    lines.collect::<Vec<_>>().join("\n")
}

/// The synced patterns' sync status and categories leave the rows PHP's
/// leave, over all of `reference/rest/site-writes.sql`.
#[tokio::test(flavor = "multi_thread")]
async fn pattern_writes_are_php_s() {
    let state = include_str!("../../../../../reference/rest/site-writes.sql");
    let in_two = r#"{"title":"In two","content":"<!-- wp:paragraph -->\n<p>Two</p>\n<!-- /wp:paragraph -->","status":"publish","wp_pattern_category":[861,862,999],"meta":{"other":"x","wp_pattern_sync_status":"partial"}}"#;
    let blocks = |path: &str| format!("/?rest_route=/wp/v2/blocks{path}");
    let writes = [
        (
            "rest-blocks-create-unsynced",
            "POST",
            blocks(""),
            r#"{"title":"Unsynced","meta":{"wp_pattern_sync_status":"unsynced"}}"#,
        ),
        ("rest-blocks-create-categorised", "POST", blocks(""), in_two),
        (
            "rest-blocks-categories",
            "POST",
            blocks("/853"),
            r#"{"wp_pattern_category":[862]}"#,
        ),
        (
            "rest-blocks-draft-meta",
            "POST",
            blocks("/854"),
            r#"{"meta":{"wp_pattern_sync_status":"partial"},"wp_pattern_category":[861]}"#,
        ),
        (
            "rest-blocks-delete-categorised",
            "DELETE",
            blocks("/853&force=true"),
            "",
        ),
    ];
    let bare = |golden: &str| golden == "rest-blocks-create-unsynced";
    oracle_writes(state, &inserts(state), bare, &writes).await;
}

/// The templates' and parts' writes leave the rows PHP's leave, over
/// `reference/rest/template-writes.sql`.
#[tokio::test(flavor = "multi_thread")]
async fn template_writes_are_php_s() {
    let state = include_str!("../../../../../reference/rest/template-writes.sql");
    let paragraph =
        |text: &str| format!(r#""<!-- wp:paragraph -->\n<p>{text}</p>\n<!-- /wp:paragraph -->""#);
    let templates = |path: &str| format!("/?rest_route=/wp/v2/templates{path}");
    let parts = |path: &str| format!("/?rest_route=/wp/v2/template-parts{path}");
    let mine = format!(
        r#"{{"slug":"my-template","title":"My template","content":{},"description":"Made here"}}"#,
        paragraph("Mine")
    );
    let side = format!(
        r#"{{"slug":"my-sidebar","title":"My sidebar","area":"header","content":{}}}"#,
        paragraph("Side")
    );
    let customised = format!(r#"{{"content":{}}}"#, paragraph("Customised"));
    let foot = format!(r#"{{"content":{}}}"#, paragraph("Foot"));
    let again = format!(
        r#"{{"title":"Index again","content":{}}}"#,
        paragraph("Changed")
    );
    let writes = [
        (
            "rest-templates-create",
            "POST",
            templates(""),
            mine.as_str(),
        ),
        (
            "rest-templates-create-suggested",
            "POST",
            templates(""),
            r#"{"slug":"page-about","title":{"raw":"About"},"content":{"raw":"<!-- wp:post-content /-->"},"author":1,"is_wp_suggestion":true}"#,
        ),
        (
            "rest-templates-create-taken",
            "POST",
            templates(""),
            r#"{"slug":"my-custom","title":"Again","content":"<!-- wp:post-title /-->"}"#,
        ),
        ("rest-template-parts-create", "POST", parts(""), &side),
        (
            "rest-template-parts-create-area",
            "POST",
            parts(""),
            r#"{"slug":"odd-part","title":"Odd","area":"bogus"}"#,
        ),
        (
            "rest-templates-customise",
            "POST",
            templates("/twentytwentyfive//page"),
            &customised,
        ),
        (
            "rest-template-parts-customise",
            "PUT",
            parts("/twentytwentyfive//footer"),
            &foot,
        ),
        (
            "rest-templates-update",
            "POST",
            templates("/twentytwentyfive//index"),
            &again,
        ),
        (
            "rest-template-parts-update",
            "PATCH",
            parts("/twentytwentyfive//header"),
            r#"{"area":"footer","description":"Moved"}"#,
        ),
        (
            "rest-templates-revert",
            "POST",
            templates("/twentytwentyfive//page-no-title"),
            r#"{"source":"theme"}"#,
        ),
        (
            "rest-templates-trash",
            "DELETE",
            templates("/twentytwentyfive//my-custom"),
            "",
        ),
        (
            "rest-templates-delete",
            "DELETE",
            templates("/twentytwentyfive//my-custom&force=true"),
            "",
        ),
        (
            "rest-template-parts-delete",
            "DELETE",
            parts("/twentytwentyfive//header&force=1"),
            "",
        ),
    ];
    oracle_writes(state, &inserts(state), |_| false, &writes).await;
}

/// The autosaves leave the rows PHP's leave, over
/// `reference/rest/autosaves.sql`: a draft of the user's updated, their
/// old autosave updated, and a new one.
#[tokio::test(flavor = "multi_thread")]
async fn autosaves_are_php_s() {
    let state = include_str!("../../../../../reference/rest/autosaves.sql");
    let saved = |title: &str, text: &str, excerpt: &str| {
        format!(
            r#"{{"title":"{title}","content":"<!-- wp:paragraph -->\n<p>{text}</p>\n<!-- /wp:paragraph -->"{excerpt}}}"#
        )
    };
    let autosaves = |path: &str| format!("/?rest_route=/wp/v2/{path}/autosaves");
    let page = saved("Page autosaved", "Page words", "");
    let held = saved("Held, autosaved", "Held", "");
    let other = saved("Draft autosaved", "Later words", r#","excerpt":"""#);
    let again = saved("Published", "Out there, changed", r#","excerpt":"""#);
    let writes = [
        (
            "rest-autosaves-draft",
            "POST",
            autosaves("pages/863"),
            page.as_str(),
        ),
        ("rest-autosaves-new", "POST", autosaves("posts/866"), &held),
        (
            "rest-autosaves-other",
            "POST",
            autosaves("posts/861"),
            &other,
        ),
        (
            "rest-autosaves-again",
            "POST",
            autosaves("posts/862"),
            &again,
        ),
    ];
    oracle_writes(state, &inserts(state), |_| false, &writes).await;
}

/// Without a writer, a write past its checks is refused as hs-admin
/// refuses one.
#[tokio::test(flavor = "multi_thread")]
async fn shadow_mode_refuses_writes() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(false, dir.path()).await;
    let (cookie, nonce) = log_in(&site).await;
    let ask = |target: &str| {
        axum::http::Request::builder()
            .method("POST")
            .uri(target)
            .header(header::COOKIE, &cookie)
            .header("x-wp-nonce", &nonce)
            .header(header::CONTENT_TYPE, "application/json")
    };
    // A settings update giving none writes nothing, so it is answered.
    let none = send(&site, ask("/?rest_route=/wp/v2/settings"), "{}").await;
    assert_eq!(none.status(), StatusCode::OK);
    let response = send(
        &site,
        ask("/?rest_route=/wp/v2/posts"),
        r#"{"title":"Kept out"}"#,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let message = hyscribe_admin::login::READ_ONLY;
    let json = format!(
        r#"{{"code":"wp_die","message":"{message}","data":{{"status":403}},"additional_errors":[]}}"#
    );
    assert_eq!(body(response).await, json);
}

/// A write the database refuses answers the error page, and a trash or
/// deletion the post is already past writes nothing: each leaves the
/// database as it was.
#[tokio::test(flavor = "multi_thread")]
async fn writes_stop_short() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let (cookie, nonce) = log_in(&site).await;
    let ask = |method: &str, target: &str| {
        axum::http::Request::builder()
            .method(method)
            .uri(target)
            .header(header::COOKIE, &cookie)
            .header("x-wp-nonce", &nonce)
            .header(header::CONTENT_TYPE, "application/json")
    };
    // Planned, then trashed and deleted by another request first.
    let trash = planned(&site, "DELETE", "/?rest_route=/wp/v2/posts/1", "").await;
    let delete = planned(&site, "DELETE", "/?rest_route=/wp/v2/posts/1&force=1", "").await;
    let gone = send(
        &site,
        ask("DELETE", "/?rest_route=/wp/v2/posts/1&force=1"),
        "",
    )
    .await;
    assert_eq!(gone.status(), StatusCode::OK);
    let writer = site.writer.as_ref().unwrap();
    for pending in [trash, delete] {
        let ctx = crate::rest::writes::context(&site, &pending.plan, now());
        let outcome = crate::rest::writes::act(
            writer.begin().await,
            &pending.plan,
            (&ctx, &[], &[]),
            outbox(),
        )
        .await;
        assert_eq!(outcome.unwrap(), Outcome::Refused("rest_cannot_delete"));
    }
    // A database the writer refuses: its version is not supported.
    let mut write = writer.begin().await.unwrap();
    write.update_option("db_version", b"1").await.unwrap();
    write.commit().await.unwrap();
    let response = send(
        &site,
        ask("POST", "/?rest_route=/wp/v2/posts"),
        r#"{"title":"x"}"#,
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    fresh().await;
}

/// Every row of the posts, their meta and the terms in `wordpress_saves`,
/// without the posts' dates.
async fn site_rows() -> Vec<String> {
    let mut conn = saves_conn().await;
    let mut rows = Vec::new();
    for sql in [
        "SELECT CONCAT_WS('|', ID, post_author, post_content, post_title, post_excerpt, \
         post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, \
         post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, \
         comment_count) FROM wp_posts ORDER BY ID",
        "SELECT CONCAT_WS('|', meta_id, post_id, meta_key, meta_value) FROM wp_postmeta \
         ORDER BY meta_id",
        "SELECT CONCAT_WS('|', term_id, name, slug, term_group) FROM wp_terms ORDER BY term_id",
        "SELECT CONCAT_WS('|', term_taxonomy_id, term_id, taxonomy, description, parent, count) \
         FROM wp_term_taxonomy ORDER BY term_taxonomy_id",
        "SELECT CONCAT_WS('|', object_id, term_taxonomy_id, term_order) \
         FROM wp_term_relationships ORDER BY object_id, term_taxonomy_id",
    ] {
        let query = sqlx::query_scalar::<_, Vec<u8>>(sqlx::AssertSqlSafe(sql));
        let found = query.fetch_all(&mut conn).await.unwrap();
        rows.extend(found.into_iter().map(|row| String::from_utf8(row).unwrap()));
    }
    rows
}

/// A JSON object of `fields`.
fn json_object(fields: &[(&str, Value)]) -> String {
    let fields = fields
        .iter()
        .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value.clone()))
        .collect();
    String::from_utf8(hyscribe_phpser::json_encode(&Value::Array(fields)).unwrap()).unwrap()
}

/// The site editor's saves of `reference/site-edits/save.php` sent to
/// HyScribe leave the rows PHP left (`reference/site-edits/content.sql`)
/// but for their dates, from the global styles post the site editor's
/// first view writes.
#[tokio::test(flavor = "multi_thread")]
async fn site_editor_saves_leave_php_s_rows() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let edits = include_str!("../../../../../reference/site-edits/content.sql");
    fresh_with(edits).await;
    let php = site_rows().await;
    let styles = styles_rows();
    // The global styles post as the site editor's first view writes it.
    let first = r#"UPDATE wp_posts SET post_content = '{"version":3,"isGlobalStylesUserThemeJSON":true}' WHERE ID = 4;"#;
    fresh_with(&[styles.join("\n").as_str(), first].join("\n")).await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let (cookie, nonce) = log_in(&site).await;
    let asked = |method: &'static str, route: String, body: String| {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(format!("/?rest_route={route}"))
            .header(header::COOKIE, &cookie)
            .header("x-wp-nonce", &nonce)
            .header(header::CONTENT_TYPE, "application/json");
        let site = Arc::clone(&site);
        async move {
            let response = send(&site, request, &body).await;
            let status = response.status();
            let body = super::body(response).await;
            assert!(status.is_success(), "{route}: {status} {body}");
            hyscribe_phpser::json_decode(body.as_bytes()).unwrap()
        }
    };
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let paragraph =
        |words: &str| format!("<!-- wp:paragraph -->\n<p>{words}</p>\n<!-- /wp:paragraph -->");
    let saved = |route: &str, content: String| {
        let id = route.rsplit_once('/').map_or("", |(_, id)| id);
        let id = format!("twentytwentyfive/{id}");
        let body = json_object(&[("id", text(&id)), ("content", text(&content))]);
        asked("POST", route.to_string(), body)
    };
    let links = [
        r#"<!-- wp:navigation-link {"label":"Sample Page","type":"page","id":2,"url":"http://127.0.0.1:8081/?page_id=2","kind":"post-type"} /-->"#,
        r#"<!-- wp:navigation-link {"label":"Elsewhere","url":"https://example.com/","kind":"custom"} /-->"#,
    ];
    let decoded = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let styles = json_object(&[
        ("id", Value::Int(4)),
        (
            "settings",
            decoded(
                r##"{"color":{"palette":{"custom":[{"color":"#a1b2c3","name":"Brand","slug":"custom-brand"}]}}}"##,
            ),
        ),
        (
            "styles",
            decoded(
                r#"{"color":{"background":"var:preset|color|accent-2","text":"var:preset|color|contrast"},"typography":{"lineHeight":"1.7"},"elements":{"link":{"color":{"text":"var:preset|color|custom-brand"}}},"blocks":{"core/paragraph":{"typography":{"fontSize":"var:preset|font-size|large"}}},"css":"body{letter-spacing:0.01em}"}"#,
            ),
        ),
    ]);
    asked("POST", "/wp/v2/global-styles/4".into(), styles).await;
    let menu = json_object(&[
        ("title", text("Main menu")),
        ("status", text("publish")),
        ("content", text(&links.join("\n\n"))),
    ]);
    let menu = asked("POST", "/wp/v2/navigation".into(), menu).await;
    let menu = menu.get_str("id").unwrap().to_int();
    let mut opened = Vec::new();
    for route in [
        "/wp/v2/template-parts/twentytwentyfive//header",
        "/wp/v2/templates/twentytwentyfive//home",
        "/wp/v2/templates/twentytwentyfive//single",
    ] {
        let answer = asked("GET", format!("{route}&context=edit"), String::new()).await;
        let content = answer.get_str("content").unwrap().get_str("raw").unwrap();
        opened.push(String::from_utf8(content.to_php_string()).unwrap());
    }
    let header = opened[0].replacen(
        "<!-- wp:navigation {",
        &format!("<!-- wp:navigation {{\"ref\":{menu},"),
        1,
    );
    saved("/wp/v2/template-parts/twentytwentyfive//header", header).await;
    let footer = paragraph("Edited footer");
    saved("/wp/v2/template-parts/twentytwentyfive//footer", footer).await;
    for (slug, content) in ["home", "single"].into_iter().zip(&opened[1..]) {
        let at = content
            .find(r#"<!-- wp:template-part {"slug":"footer""#)
            .unwrap();
        let (before, after) = content.split_at(at);
        let edited = format!(
            "{before}{}\n\n{after}",
            paragraph(&format!("Edited {slug}"))
        );
        saved(
            &format!("/wp/v2/templates/twentytwentyfive//{slug}"),
            edited,
        )
        .await;
    }
    let part = |slug: &str| {
        format!(r#"<!-- wp:template-part {{"slug":"{slug}","theme":"twentytwentyfive"}} /-->"#)
    };
    let landing = format!(
        "{}\n\n{}\n\n<!-- wp:post-title /-->\n\n<!-- wp:post-content /-->",
        part("header"),
        paragraph("Landing")
    );
    let landing = json_object(&[
        ("slug", text("wp-custom-template-landing")),
        ("title", text("Landing")),
        ("content", text(&landing)),
    ]);
    asked("POST", "/wp/v2/templates".into(), landing).await;
    let template = json_object(&[("template", text("wp-custom-template-landing"))]);
    asked("POST", "/wp/v2/posts/1".into(), template).await;
    saved("/wp/v2/templates/twentytwentyfive//archive", String::new()).await;
    let blank = json_object(&[
        ("slug", text("wp-custom-template-blank")),
        ("title", text("Blank")),
        ("content", text("")),
    ]);
    asked("POST", "/wp/v2/templates".into(), blank).await;
    let page = json_object(&[
        ("title", text("Blank page")),
        ("status", text("publish")),
        ("template", text("wp-custom-template-blank")),
    ]);
    asked("POST", "/wp/v2/pages".into(), page).await;
    let sample = format!(
        "{}\n\n<!-- wp:post-content /-->\n\n{}",
        paragraph("Only the sample page"),
        part("footer")
    );
    let sample = json_object(&[
        ("slug", text("page-sample-page")),
        ("title", text("Page: Sample Page")),
        ("description", text("Template for Sample Page")),
        ("is_wp_suggestion", Value::Bool(true)),
        ("content", text(&sample)),
    ]);
    asked("POST", "/wp/v2/templates".into(), sample).await;
    let policy = format!("{}\n\n<!-- wp:post-content /-->", paragraph("Our policy"));
    let policy = json_object(&[
        ("slug", text("privacy-policy")),
        ("title", text("Privacy Policy")),
        ("content", text(&policy)),
    ]);
    asked("POST", "/wp/v2/templates".into(), policy).await;
    assert_eq!(site_rows().await, php);
    fresh().await;
}

/// Each REST write path commits through the writer, so the next read of
/// what it wrote is the new data, not the cached one (ADR 0026).
#[tokio::test(flavor = "multi_thread")]
async fn rest_writes_show_to_the_next_read() {
    use hyscribe_testkit::cache::through;
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with(include_str!(
        "../../../../../reference/rest/media-writes.sql"
    ))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let login = log_in_as(&site, "admin", 1).await;
    let db = &site.db;
    let post = async || db.post(1).await.unwrap().unwrap().title;
    let media = async || db.post(9301).await.unwrap().unwrap().title;
    let term = async || db.term(1, "category").await.unwrap().unwrap().name;
    let comment = async || db.comment(1).await.unwrap().unwrap().content;
    let user = async || db.user(1).await.unwrap().unwrap().display_name;
    let setting = async || db.option("blogname").await.unwrap().unwrap();
    let writes = [
        ("posts/1", r#"{"title":"Posted"}"#, "Posted"),
        ("media/9301", r#"{"title":"Pictured"}"#, "Pictured"),
        ("categories/1", r#"{"name":"Termed"}"#, "Termed"),
        ("comments/1", r#"{"content":"Commented"}"#, "Commented"),
        ("users/1", r#"{"name":"Usered"}"#, "Usered"),
        ("settings", r#"{"title":"Settled"}"#, "Settled"),
    ];
    for (route, sent, expected) in writes {
        let target = format!("/?rest_route=/wp/v2/{route}");
        let write = async {
            let (status, text) = sent_as(&site, &login, ("POST", &target, sent)).await;
            assert_eq!(status, StatusCode::OK, "{route} {text}");
        };
        let (was, now) = match route.split('/').next().unwrap() {
            "posts" => through(db, &post, write).await,
            "media" => through(db, &media, write).await,
            "categories" => through(db, &term, write).await,
            "comments" => through(db, &comment, write).await,
            "users" => through(db, &user, write).await,
            _ => through(db, &setting, write).await,
        };
        assert_ne!(was, expected.as_bytes(), "{route}");
        assert_eq!(now, expected.as_bytes(), "{route}");
    }
}

/// The block editor's draft save and its publish show to the next read of
/// the post, and of the posts of its status.
#[tokio::test(flavor = "multi_thread")]
async fn editor_saves_show_to_the_next_read() {
    use hyscribe_testkit::cache::{cached, through};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let state = include_str!("../../../../../reference/rest/editor-saves.sql");
    fresh_with(state).await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let login = log_in_as(&site, "admin", 1).await;
    let db = &site.db;
    let post = async || db.post(9601).await.unwrap().unwrap();
    let published = async || {
        db.count_posts(&hyscribe_model::PostQuery::default())
            .await
            .unwrap()
    };
    let target = "/?rest_route=/wp/v2/posts/9601&_locale=user";
    let draft = r#"{"id":9601,"title":"First draft","content":"Drafted","status":"draft"}"#;
    let publish = r#"{"id":9601,"title":"Published","content":"Drafted","status":"publish"}"#;
    let save = async |sent: &str| {
        let (status, text) = sent_as(&site, &login, ("POST", target, sent)).await;
        assert_eq!(status, StatusCode::OK, "{text}");
    };
    save(draft).await;
    assert_eq!(cached(db, &post).await.status, "draft");
    let (was, now) = through(db, &published, save(publish)).await;
    assert_eq!(now, was + 1);
    assert_eq!(post().await.status, "publish");
}

/// A write of a post type or a taxonomy an extension registered in a form
/// the writes do not take is refused, whatever it does to the post, and
/// nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_writes_do_not_take_is_refused() {
    use hyscribe_rest::Write as Planned;
    use hyscribe_write::Error::Unported;
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with("").await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let target = "/?rest_route=/wp/v2/posts";
    let mut plan = planned(&site, "POST", target, r#"{"title":"x"}"#)
        .await
        .plan;
    let before = site_rows().await;
    let writer = Writer::open(&saves(), Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let own = [("post".to_string(), Err(Unported("a registered taxonomy")))];
    let save = |id: u64| {
        Box::new(Save {
            id,
            post_type: "post".into(),
            title: Some(b"Changed".to_vec()),
            ..Save::default()
        })
    };
    let genre = |id: u64| {
        Planned::Term(Box::new(hyscribe_rest::TermSave {
            taxonomy: "genre",
            id,
            name: Some(b"Jazz".to_vec()),
            slug: None,
            description: None,
            parent: None,
        }))
    };
    let in_genre = Planned::Save(Box::new(Save {
        registered_terms: vec![("genre", vec![1])],
        ..*save(1)
    }));
    let types = "a post type the writes do not take";
    let terms = "the terms of this taxonomy";
    for (write, own, reason) in [
        (Planned::Save(save(0)), &own[..], types),
        (Planned::Autosave(save(1)), &own, types),
        (Planned::Trash(1), &own, types),
        (Planned::Delete(1), &own, types),
        (Planned::DeleteTerm("genre", 1), &[], terms),
        (genre(0), &[], terms),
        (genre(1), &[], terms),
        (in_genre, &[], terms),
    ] {
        plan.write = write;
        let ctx = crate::rest::writes::context(&site, &plan, now());
        let begun = writer.begin().await;
        let refused = crate::rest::writes::act(begun, &plan, (&ctx, own, &[]), outbox()).await;
        assert!(
            matches!(refused, Err(Unported(why)) if why == reason),
            "{:?}",
            plan.write
        );
    }
    assert_eq!(site_rows().await, before);
}

/// The terms of core's taxonomies a registered type names, and the meta an
/// extension registered, set, deleted and changed row by row; nothing is left
/// when a statement fails part way.
#[tokio::test(flavor = "multi_thread")]
async fn registered_terms_and_meta_are_written() {
    use hyscribe_rest::MetaWrite;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let state = "INSERT INTO wp_terms (term_id, name, slug) VALUES (980, 'Second', 'second'), (981, 'Tag', 'tag'); \
        INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description) \
        VALUES (980, 980, 'category', ''), (981, 981, 'post_tag', ''); \
        INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, 'gone', 'x'), \
        (1, 'many', 'first'), (1, 'many', 'second'), (1, 'one', 'old');";
    fresh_with(state).await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let target = "/?rest_route=/wp/v2/posts/1";
    let mut plan = planned(&site, "POST", target, r#"{"title":"x"}"#)
        .await
        .plan;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    plan.write = hyscribe_rest::Write::Save(Box::new(Save {
        id: 1,
        post_type: "post".into(),
        registered_terms: vec![("category", vec![980]), ("post_tag", vec![981])],
        registered_meta: vec![
            ("one".into(), MetaWrite::Set(text("new \\ value"))),
            ("gone".into(), MetaWrite::Delete),
            (
                "many".into(),
                MetaWrite::Rows {
                    remove: vec![text("first")],
                    add: vec![text("third")],
                },
            ),
        ],
        ..Save::default()
    }));
    let ctx = crate::rest::writes::context(&site, &plan, now());
    let outcome = acted(&mut saves_conn().await, &plan, &ctx).await;
    assert!(matches!(outcome, Outcome::Written(1)));
    let mut conn = saves_conn().await;
    let mut rows = async |sql: &'static str| -> Vec<String> {
        sqlx::query_scalar(sql).fetch_all(&mut conn).await.unwrap()
    };
    let meta = "SELECT CONCAT(meta_key, '=', meta_value) FROM wp_postmeta WHERE post_id = 1 \
        AND meta_key IN ('one', 'gone', 'many') ORDER BY meta_key, meta_id";
    assert_eq!(
        rows(meta).await,
        ["many=second", "many=third", "one=new \\ value"]
    );
    let terms = "SELECT CAST(term_taxonomy_id AS CHAR) FROM wp_term_relationships \
        WHERE object_id = 1 ORDER BY term_taxonomy_id";
    assert_eq!(rows(terms).await, ["980", "981"]);
}
