// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's save against the write oracle
//! (`reference/writes/actions-customize.php`): each case leaves the rows PHP
//! leaves and answers what PHP answers, on a site whose active theme is the
//! test theme.

use std::sync::Arc;

use hyscribe_config::{Database, Mode};
use hyscribe_db::{Connection, Writer};
use hyscribe_model::hooks::{Dispatch, within};
use hyscribe_phpser::Key;
use hyscribe_testkit::hooks::Recorder;
use hyscribe_testkit::writes::{check_writes, check_writes_after_kept};
use sqlx::{Connection as _, Executor};
use tokio::runtime::Handle;

use super::*;
use crate::admin::Admin;
use crate::admin::saves::Handler;
use crate::admin::saves::tests::{acted, asked, fields};
use crate::admin::tests::SAVES;
use crate::extensions::theme::tests::{content_db, with_test_theme};
use crate::login::LoginReads;

mod widgets;

/// What PHP answered each case, `next_changeset_uuid` masked.
const ANSWERS: &str = include_str!("../../../../tests/golden/customize-answers.tsv");

/// The test theme active, as the oracle's `prepare` makes it.
const ACTIVE: &str = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
    WHERE option_name IN ('template', 'stylesheet');";

/// The user who may customize but not manage options, in `wp_users` and
/// their capabilities.
const DESIGNER: u64 = 900;

/// A user who may customize but not add unfiltered HTML.
const AUTHOR: u64 = 901;

const USERS: &str = "INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, \
        user_registered, display_name) VALUES \
        (900, 'cz-designer', '', 'cz-designer', 'cz-designer@example.test', '2026-01-01 00:00:00', 'cz-designer'), \
        (901, 'cz-author', '', 'cz-author', 'cz-author@example.test', '2026-01-01 00:00:00', 'cz-author'); \
    INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES \
        (900, 'wp_capabilities', 'a:2:{s:6:\"editor\";b:1;s:18:\"edit_theme_options\";b:1;}'), \
        (901, 'wp_capabilities', 'a:2:{s:6:\"author\";b:1;s:18:\"edit_theme_options\";b:1;}');";

/// A site over a scratch database with the test theme running, and what to
/// write to it.
struct Rig {
    db: Database,
    site: crate::Site,
    writer: Writer,
    _dir: tempfile::TempDir,
}

impl Rig {
    async fn new(sql: &str) -> Rig {
        Rig::open(sql, false).await
    }

    /// A site that allows unfiltered HTML, as an owner's `.env` may.
    async fn open(sql: &str, unfiltered: bool) -> Rig {
        let db = content_db(&format!("{ACTIVE}{USERS}{sql}")).await;
        let dir = tempfile::tempdir().unwrap();
        let (site, _) = with_test_theme(&db, dir.path()).await;
        let site = Arc::try_unwrap(site).ok().unwrap();
        let running = crate::extensions::request(&site, "/hs-admin/");
        let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
        let mut site = crate::Site { running, ..site };
        site.constants.disallow_unfiltered_html = !unfiltered;
        let salt = |name| (name, hyscribe_config::Secret::new(name));
        site.salts = ["AUTH_KEY", "AUTH_SALT"].map(salt).to_vec();
        Rig {
            db,
            site,
            writer,
            _dir: dir,
        }
    }

    /// `post` as `user` sent to the save, once every statement budget short
    /// of it has failed: its answer or the error that stopped it.
    async fn send(
        &self,
        conn: &mut Connection,
        user: u64,
        post: &[(Key, Value)],
    ) -> Result<Ajax, Error> {
        self.sent(conn, (save, user), post).await
    }

    /// [`Rig::send`] to another handler.
    async fn sent(
        &self,
        conn: &mut Connection,
        (handler, user): (Handler<Ajax>, u64),
        post: &[(Key, Value)],
    ) -> Result<Ajax, Error> {
        // What ran on `conn` before, a save too, told the object cache nothing.
        hyscribe_db::cache::flush(&self.db);
        let reads = LoginReads::new(&self.site, Handle::current(), 0);
        let admin = read(|| {
            let row = reads.reads.wait(self.site.db.user(user)).unwrap();
            Admin::new(&reads, &self.site, row)
        });
        let asked = Asked {
            user,
            now: crate::now(),
            form: None,
            ..asked("/hs-admin/admin-ajax", &[], post)
        };
        acted(&self.writer, conn, (handler, &admin), &asked).await
    }
}

/// The SQL of a changeset `n` of `author` in `status`.
fn changeset(n: u32, status: &str, author: u64) -> String {
    let name = uuid(n);
    format!(
        "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, post_title, \
         post_excerpt, post_status, comment_status, ping_status, post_password, post_name, \
         to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
         post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES \
         ({author}, NOW(), NOW(), '{{}}', '', '', '{status}', 'closed', 'closed', '', \
         '{name}', '', '', NOW(), NOW(), '', 0, '', 0, 'customize_changeset', '', 0);"
    )
}

/// A connection of its own to `db`, whose actions commit.
async fn connect(db: &Database) -> Connection {
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    Connection::connect_with(&options).await.unwrap()
}

/// The UUID of the case `n`, as the oracle numbers them.
fn uuid(n: u32) -> String {
    format!("c0ffee00-0000-4000-8000-{n:012}")
}

/// `$_POST` fields.
type Post = Vec<(Key, Value)>;

fn field(name: &str, value: &str) -> (Key, Value) {
    let key = Key::String(name.as_bytes().to_vec());
    (key, Value::String(value.as_bytes().to_vec()))
}

/// The fields of a save of `data` as a new changeset `n`, with `more`.
fn publishing(n: u32, data: &str, more: &[(&str, &str)]) -> Post {
    let mut post = vec![
        field("customize_changeset_uuid", &uuid(n)),
        field("customize_changeset_status", "publish"),
    ];
    if !data.is_empty() {
        post.push(field("customize_changeset_data", data));
    }
    post.extend(more.iter().map(|(name, value)| field(name, value)));
    post
}

/// The fields of a save of `data` as the changeset `n` in `status`, none
/// for an auto-draft, with `more`.
fn saving(n: u32, status: Option<&str>, data: &str, more: &[(&str, &str)]) -> Post {
    let mut post = vec![field("customize_changeset_uuid", &uuid(n))];
    post.extend(status.map(|status| field("customize_changeset_status", status)));
    if !data.is_empty() {
        post.push(field("customize_changeset_data", data));
    }
    post.extend(more.iter().map(|(name, value)| field(name, value)));
    post
}

/// The answer PHP gave `case`.
fn php_answer(case: &str) -> String {
    let row = ANSWERS
        .lines()
        .find(|row| row.starts_with(&format!("{case}\t")));
    row.unwrap().split_once('\t').unwrap().1.to_string()
}

/// `answer` with the UUID of the next changeset masked.
fn masked(answer: &Ajax) -> String {
    let Ajax::Json(json) = answer else {
        panic!("{answer:?}")
    };
    let key = "\"next_changeset_uuid\":\"";
    match json.split_once(key) {
        Some((head, tail)) => {
            let rest = tail.get(36..).unwrap_or_default();
            format!("{head}{key}%uuid%{rest}")
        }
        None => json.clone(),
    }
}

fn unported<T>(answer: Result<T, Error>) -> bool {
    matches!(answer, Err(Error::Unported(_)))
}

/// Each case of the oracle leaves the rows and sends the answer PHP does.
#[tokio::test(flavor = "multi_thread")]
async fn every_save_is_php_s() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let unfiltered = r#"{"blogname":{"value":"Extra","note":{"a":1},"type":"bogus"},"page_on_front":{"value":2}}"#;
    let escapes = "{\"blogname\":{\"value\":\"A/B \u{e9} \\\"q\\\" <i>x</i> \u{2028}\"}}";
    let one = |id: &str, value: &str| format!(r#"{{"{id}":{{"value":"{value}"}}}}"#);
    let cases: Vec<(&str, Post)> = vec![
        (
            "blogname",
            publishing(1, &one("blogname", "A new name"), &[]),
        ),
        (
            "blogdescription",
            publishing(2, &one("blogdescription", "A new tagline"), &[]),
        ),
        (
            "blogname-unchanged",
            publishing(3, &one("blogname", "HyScribe Default Install"), &[]),
        ),
        (
            "front-page",
            publishing(
                4,
                r#"{"show_on_front":{"value":"page"},"page_on_front":{"value":"2"},"page_for_posts":{"value":"0"}}"#,
                &[],
            ),
        ),
        ("site-icon", publishing(5, &one("site_icon", "7"), &[])),
        (
            "theme-setting",
            publishing(6, &one("hyscribe_text", "x"), &[]),
        ),
        ("theme-option", publishing(7, &one("ext_note", "y"), &[])),
        (
            "customized-field",
            publishing(
                8,
                "",
                &[(
                    "customized",
                    r#"{"blogname":"From customized","hyscribe_text":"z"}"#,
                )],
            ),
        ),
        (
            "invalid-value",
            publishing(
                9,
                r#"{"hyscribe_text":{"value":"bad"},"blogname":{"value":"Kept out"}}"#,
                &[],
            ),
        ),
        (
            "unrecognized",
            publishing(10, &one("no_such_setting", "x"), &[]),
        ),
        (
            "late-invalid",
            publishing(11, &one("hyscribe_text", "worse"), &[]),
        ),
        (
            "null-value",
            publishing(
                12,
                r#"{"blogname":{"value":null},"blogdescription":{"value":"Tagline"}}"#,
                &[],
            ),
        ),
        (
            "removed-setting",
            publishing(
                13,
                r#"{"blogname":null,"blogdescription":{"value":"Tagline"}}"#,
                &[],
            ),
        ),
        (
            "unsupported-setting",
            publishing(
                14,
                r#"{"header_textcolor":{"value":"fff"},"blogdescription":{"value":"Tagline"}}"#,
                &[],
            ),
        ),
        ("empty-data", publishing(15, "{}", &[])),
        (
            "titled",
            publishing(
                16,
                &one("blogname", "Titled"),
                &[("customize_changeset_title", " A <b>title</b> ")],
            ),
        ),
        ("extra-params", publishing(19, unfiltered, &[])),
        ("json-escapes", publishing(20, escapes, &[])),
    ];
    for (name, post) in cases {
        let case = format!("customize-{name}");
        let setup = async |_: &mut Connection| Ok(());
        let action = async |conn: &mut Connection, ()| {
            let sent = rig
                .send(conn, 1, &post)
                .await
                .map_err(|err| format!("{err:?}"))?;
            assert_eq!(masked(&sent), php_answer(&case), "{case}");
            Ok(())
        };
        let report = check_writes(&rig.db, &case, setup, action).await;
        report.unwrap();
    }
}

/// The settings the oracle's `$cz_nested` registers and one of another
/// option, on a request of its own.
fn inside(rig: &Rig, autoload: &str) {
    use hyscribe_ext::CustomizeKind::Setting;
    let running = rig.site.running.as_ref().unwrap();
    let option = format!(r#"{{"type":"option","default":5{autoload}}}"#);
    let settings = [
        ("ext_note[size]", option.as_str()),
        ("ext_note[deep][b]", &option),
        ("ext_note[deep][c]", &option),
        ("ext_note[]", &option),
        ("hyscribe_group[a]", "{}"),
        ("hyscribe_group[b][7]", "{}"),
        ("hyscribe_group", "{}"),
        // Another option's `autoload` is its own.
        ("ext_other[a]", r#"{"type":"option","autoload":"auto"}"#),
    ];
    for (id, args) in settings {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let entry = (Setting, id, &args, [].as_slice());
        let added = running.theme.customize_add("hyscribe-theme", entry);
        added.unwrap();
    }
}

/// Settings kept inside an option or a theme mod are saved as PHP saves
/// them: each value put where its keys say in what the one before left,
/// over what is no array, once `sanitize_option()` took the whole.
#[tokio::test(flavor = "multi_thread")]
async fn every_save_inside_a_value_is_php_s() {
    let _saves = SAVES.lock().await;
    let note = |value: &str| {
        format!(
            "INSERT INTO wp_options (option_name, option_value, autoload) \
             VALUES ('ext_note', '{value}', 'on')"
        )
    };
    let none = String::new;
    // (case, its number, the SQL before it, what is saved, the settings' autoload)
    let cases: Vec<(&str, u32, String, &str, &str)> = vec![
        (
            "option",
            130,
            none(),
            r#"{"ext_note[size]":{"value":"9"},"ext_note[deep][b]":{"value":{"x":1}}}"#,
            "",
        ),
        (
            "option-stored",
            131,
            note(r#"a:3:{s:4:"kept";i:1;s:4:"size";i:3;s:4:"deep";s:4:"text";}"#),
            r#"{"ext_note[size]":{"value":"9"},"ext_note[deep][b]":{"value":"new"},"ext_note[]":{"value":"unnamed"}}"#,
            r#","autoload":null"#,
        ),
        (
            "option-text",
            132,
            note("a text"),
            r#"{"ext_note[deep][c]":{"value":false}}"#,
            r#","autoload":"yes""#,
        ),
        (
            "option-same",
            133,
            note(r#"a:1:{s:4:"size";i:3;}"#),
            r#"{"ext_note[size]":{"value":3}}"#,
            r#","autoload":true"#,
        ),
        (
            "option-whole",
            134,
            note(r#"a:1:{s:4:"kept";i:1;}"#),
            r#"{"ext_note":{"value":{"other":1}},"ext_note[size]":{"value":"9"}}"#,
            r#","autoload":"on""#,
        ),
        (
            "option-lazy",
            135,
            none(),
            r#"{"ext_note[size]":{"value":"9"}}"#,
            r#","autoload":false"#,
        ),
        (
            "option-refused",
            136,
            note(r#"a:1:{s:4:"kept";i:1;}"#),
            r#"{"ext_note[size]":{"value":"refused"},"ext_note[deep][b]":{"value":"x"}}"#,
            "",
        ),
        (
            "option-gone",
            137,
            none(),
            r#"{"ext_note[size]":{"value":"gone"}}"#,
            "",
        ),
        (
            "option-warned",
            138,
            none(),
            r#"{"ext_note[size]":{"value":"warned"}}"#,
            "",
        ),
        (
            "option-draft",
            139,
            none(),
            r#"{"ext_note[size]":{"value":"9"},"hyscribe_group[a]":{"value":"m"}}"#,
            "",
        ),
        (
            "mod",
            140,
            none(),
            r#"{"hyscribe_group[a]":{"value":"m"},"hyscribe_group[b][7]":{"value":"n"}}"#,
            "",
        ),
        (
            "mod-stored",
            141,
            "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
             ('theme_mods_hyscribe-theme', \
             'a:1:{s:14:\"hyscribe_group\";a:2:{s:1:\"b\";a:2:{i:7;s:3:\"old\";s:1:\"k\";i:1;}s:1:\"z\";i:2;}}', \
             'on')"
                .into(),
            r#"{"hyscribe_group[a]":{"value":"m"},"hyscribe_group[b][7]":{"value":"n"},"blogname":{"value":"With both"}}"#,
            "",
        ),
        (
            "unknown",
            142,
            none(),
            r#"{"ext_note[other]":{"value":"x"}}"#,
            "",
        ),
    ];
    for (name, n, before, data, autoload) in cases {
        let rig = Rig::new("").await;
        inside(&rig, autoload);
        let case = format!("customize-inside-{name}");
        let status = if name.ends_with("draft") {
            "draft"
        } else {
            "publish"
        };
        let post = saving(n, Some(status), data, &[]);
        let setup = async |conn: &mut Connection| {
            if !before.is_empty() {
                sqlx::raw_sql(sqlx::AssertSqlSafe(before.as_str()))
                    .execute(&mut *conn)
                    .await
                    .map_err(|err| err.to_string())?;
            }
            Ok(())
        };
        let action = async |conn: &mut Connection, ()| {
            let sent = rig
                .send(conn, 1, &post)
                .await
                .map_err(|err| format!("{err:?}"))?;
            assert_eq!(masked(&sent), php_answer(&case), "{case}");
            Ok(())
        };
        let report = check_writes(&rig.db, &case, setup, action).await;
        report.unwrap();
    }
}

/// A save that leaves the changeset a draft, a pending one or an auto-draft,
/// or goes on from one, leaves the rows and sends the answer PHP does.
#[tokio::test(flavor = "multi_thread")]
async fn every_draft_save_is_php_s() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let one = r#"{"blogname":{"value":"One"}}"#;
    let tag = r#"{"blogdescription":{"value":"Tag"}}"#;
    let both = r#"{"blogname":{"value":"One"},"blogdescription":{"value":"Tag"}}"#;
    let bad = r#"{"hyscribe_text":{"value":"bad"}}"#;
    let draft = Some("draft");
    let old_lock = "UPDATE wp_postmeta SET meta_value = '1000:";
    let pretty = "UPDATE wp_options SET option_value = '/%postname%/' \
        WHERE option_name = 'permalink_structure'";
    // (case, what is saved before, SQL run after it, the save)
    let cases: Vec<(&str, Vec<Post>, String, Post)> = vec![
        (
            "draft",
            vec![],
            String::new(),
            saving(
                101,
                draft,
                r#"{"blogname":{"value":"Draft name"},"hyscribe_text":{"value":"x"}}"#,
                &[],
            ),
        ),
        (
            "pending",
            vec![],
            String::new(),
            saving(
                102,
                Some("pending"),
                r#"{"blogname":{"value":"Pending name"}}"#,
                &[],
            ),
        ),
        (
            "auto-draft",
            vec![],
            String::new(),
            saving(103, None, r#"{"blogname":{"value":"Auto name"}}"#, &[]),
        ),
        (
            "auto-draft-invalid",
            vec![],
            String::new(),
            saving(
                104,
                None,
                r#"{"hyscribe_text":{"value":"bad"},"blogdescription":{"value":"Kept"},"no_such_setting":{"value":"x"}}"#,
                &[],
            ),
        ),
        (
            "draft-invalid",
            vec![],
            String::new(),
            saving(105, draft, bad, &[]),
        ),
        (
            "draft-update",
            vec![saving(106, draft, both, &[])],
            String::new(),
            saving(
                106,
                draft,
                r#"{"blogname":{"value":"Two"},"hyscribe_text":{"value":"x"}}"#,
                &[("customize_changeset_title", "A title")],
            ),
        ),
        (
            "draft-update-unchanged",
            vec![saving(107, draft, one, &[])],
            String::new(),
            saving(107, draft, one, &[]),
        ),
        (
            "draft-remove",
            vec![saving(108, draft, both, &[])],
            String::new(),
            saving(108, draft, r#"{"blogname":null}"#, &[]),
        ),
        (
            "draft-publish",
            vec![saving(
                109,
                draft,
                r#"{"blogname":{"value":"One"},"hyscribe_text":{"value":"x"}}"#,
                &[],
            )],
            String::new(),
            saving(109, Some("publish"), tag, &[]),
        ),
        (
            "draft-pending",
            vec![saving(110, draft, one, &[])],
            String::new(),
            saving(110, Some("pending"), r#"{"blogname":{"value":"Two"}}"#, &[]),
        ),
        (
            "auto-draft-publish",
            vec![saving(111, None, one, &[])],
            String::new(),
            saving(111, Some("publish"), tag, &[]),
        ),
        (
            "auto-draft-draft",
            vec![saving(112, None, one, &[])],
            String::new(),
            saving(112, draft, tag, &[]),
        ),
        (
            "draft-no-status",
            vec![saving(113, draft, one, &[])],
            String::new(),
            saving(113, None, tag, &[]),
        ),
        (
            "draft-invalid-update",
            vec![saving(114, draft, one, &[])],
            String::new(),
            saving(114, draft, bad, &[]),
        ),
        (
            "dismissed-by-draft",
            vec![],
            changeset(118, "auto-draft", 1),
            saving(119, draft, one, &[]),
        ),
        (
            "draft-customized",
            vec![],
            String::new(),
            saving(
                120,
                draft,
                "",
                &[("customized", r#"{"blogname":"From customized"}"#)],
            ),
        ),
        (
            "empty-params",
            vec![],
            String::new(),
            saving(121, draft, r#"{"blogdescription":[]}"#, &[]),
        ),
        (
            "draft-update-params",
            vec![saving(
                122,
                draft,
                r#"{"blogname":{"value":"One","note":"n"}}"#,
                &[],
            )],
            String::new(),
            saving(122, draft, r#"{"blogname":{"note":"m"}}"#, &[]),
        ),
        (
            "draft-publish-title",
            vec![saving(123, draft, one, &[])],
            String::new(),
            saving(
                123,
                Some("publish"),
                tag,
                &[("customize_changeset_title", "Published title")],
            ),
        ),
        (
            "draft-lock-refreshed",
            vec![saving(124, draft, one, &[])],
            format!("{old_lock}1' WHERE meta_key = '_edit_lock'"),
            saving(124, draft, r#"{"blogname":{"value":"Two"}}"#, &[]),
        ),
        (
            "draft-foreign-lock",
            vec![saving(125, draft, one, &[])],
            format!("{old_lock}99' WHERE meta_key = '_edit_lock'"),
            saving(125, draft, r#"{"blogname":{"value":"Two"}}"#, &[]),
        ),
        (
            "publish-pretty",
            vec![],
            pretty.into(),
            publishing(126, r#"{"blogname":{"value":"Pretty"}}"#, &[]),
        ),
        (
            "draft-pretty",
            vec![],
            pretty.into(),
            saving(127, draft, r#"{"blogname":{"value":"Pretty draft"}}"#, &[]),
        ),
    ];
    for (name, before, sql, post) in cases {
        let case = format!("customize-{name}");
        // What comes before is kept, as the site the save reads sees only that.
        let setup = async |conn: &mut Connection| {
            for first in &before {
                let sent = rig.send(conn, 1, first).await;
                sent.map_err(|err| format!("{err:?}"))?;
            }
            if !sql.is_empty() {
                let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.clone()));
                conn.execute(sql).await.map_err(|err| format!("{err:?}"))?;
            }
            Ok(())
        };
        let action = async |conn: &mut Connection, ()| {
            let sent = rig
                .send(conn, 1, &post)
                .await
                .map_err(|err| format!("{err:?}"))?;
            assert_eq!(masked(&sent), php_answer(&case), "{case}");
            Ok(())
        };
        let report = check_writes_after_kept(&rig.db, &case, setup, action).await;
        let mut conn = connect(&rig.db).await;
        conn.execute(sqlx::raw_sql(CLEAN)).await.unwrap();
        report.unwrap();
    }
}

/// The menus the oracle's cases start from.
const MENUS: &str = include_str!("../../../../../../reference/writes/customize-menus.sql");

/// The posts made for the menus of a changeset.
const CREATED: &str = include_str!("../../../../../../reference/writes/customize-created.sql");

/// The test theme registers the locations `primary` and `footer`.
const LOCATIONS: &str = "INSERT INTO wp_options (option_name, option_value, autoload) \
    VALUES ('ext_note', 'menus', 'on');";

/// `answer` with the IDs of new menus and items masked as the oracle does.
fn without_ids(answer: &str) -> String {
    let fixed = [801, 802, 900, 901, 2, 8900];
    let mut out = answer.to_string();
    for key in ["\"term_id\":", "\"post_id\":"] {
        let mut parts = out.split(key);
        let mut masked = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let (id, rest) = part.split_once(',').unwrap();
            let number: i64 = id.parse().unwrap();
            let kept = number < 0 || fixed.contains(&number) || (8000..8010).contains(&number);
            let id = if kept { id } else { "%id%" };
            masked = format!("{masked}{key}{id},{rest}");
        }
        out = masked;
    }
    out
}

/// The values of `reference/writes/actions-nav-menus-customize.php`'s cases,
/// published as its changesets.
const MENU_CASES: &[(&str, u32, &str)] = &[
    (
        "locations",
        201,
        r#"{"nav_menu_locations[primary]":"802","nav_menu_locations[footer]":801}"#,
    ),
    (
        "location-text",
        202,
        r#"{"nav_menu_locations[primary]":" 12abc"}"#,
    ),
    ("no-location", 203, r#"{"nav_menu_locations[nowhere]":801}"#),
    (
        "rename",
        204,
        r#"{"nav_menu[801]":{"name":" New <b>name</b> & \"it's\" \\ ","description":"A <i>description</i> \\ it's","auto_add":false,"other":"x"}}"#,
    ),
    (
        "name-taken",
        205,
        r#"{"nav_menu[801]":{"name":"Side","auto_add":true}}"#,
    ),
    (
        "unnamed",
        206,
        r#"{"nav_menu[802]":{"name":" ","auto_add":"1"}}"#,
    ),
    ("delete", 207, r#"{"nav_menu[801]":false}"#),
    (
        "delete-location",
        208,
        r#"{"nav_menu[802]":false,"nav_menu_locations[footer]":801}"#,
    ),
    ("invalid", 209, r#"{"nav_menu[801]":"text"}"#),
    (
        "gone",
        210,
        r#"{"nav_menu[900]":{"name":"Ghost"},"nav_menu[901]":false}"#,
    ),
    (
        "no-parent",
        211,
        r#"{"nav_menu[801]":{"name":"Main","parent":999}}"#,
    ),
    (
        "draft",
        212,
        r#"{"nav_menu[801]":{"name":"Drafted"},"nav_menu_locations[footer]":802}"#,
    ),
    (
        "new",
        221,
        r#"{"nav_menu_item[-7]":{"menu_item_parent":-6,"position":2,"classes":"a b!","xfn":"me","target":"_blank","attr_title":"Tip","description":"Said","type":"custom","title":"Child","url":"http://example.test/child","nav_menu_term_id":-5},"nav_menu_item[-6]":{"type":"post_type","object":"page","object_id":2,"title":"Sample Page","nav_menu_term_id":-5,"position":1},"nav_menu_locations[primary]":-5,"nav_menu[-5]":{"name":"Main","auto_add":true},"nav_menu_locations[footer]":-5}"#,
    ),
    (
        "item",
        222,
        r#"{"nav_menu_item[8002]":{"status":"pending","type":"custom","title":"Moved","url":"http://example.test/moved","nav_menu_term_id":802,"position":1},"nav_menu_item[8004]":{"position":4,"menu_item_parent":8001,"type":"custom","title":" last ","url":"http://example.test/last","nav_menu_term_id":801}}"#,
    ),
    (
        "items-deleted",
        223,
        r#"{"nav_menu_item[8003]":false,"nav_menu_item[-3]":false,"nav_menu[-4]":false,"nav_menu_item[8900]":false}"#,
    ),
    (
        "item-errors",
        224,
        r#"{"nav_menu_item[-8]":{"type":"custom","title":"No menu","url":"http://example.test/no-menu","nav_menu_term_id":-99,"position":1},"nav_menu_item[-9]":{"menu_item_parent":-98,"type":"custom","title":"No parent","url":"http://example.test/no-parent","nav_menu_term_id":801,"position":1},"nav_menu_item[8002]":{"type":"custom","title":"Gone menu","url":"http://example.test/gone-menu","nav_menu_term_id":900,"position":1},"nav_menu_item[2]":{"type":"custom","title":"Not an item","url":"http://example.test/not-an-item","nav_menu_term_id":801,"position":1},"nav_menu[-20]":{"name":"Lost","parent":999},"nav_menu_item[-21]":{"type":"custom","title":"In a lost menu","url":"http://example.test/in-a-lost-menu","nav_menu_term_id":-20,"position":1},"nav_menu[-22]":false,"nav_menu_item[-23]":{"type":"custom","title":"In a deleted menu","url":"http://example.test/in-a-deleted-menu","nav_menu_term_id":-22,"position":1}}"#,
    ),
    (
        "item-cycle",
        225,
        r#"{"nav_menu_item[-10]":{"menu_item_parent":-11,"type":"custom","title":"One","url":"http://example.test/one","nav_menu_term_id":801,"position":1},"nav_menu_item[-11]":{"menu_item_parent":-10,"type":"custom","title":"Two","url":"http://example.test/two","nav_menu_term_id":801,"position":1}}"#,
    ),
    (
        "item-url",
        226,
        r#"{"nav_menu_item[-1]":{"title":"x","url":"javascript:alert(1)","nav_menu_term_id":801},"nav_menu_item[-2]":"text"}"#,
    ),
    (
        "item-markup",
        227,
        r#"{"nav_menu_item[-1]":{"position":9,"classes":["one","two"],"description":"<p>P</p><script>y</script>","attr_title":"<i>t</i>","type":"custom","title":"A <b>link</b> <script>x</script> \\ it's \"q\"","url":"http://example.test/a-link-x-its-q","nav_menu_term_id":801}}"#,
    ),
    (
        "item-orphan",
        228,
        r#"{"nav_menu_item[-1]":{"type":"custom","title":"Orphan","url":"http://example.test/orphan","nav_menu_term_id":0,"position":1}}"#,
    ),
    (
        "created",
        231,
        r#"{"nav_menus_created_posts":[8101,8102,8103,8104,2,999999],"nav_menu_item[-1]":{"type":"post_type","object":"page","object_id":8101,"title":"Sample page","nav_menu_term_id":802,"position":2}}"#,
    ),
    (
        "created-draft",
        232,
        r#"{"nav_menus_created_posts":[8101,8103,2,999999]}"#,
    ),
    (
        "created-auto",
        233,
        r#"{"nav_menus_created_posts":[8101,8103,2]}"#,
    ),
    ("created-trash", 234, "[]"),
];

/// A site of its own database whose theme has the recordings' locations.
async fn menus_rig() -> Rig {
    let rig = Rig::new(LOCATIONS).await;
    let running = rig.site.running.clone().unwrap();
    running.theme.read_from(&Arc::new(rig.site.clone()));
    let setup = async { crate::extensions::after_setup_theme(&running.theme) };
    hyscribe_model::hooks::within(Some(crate::extensions::dispatch(&running)), setup).await;
    rig
}

/// The Menus panel's settings saved as PHP saves them: the locations, the
/// menus and their items, new ones by their placeholder IDs.
#[tokio::test(flavor = "multi_thread")]
async fn every_menu_save_is_php_s() {
    let _saves = SAVES.lock().await;
    let mut rig = menus_rig().await;
    for (name, n, values) in MENU_CASES {
        let created = name.starts_with("created");
        if created {
            rig = menus_rig().await;
        }
        let case = format!("customize-menus-{name}");
        let values = hyscribe_phpser::json_decode(values.as_bytes()).unwrap();
        let data = values.as_array().unwrap().iter().map(|(id, value)| {
            let params = Value::Array(object(vec![("value", value.clone())]));
            (id.clone(), params)
        });
        let data = json_encode(&Value::Array(data.collect())).unwrap();
        let status = match *name {
            "draft" | "created-draft" => Some("draft"),
            "created-auto" => None,
            _ => Some("publish"),
        };
        let data = String::from_utf8(data).unwrap();
        let post = saving(*n, status, &data, &[]);
        let setup = async |conn: &mut Connection| {
            conn.execute(sqlx::raw_sql(MENUS)).await.unwrap();
            if created {
                conn.execute(sqlx::raw_sql(CREATED)).await.unwrap();
            }
            Ok(())
        };
        let action = async |conn: &mut Connection, ()| {
            let sent = rig.send(conn, 1, &post).await;
            let sent = masked(&sent.map_err(|err| format!("{err:?}"))?);
            assert_eq!(without_ids(&sent), php_answer(&case), "{case}");
            Ok(())
        };
        // The check of these posts reads what is committed, as an earlier
        // request left it.
        let report = match created {
            true => check_writes_after_kept(&rig.db, &case, setup, action).await,
            false => check_writes(&rig.db, &case, setup, action).await,
        };
        report.unwrap_or_else(|err| panic!("{case}: {err}"));
    }
}

/// The posts the panel makes for a changeset's menus.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_made_for_a_menu_is_php_s() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    for (name, n, title) in [
        ("page", 235, "New & <i>page</i> \\ it's"),
        ("post", 236, "Post"),
    ] {
        let params = object(vec![
            ("post_type", Value::String(name.into())),
            ("post_title", Value::String(title.into())),
        ]);
        let params = (Key::String(b"params".to_vec()), Value::Array(params));
        let uuid = field("customize_changeset_uuid", &uuid(n));
        let post = [uuid, params];
        let action = async |conn: &mut Connection, ()| {
            let sent = rig.sent(conn, (create_post, 1), &post).await;
            let Ok(Ajax::Json(sent)) = sent else {
                return Err(format!("{:?}", sent.err()));
            };
            let query = if name == "page" { "page_id" } else { "p" };
            let id = sent.split("\"post_id\":").nth(1).unwrap();
            let id = id.split(',').next().unwrap();
            let end = format!("\\/?{query}={id}\"}}}}");
            assert!(sent.starts_with("{\"success\":true,"), "{sent}");
            assert!(sent.ends_with(&end), "{sent}");
            Ok(())
        };
        let case = format!("customize-menus-insert-{name}");
        let report = check_writes(&rig.db, &case, async |_| Ok(()), action).await;
        report.unwrap_or_else(|err| panic!("{case}: {err}"));
    }
}

/// An item's setting named by a post that is no item deletes nothing, where
/// PHP deletes the post.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_menu_item_is_deleted() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let mut conn = connect(&rig.db).await;
    let post = publishing(229, r#"{"nav_menu_item[2]":{"value":false}}"#, &[]);
    let sent = masked(&rig.send(&mut conn, 1, &post).await.unwrap());
    let refused =
        r#"{"post_id":2,"previous_post_id":null,"error":"delete_failure","status":"error"}"#;
    assert!(sent.contains(refused), "{sent}");
    let left = sqlx::query("SELECT ID FROM wp_posts WHERE ID = 2 AND post_status = 'publish'");
    assert_eq!(conn.fetch_all(left).await.unwrap().len(), 1);
}

/// Another user's posts named as made for the menus are left as they are,
/// where PHP dates an auto-draft, makes it a draft or trashes a draft.
#[tokio::test(flavor = "multi_thread")]
async fn another_user_s_posts_are_not_the_changeset_s() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new(CREATED).await;
    let mut conn = connect(&rig.db).await;
    let data = r#"{"nav_menus_created_posts":{"value":[8101,8103]}}"#;
    for post in [
        saving(240, None, data, &[]),
        saving(241, Some("draft"), data, &[]),
        publishing(242, data, &[]),
    ] {
        rig.send(&mut conn, AUTHOR, &post).await.unwrap();
        let left = "SELECT ID FROM wp_posts WHERE post_date = '2026-01-02 00:00:00' AND \
            (ID = 8101 AND post_status = 'auto-draft' OR ID = 8103 AND post_status = 'draft')";
        assert_eq!(conn.fetch_all(left).await.unwrap().len(), 2, "{post:?}");
    }
}

/// What a case of drafts leaves behind, taken away.
const CLEAN: &str = "DELETE FROM wp_postmeta WHERE post_id IN \
        (SELECT ID FROM wp_posts WHERE post_type = 'customize_changeset'); \
    DELETE FROM wp_posts WHERE post_type = 'customize_changeset'; \
    UPDATE wp_options SET option_value = '' WHERE option_name = 'permalink_structure';";

/// A designer who may customize but not manage options is refused the
/// settings that need it, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_without_the_capability_is_refused() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let data = r#"{"blogname":{"value":"Not allowed"},"hyscribe_text":{"value":"ok"}}"#;
    let post = publishing(21, data, &[]);
    let action = async |conn: &mut Connection, ()| {
        let sent = rig
            .send(conn, DESIGNER, &post)
            .await
            .map_err(|err| format!("{err:?}"))?;
        assert_eq!(masked(&sent), php_answer("customize-unauthorized"));
        Ok(())
    };
    let report = check_writes(&rig.db, "customize-unauthorized", async |_| Ok(()), action).await;
    report.unwrap();
}

/// A first save is final: a second one for the same changeset gets PHP's
/// refusal, with the UUID of the next, and writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_is_published_once() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let data = r#"{"blogname":{"value":"First"}}"#;
    let mut conn = connect(&rig.db).await;
    let first = rig.send(&mut conn, 1, &publishing(17, data, &[])).await;
    assert!(first.is_ok());
    drop(conn);
    let second = publishing(17, r#"{"blogname":{"value":"Second"}}"#, &[]);
    let action = async |conn: &mut Connection, ()| {
        let sent = rig
            .send(conn, 1, &second)
            .await
            .map_err(|err| format!("{err:?}"))?;
        assert_eq!(masked(&sent), php_answer("customize-second-publish"));
        Ok(())
    };
    let setup = async |_: &mut Connection| Ok(());
    let report = check_writes(&rig.db, "customize-second-publish", setup, action).await;
    report.unwrap();
}

/// A changeset another request publishes while a save of it waits is not
/// written again: the save reads its status once its row is its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_published_meanwhile_is_not_saved_again() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new(&changeset(18, "draft", 1)).await;
    let mut other = connect(&rig.db).await;
    let mut other = other.begin().await.unwrap();
    let published = format!(
        "UPDATE wp_posts SET post_status = 'trash' WHERE post_name = '{}'",
        uuid(18)
    );
    let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(published));
    other.execute(sql).await.unwrap();
    let post = saving(18, Some("draft"), r#"{"blogname":{"value":"Late"}}"#, &[]);
    let reads = LoginReads::new(&rig.site, Handle::current(), 0);
    let admin = read(|| {
        let row = reads.reads.wait(rig.site.db.user(1)).unwrap();
        Admin::new(&reads, &rig.site, row)
    });
    let asked = Asked {
        user: 1,
        now: crate::now(),
        ..asked("/hs-admin/admin-ajax", &[], &post)
    };
    let sent = super::super::act(rig.writer.begin().await, save, &asked, &admin);
    let publish = async {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        other.commit().await.unwrap();
    };
    let (sent, ()) = tokio::join!(sent, publish);
    assert_eq!(
        masked(&sent.unwrap()),
        php_answer("customize-second-publish")
    );
    let mut conn = connect(&rig.db).await;
    let row = "SELECT post_status, post_content FROM wp_posts WHERE post_name = ?";
    let row: (String, String) = sqlx::query_as(row)
        .bind(uuid(18))
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(row, ("trash".into(), "{}".into()));
}

/// The user's other auto-drafts are dismissed, and only theirs that were not.
#[tokio::test(flavor = "multi_thread")]
async fn the_users_auto_drafts_are_dismissed() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let setup = async |conn: &mut Connection| {
        let sql = format!(
            "{}{}{}",
            changeset(31, "auto-draft", 1),
            changeset(32, "auto-draft", 1),
            changeset(33, "auto-draft", 99)
        );
        conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(sql)))
            .await
            .map_err(|err| format!("{err:?}"))?;
        let dismissed = "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
            SELECT ID, '_customize_restore_dismissed', '1' FROM wp_posts WHERE post_name = ";
        let sql = format!("{dismissed}'{}'", uuid(32));
        conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(sql)))
            .await
            .map_err(|err| format!("{err:?}"))?;
        Ok(())
    };
    let data = r#"{"blogname":{"value":"Dismissed"}}"#;
    let post = publishing(34, data, &[]);
    let action = async |conn: &mut Connection, ()| {
        rig.send(conn, 1, &post)
            .await
            .map_err(|err| format!("{err:?}"))?;
        Ok(())
    };
    let report = check_writes(&rig.db, "customize-dismiss-auto-drafts", setup, action).await;
    report.unwrap();
}

/// What the save leaves to a later port answers 501 before it writes.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_not_ported_is_refused_before_it_writes() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let one = |id: &str| format!(r#"{{"{id}":{{"value":"x"}}}}"#);
    let big = format!(
        "{{{}}}",
        (0..501)
            .map(|n| format!("\"s{n}\":null"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let long = format!(r#"{{"blogname":{{"value":"{}"}}}}"#, "x".repeat(MAX_BYTES));
    let status = |n: u32, status: &str| {
        vec![
            field("customize_changeset_uuid", &uuid(n)),
            field("customize_changeset_status", status),
        ]
    };
    let list = vec![(
        Key::String(b"customized".to_vec()),
        fields("a[]=1").pop().unwrap().1,
    )];
    let mut not_text = publishing(52, "", &[]);
    not_text.extend(list.clone());
    let mut data_not_text = publishing(53, "", &[]);
    data_not_text.push((
        Key::String(b"customize_changeset_data".to_vec()),
        list[0].1.clone(),
    ));
    let cases: Vec<(&str, Post)> = vec![
        ("a schedule", status(40, "future")),
        ("a menu", publishing(42, &one("nav_menu[0]"), &[])),
        ("a widget", publishing(43, &one("widget_text"), &[])),
        (
            "Additional CSS of another theme",
            publishing(44, &one("custom_css[other-theme]"), &[]),
        ),
        ("a header video", publishing(45, &one("header_video"), &[])),
        ("a number", publishing(46, r#"{"7":{"value":"x"}}"#, &[])),
        ("a scalar", publishing(47, r#"{"blogname":"x"}"#, &[])),
        (
            "customized as a list",
            publishing(48, "", &[("customized", "[1]")]),
        ),
        ("customized that is no text", not_text),
        ("data that is no text", data_not_text),
        ("too many", publishing(49, &big, &[])),
        ("too long", publishing(50, &long, &[])),
    ];
    for (what, post) in &cases {
        let mut conn = connect(&rig.db).await;
        assert!(unported(rig.send(&mut conn, 1, post).await), "{what}");
    }
}

/// A changeset already published is refused as such, with the UUID of the
/// next, and one that is scheduled, locked by another user or autosaved is
/// left to a later port.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_that_exists_is_not_saved_again() {
    let _saves = SAVES.lock().await;
    let sql = format!(
        "{}{}{}{}{}{}",
        changeset(60, "publish", 1),
        changeset(61, "trash", 1),
        changeset(62, "future", 1),
        changeset(63, "draft", DESIGNER),
        changeset(64, "draft", 1),
        changeset(65, "private", 1),
    );
    let locks = "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
        SELECT ID, '_edit_lock', CONCAT(UNIX_TIMESTAMP(), ':900') FROM wp_posts \
        WHERE post_name = '{locked}'";
    let revision = "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, \
        post_title, post_excerpt, post_status, comment_status, ping_status, post_password, \
        post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
        post_parent, guid, menu_order, post_type, post_mime_type, comment_count) \
        SELECT 1, NOW(), NOW(), '{}', '', '', 'inherit', 'closed', 'closed', '', \
        CONCAT(ID, '-autosave-v1'), '', '', NOW(), NOW(), '', ID, '', 0, 'revision', '', 0 \
        FROM wp_posts WHERE post_name = '{revised}'";
    let locked = locks.replace("{locked}", &uuid(63));
    let revised = revision.replace("{revised}", &uuid(64));
    let rig = Rig::new(&format!("{sql}{locked};{revised};")).await;
    let mut conn = connect(&rig.db).await;
    let data = r#"{"blogname":{"value":"Again"}}"#;
    let sent = |n: u32| publishing(n, data, &[]);
    // A trashed one, as a publish leaves it.
    let answer = rig.send(&mut conn, 1, &sent(61)).await.unwrap();
    assert_eq!(masked(&answer), php_answer("customize-second-publish"));
    let answer = rig.send(&mut conn, 1, &sent(60)).await.unwrap();
    assert_eq!(masked(&answer), php_answer("customize-second-publish"));
    for n in [62, 63, 64, 65] {
        assert!(unported(rig.send(&mut conn, 1, &sent(n)).await), "{n}");
    }
    // A lock of one's own does not stop the save.
    let answer = rig.send(&mut conn, DESIGNER, &sent(63)).await;
    assert!(answer.is_ok(), "{answer:?}");
}

/// A changeset that PHP cannot read as settings, or whose settings are
/// not arrays, is left to a later port.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_that_is_not_settings_is_left_out() {
    let _saves = SAVES.lock().await;
    let bodies = [
        "not json",
        "5",
        r#"{"blogname":5}"#,
        r#"{"blogname":{"0":1}}"#,
    ];
    let rows = bodies.iter().enumerate().map(|(n, body)| {
        let id = u32::try_from(n).unwrap() + 90;
        let sql = changeset(id, "draft", 1);
        sql.replacen("'{}'", &format!("'{}'", body.replace('\'', "''")), 1)
    });
    let rig = Rig::new(&rows.collect::<String>()).await;
    let mut conn = connect(&rig.db).await;
    let data = r#"{"blogname":{"value":"Again"}}"#;
    for n in 90..94 {
        let sent = rig
            .send(&mut conn, 1, &saving(n, Some("draft"), data, &[]))
            .await;
        assert!(unported(sent), "{n}");
    }
}

/// A changeset of another user is neither saved to nor published, which
/// PHP lets whoever may customize do (ADR 0037).
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_of_another_user_is_left_alone() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new(&changeset(95, "draft", 1)).await;
    let mut conn = connect(&rig.db).await;
    let data = r#"{"hyscribe_text":{"value":"x"}}"#;
    for status in [Some("draft"), Some("publish"), None] {
        let post = saving(95, status, data, &[]);
        assert!(unported(rig.send(&mut conn, DESIGNER, &post).await));
    }
    let row = "SELECT post_status, post_content FROM wp_posts WHERE post_name = ?";
    let (status, content): (String, String) = sqlx::query_as(row)
        .bind(uuid(95))
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!((status.as_str(), content.as_str()), ("draft", "{}"));
}

/// A changeset that exists is filtered with its place and what it held.
#[tokio::test(flavor = "multi_thread")]
async fn the_filter_of_a_draft_sees_what_it_held() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let mut conn = connect(&rig.db).await;
    let first = saving(96, Some("draft"), r#"{"blogname":{"value":"One"}}"#, &[]);
    rig.send(&mut conn, 1, &first).await.unwrap();
    let recorder = Recorder::new(&[], &[]);
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let second = saving(96, None, r#"{"blogdescription":{"value":"Tag"}}"#, &[]);
    within(Some(dispatch), rig.send(&mut conn, 1, &second))
        .await
        .unwrap();
    let fired = recorder.fired();
    let filter = fired
        .iter()
        .find(|(name, ..)| name == "customize_changeset_save_data");
    let args = &filter.unwrap().2;
    let Some(Value::Array(context)) = args.first() else {
        panic!("{args:?}");
    };
    assert_eq!(lookup(context, "status"), Some(&Value::Null));
    assert!(matches!(lookup(context, "post_id"), Some(Value::Int(_))));
    let Some(Value::Array(previous)) = lookup(context, "previous_data") else {
        panic!("{context:?}");
    };
    assert_eq!(previous.len(), 1);
}

/// Params of a setting named by numbers are left to a later port, as
/// `array_merge()` renumbers them.
#[tokio::test(flavor = "multi_thread")]
async fn params_named_by_numbers_are_left_out() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let mut conn = connect(&rig.db).await;
    let data = r#"{"blogname":[1]}"#;
    let sent = rig
        .send(&mut conn, 1, &saving(97, Some("draft"), data, &[]))
        .await;
    assert!(unported(sent));
}

/// A setting that is invalid in two ways, or whose callback answers null, is
/// reported as PHP reports it, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn invalid_settings_are_reported_together() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let mut conn = connect(&rig.db).await;
    let data = r#"{"hyscribe_text":{"value":"bad"},"hyscribe_broken]":{"value":"x"},"no_such":{"value":"x"}}"#;
    let answer = rig
        .send(&mut conn, 1, &publishing(70, data, &[]))
        .await
        .unwrap();
    let Ajax::Json(json) = answer else {
        panic!("{answer:?}")
    };
    let message = r#""message":"Unable to save due to 3 invalid settings.""#;
    assert!(json.contains(message), "{json}");
    let broken = r#""hyscribe_broken]":{"invalid_value":{"message":"Invalid value.","data":null}}"#;
    assert!(json.contains(broken), "{json}");
    let name = "SELECT COUNT(*) FROM wp_posts WHERE post_type = 'customize_changeset'";
    let count: i64 = sqlx::query_scalar(name).fetch_one(&mut conn).await.unwrap();
    assert_eq!(count, 0);
}

/// The notices of one setting are joined by code, in the order their codes
/// came.
#[test]
fn notices_are_joined_by_code() {
    let problem = |code: &str, message: &str| (code.to_string(), message.to_string());
    assert_eq!(hyscribe_phpser::json_encode(&for_js(&[])).unwrap(), b"true");
    let problems = [problem("a", "x"), problem("b", "y"), problem("a", "z")];
    let json = hyscribe_phpser::json_encode(&for_js(&problems)).unwrap();
    let expected = r#"{"a":{"message":"x z","data":null},"b":{"message":"y","data":null}}"#;
    assert_eq!(String::from_utf8(json).unwrap(), expected);
}

/// The settings a theme registers other than as an option or a theme mod are
/// left to a later port.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_s_other_settings_are_left_out() {
    use hyscribe_ext::CustomizeKind::Setting;
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let running = rig.site.running.as_ref().unwrap();
    let before = stored(&rig.db, "theme_mods_hyscribe-theme").await;
    for (id, kind) in [
        ("meta_x", "user_meta"),
        ("css_x", "custom_css"),
        ("menu_x", "nav_menu"),
    ] {
        let args = format!(r#"{{"type":"{kind}"}}"#);
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let added = running
            .theme
            .customize_add("hyscribe-theme", (Setting, id, &args, &[]));
        added.unwrap();
        let data = format!(r#"{{"{id}":{{"value":"x"}}}}"#);
        let mut conn = connect(&rig.db).await;
        let sent = rig.send(&mut conn, 1, &publishing(71, &data, &[])).await;
        assert!(unported(sent), "{id}");
        // Neither Additional CSS nor a mod is stored for it.
        let posts = "SELECT COUNT(*) FROM wp_posts WHERE post_type = 'custom_css'";
        let posts: i64 = sqlx::query_scalar(posts)
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(posts, 0, "{id}");
        let mods = stored(&rig.db, "theme_mods_hyscribe-theme").await;
        assert_eq!(mods, before, "{id}");
    }
}

/// The hooks fire with PHP's arguments, and what a filter answers is what
/// is saved and sent.
#[tokio::test(flavor = "multi_thread")]
async fn the_hooks_are_php_s() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let pairs = |pairs: Vec<(&str, Value)>| {
        let pairs = pairs.into_iter();
        Value::Array(
            pairs
                .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value))
                .collect(),
        )
    };
    let changed = pairs(vec![(
        "blogname",
        pairs(vec![("value", text("Filtered")), ("type", text("option"))]),
    )]);
    let theirs = pairs(vec![("theirs", Value::Int(1))]);
    let recorder = Recorder::new(
        &[
            ("customize_changeset_save_data", changed),
            ("customize_save_response", theirs.clone()),
        ],
        &[],
    );
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let mut conn = connect(&rig.db).await;
    let data = r#"{"blogname":{"value":"A name"}}"#;
    let titled = [("customize_changeset_title", "Named")];
    let post = publishing(72, data, &titled);
    let sent = within(Some(dispatch), rig.send(&mut conn, 1, &post))
        .await
        .unwrap();
    assert_eq!(
        sent,
        Ajax::Json(r#"{"success":true,"data":{"theirs":1}}"#.into())
    );
    let name: String =
        sqlx::query_scalar("SELECT option_value FROM wp_options WHERE option_name = 'blogname'")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!(name, "Filtered");
    let fired = recorder.fired();
    let has = |hook: &str, args: Vec<Value>| {
        let found = fired
            .iter()
            .any(|(name, value, got)| name == hook && *value == Value::Null && *got == args);
        assert!(found, "{hook}: {fired:?}");
    };
    has(
        "customize_post_value_set_blogname",
        vec![text("A name"), Value::Null],
    );
    has(
        "customize_post_value_set",
        vec![text("blogname"), text("A name"), Value::Null],
    );
    has("customize_save_validation_before", vec![Value::Null]);
    has("customize_save", vec![Value::Null]);
    has("customize_save_blogname", vec![Value::Null]);
    has("customize_save_after", vec![Value::Null]);
    let context = pairs(vec![
        ("uuid", text(&uuid(72))),
        ("title", text("Named")),
        ("status", text("publish")),
        ("date_gmt", Value::Null),
        ("post_id", Value::Bool(false)),
        ("previous_data", Value::Array(Vec::new())),
        ("manager", Value::Null),
    ]);
    let filter = fired
        .iter()
        .find(|(name, ..)| name == "customize_changeset_save_data");
    assert_eq!(filter.unwrap().2, vec![context]);
    // An answer that is refused goes through the same filter, and a
    // setting the extensions add a dynamic one for is not guessed at.
    let recorder = Recorder::new(&[("customize_save_response", theirs)], &[]);
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let wrong = publishing(73, r#"{"hyscribe_text":{"value":"bad"}}"#, &[]);
    let sent = within(Some(dispatch), rig.send(&mut conn, 1, &wrong))
        .await
        .unwrap();
    assert_eq!(
        sent,
        Ajax::Json(r#"{"success":false,"data":{"theirs":1}}"#.into())
    );
    let dispatch: Arc<dyn Dispatch> = Recorder::new(&[], &[]);
    let unknown = publishing(74, r#"{"no_such_setting":{"value":"x"}}"#, &[]);
    assert!(unported(
        within(Some(dispatch), rig.send(&mut conn, 1, &unknown)).await
    ));
}

/// Core's settings read the site as a save sees it.
#[tokio::test(flavor = "multi_thread")]
async fn core_settings_read_the_site_as_a_save_does() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let reads = LoginReads::new(&rig.site, Handle::current(), 0);
    let admin = read(|| {
        let row = reads.reads.wait(rig.site.db.user(1)).unwrap();
        Admin::new(&reads, &rig.site, row)
    });
    let ctx = context(1, "", "", rig.site.constants);
    let reading = Reading(&admin, &ctx);
    assert_eq!(
        read(|| reading.option("blogname")),
        word("HyScribe Default Install")
    );
    assert_eq!(
        read(|| reading.option("no_such_option")),
        Value::Bool(false)
    );
    assert!(!reading.supports(&["x"]));
    assert!(!reading.supports(&["custom-units"]));
    let units = hyscribe_ext::ThemeCall::AddSupport("custom-units".into(), Vec::new());
    rig.site
        .running
        .as_ref()
        .unwrap()
        .theme
        .answer(&units)
        .unwrap();
    assert!(reading.supports(&["custom-units"]));
    assert!(!reading.supports(&["custom-header", "video"]));
    assert_eq!(
        reading.support("custom-header", "width"),
        Value::Bool(false)
    );
    assert_eq!(reading.directory_uris(), (String::new(), String::new()));
    assert!(reading.attachment(1).is_none());
    // A site with no extensions runs none and supports nothing.
    let bare = crate::admin::saves::tests::unread::Unread::default();
    assert!(Acting::running(&bare).is_none());
    assert!(Acting::wp_hash(&bare, b"data").is_none());
    assert_eq!(bare.theme_support_args("custom-logo"), Value::Bool(false));
}

fn word(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn pairs(pairs: Vec<(&str, Value)>) -> Value {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    Value::Array(pairs.into_iter().map(|(n, v)| (key(n), v)).collect())
}

/// An extension that answers the filter of the changeset's data and nothing
/// else.
struct Changing(Value);

impl Dispatch for Changing {
    fn attached(&self, hook: &str) -> bool {
        hook == "customize_changeset_save_data"
    }

    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        self.0.clone()
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The value of the option `name`.
async fn stored(db: &Database, name: &str) -> Option<String> {
    let mut conn = connect(db).await;
    sqlx::query_scalar("SELECT option_value FROM wp_options WHERE option_name = ?")
        .bind(name)
        .fetch_optional(&mut conn)
        .await
        .unwrap()
}

/// What an extension's `customize_changeset_save_data` makes of the changeset
/// is what is published, and each of its entries is saved only where PHP's
/// `WP_Customize_Setting::save()` would: of this theme, known, allowed to the
/// user who saved it, valid and sanitized.
#[tokio::test(flavor = "multi_thread")]
async fn a_filtered_changeset_is_published_as_it_stands() {
    let _saves = SAVES.lock().await;
    let rig = Rig::open("", true).await;
    let entry = |kind: &str, value: &str, user: Value| {
        pairs(vec![
            ("value", word(value)),
            ("type", word(kind)),
            ("user_id", user),
        ])
    };
    let changed = pairs(vec![
        ("scalar", Value::Int(1)),
        ("novalue", pairs(vec![("type", word("option"))])),
        ("plain", entry("theme_mod", "x", Value::Null)),
        ("hyscribe-theme::", entry("theme_mod", "x", Value::Null)),
        ("other::hyscribe_text", entry("theme_mod", "x", Value::Null)),
        ("unknown", entry("option", "x", Value::Null)),
        ("default_role", entry("option", "p", Value::Int(900))),
        ("hyscribe_text", entry("option", "bad", Value::Null)),
        ("hyscribe_broken", entry("theme_mod", "x", Value::Null)),
        (
            "hyscribe-theme::hyscribe_text",
            entry("theme_mod", "good", Value::Null),
        ),
        ("blogname", entry("option", "Via filter", Value::Int(1))),
    ]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Changing(changed));
    let mut conn = connect(&rig.db).await;
    let post = publishing(80, r#"{"blogname":{"value":"Asked"}}"#, &[]);
    let sent = within(Some(dispatch), rig.send(&mut conn, 1, &post)).await;
    assert!(sent.is_ok(), "{sent:?}");
    assert_eq!(stored(&rig.db, "blogname").await.unwrap(), "Via filter");
    assert_eq!(stored(&rig.db, "default_role").await.unwrap(), "subscriber");
    assert_eq!(stored(&rig.db, "hyscribe_text").await, None);
    let mods = stored(&rig.db, "theme_mods_hyscribe-theme").await.unwrap();
    assert_eq!(mods, r#"a:1:{s:13:"hyscribe_text";s:9:"good51020";}"#);
    // A setting that is not ported stops the publish, which writes nothing.
    let css = pairs(vec![(
        "custom_css[hyscribe-theme]",
        pairs(vec![
            ("value", Value::Array(Vec::new())),
            ("type", word("custom_css")),
        ]),
    )]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Changing(css));
    let post = publishing(85, r#"{"blogname":{"value":"Asked"}}"#, &[]);
    let sent = within(Some(dispatch), rig.send(&mut conn, 1, &post)).await;
    assert!(unported(sent));
    // So does a setting the changeset names that is not ported.
    let header = pairs(vec![(
        "header_video",
        pairs(vec![("value", word("x")), ("type", word("option"))]),
    )]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Changing(header));
    let post = publishing(86, r#"{"blogname":{"value":"Asked"}}"#, &[]);
    let sent = within(Some(dispatch), rig.send(&mut conn, 1, &post)).await;
    assert!(unported(sent));
    // A changeset the filter made no list of is published empty.
    let dispatch: Arc<dyn Dispatch> = Arc::new(Changing(word("none")));
    let post = publishing(81, r#"{"blogname":{"value":"Asked"}}"#, &[]);
    let sent = within(Some(dispatch), rig.send(&mut conn, 1, &post)).await;
    assert!(sent.is_ok(), "{sent:?}");
    assert_eq!(stored(&rig.db, "blogname").await.unwrap(), "Via filter");
}

/// What `customized` and the data both name takes the data's value, in the
/// place `customized` gave it.
#[tokio::test(flavor = "multi_thread")]
async fn the_data_overrides_customized() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let customized = r#"{"blogname":"Customized","blogdescription":"Tagline"}"#;
    let data = r#"{"blogname":{"value":"Data"}}"#;
    let post = publishing(82, data, &[("customized", customized)]);
    let mut conn = connect(&rig.db).await;
    assert!(rig.send(&mut conn, 1, &post).await.is_ok());
    assert_eq!(stored(&rig.db, "blogname").await.unwrap(), "Data");
    assert_eq!(stored(&rig.db, "blogdescription").await.unwrap(), "Tagline");
}

/// A setting whose `update()` stores nothing leaves no theme mod behind, and
/// a publish still stores its siblings.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_that_updates_nothing_stores_nothing() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let mut conn = connect(&rig.db).await;
    let data = r#"{"blogname":{"value":"Kept"},"active_theme":{"value":"twentytwentyone"}}"#;
    assert!(
        rig.send(&mut conn, 1, &publishing(85, data, &[]))
            .await
            .is_ok()
    );
    assert_eq!(stored(&rig.db, "blogname").await.unwrap(), "Kept");
    let mods = stored(&rig.db, "theme_mods_hyscribe-theme").await;
    assert!(!mods.unwrap_or_default().contains("active_theme"));
}

/// The background image's thumbnail setting removes its own mod, as PHP's
/// `update()` does, and leaves the theme's other mods.
#[tokio::test(flavor = "multi_thread")]
async fn the_thumbnail_setting_removes_its_mod() {
    let _saves = SAVES.lock().await;
    let sql = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
        ('ext_note', 'supports', 'on'), \
        ('theme_mods_hyscribe-theme', 'a:2:{s:22:\"background_image_thumb\";s:1:\"x\";s:4:\"keep\";i:1;}', 'on');";
    let rig = Rig::new(sql).await;
    let support = hyscribe_ext::ThemeCall::AddSupport("custom-background".into(), Vec::new());
    rig.site
        .running
        .as_ref()
        .unwrap()
        .theme
        .answer(&support)
        .unwrap();
    let mut conn = connect(&rig.db).await;
    let data = r#"{"background_image_thumb":{"value":"y"}}"#;
    assert!(
        rig.send(&mut conn, 1, &publishing(86, data, &[]))
            .await
            .is_ok()
    );
    let mods = stored(&rig.db, "theme_mods_hyscribe-theme").await.unwrap();
    assert!(!mods.contains("background_image_thumb"), "{mods}");
    assert!(mods.contains("keep"), "{mods}");
}

/// A site with no extensions saves core's settings alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_without_extensions_saves_core_settings() {
    let _saves = SAVES.lock().await;
    let mut rig = Rig::new("").await;
    rig.site.running = None;
    let mut conn = connect(&rig.db).await;
    let data = r#"{"blogname":{"value":"Alone"},"hyscribe_text":{"value":"x"}}"#;
    let sent = rig.send(&mut conn, 1, &publishing(83, data, &[])).await;
    let Ok(Ajax::Json(sent)) = sent else {
        panic!("{sent:?}");
    };
    assert!(sent.contains("unrecognized"), "{sent}");
    let post = publishing(84, r#"{"blogname":{"value":"Alone"}}"#, &[]);
    assert!(rig.send(&mut conn, 1, &post).await.is_ok());
    assert_eq!(stored(&rig.db, "blogname").await.unwrap(), "Alone");
}

/// The SQL of a published `custom_css` post of the theme.
const CSS_POST: &str = "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, \
    post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, \
    to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, \
    menu_order, post_type, post_mime_type, comment_count) VALUES (1, NOW(), NOW(), 'old {}', \
    'hyscribe-theme', '', 'publish', 'closed', 'closed', '', 'hyscribe-theme', '', '', NOW(), \
    NOW(), '', 0, '', 0, 'custom_css', '', 0);";

/// A save of `value` as the Additional CSS of the theme.
fn styling(n: u32, value: &str) -> Post {
    let data = format!(r#"{{"custom_css[hyscribe-theme]":{{"value":"{value}"}}}}"#);
    publishing(n, &data, &[])
}

/// Additional CSS is kept in a `custom_css` post as PHP keeps it: made at
/// the first save, found by the theme mod or its name after.
#[tokio::test(flavor = "multi_thread")]
async fn every_css_save_is_php_s() {
    let _saves = SAVES.lock().await;
    let rig = Rig::open("", true).await;
    let quotes = r#"a::before { content: \"\\201C\"; }\n/* it's */"#;
    let both = r#"{"blogname":{"value":"With CSS"},"custom_css[hyscribe-theme]":{"value":"b { margin: 0; }"},"hyscribe_text":{"value":"x"}}"#;
    let customized = r#"{"custom_css[hyscribe-theme]":"c { top: 0; }"}"#;
    let red = styling(58, "a { color: red; }");
    let same = styling(60, "a { color: red; }");
    // (case, what is there before, the save, its user)
    let cases: Vec<(&str, Vec<Post>, Post, u64)> = vec![
        (
            "unfiltered-html",
            vec![],
            styling(51, "a { color: red; }"),
            1,
        ),
        (
            "markup-unfiltered-html",
            vec![],
            styling(53, "a {} </style><script>"),
            1,
        ),
        ("empty-unfiltered-html", vec![], styling(54, "0"), 1),
        ("quotes-unfiltered-html", vec![], styling(55, quotes), 1),
        (
            "with-others-unfiltered-html",
            vec![],
            publishing(56, both, &[]),
            1,
        ),
        (
            "customized-unfiltered-html",
            vec![],
            publishing(57, "", &[("customized", customized)]),
            1,
        ),
        (
            "update-unfiltered-html",
            vec![red],
            styling(59, "a { color: blue; }"),
            1,
        ),
        (
            "unchanged-unfiltered-html",
            vec![same],
            styling(61, "a { color: red; }"),
            1,
        ),
    ];
    for (name, before, post, user) in cases {
        let case = format!("customize-css-{name}");
        let setup = async |conn: &mut Connection| {
            for first in &before {
                let sent = rig.send(conn, 1, first).await;
                sent.map_err(|err| format!("{err:?}"))?;
            }
            Ok(())
        };
        let action = async |conn: &mut Connection, ()| {
            let sent = rig
                .send(conn, user, &post)
                .await
                .map_err(|err| format!("{err:?}"))?;
            assert_eq!(masked(&sent), php_answer(&case), "{case}");
            Ok(())
        };
        check_writes(&rig.db, &case, setup, action).await.unwrap();
    }
    // A post of the theme's name that no mod points to is found and updated.
    let case = "customize-css-found-by-name-unfiltered-html";
    let setup = async |conn: &mut Connection| {
        let sql = sqlx::raw_sql(CSS_POST);
        conn.execute(sql).await.map_err(|err| format!("{err:?}"))?;
        Ok(())
    };
    let post = styling(62, "new {}");
    let action = async |conn: &mut Connection, ()| {
        let sent = rig.send(conn, 1, &post).await;
        assert_eq!(masked(&sent.unwrap()), php_answer(case));
        Ok(())
    };
    check_writes(&rig.db, case, setup, action).await.unwrap();
}

/// Without the owner's leave to add unfiltered HTML nobody has `edit_css`.
#[tokio::test(flavor = "multi_thread")]
async fn additional_css_is_unauthorized_where_unfiltered_html_is_not_allowed() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let case = "customize-css-denied";
    let post = styling(52, "a { color: red; }");
    let action = async |conn: &mut Connection, ()| {
        let sent = rig.send(conn, 1, &post).await;
        assert_eq!(masked(&sent.unwrap()), php_answer(case));
        Ok(())
    };
    check_writes(&rig.db, case, async |_| Ok(()), action)
        .await
        .unwrap();
}

/// A user who may customize and add unfiltered HTML publishes the CSS as
/// themselves, whatever the setting says of the user who saved it.
#[tokio::test(flavor = "multi_thread")]
async fn a_designer_publishes_css_as_themselves() {
    let _saves = SAVES.lock().await;
    let rig = Rig::open("", true).await;
    let mut conn = connect(&rig.db).await;
    let sent = rig
        .send(&mut conn, DESIGNER, &styling(63, "d { top: 1px; }"))
        .await;
    assert!(sent.is_ok(), "{sent:?}");
    let author = "SELECT post_author FROM wp_posts WHERE post_type = 'custom_css'";
    let author: u64 = sqlx::query_scalar(author)
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(author, DESIGNER);
}

/// A save of as many settings as it takes goes through, and of one more
/// does not.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_takes_as_many_settings_as_the_bound() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let mut conn = connect(&rig.db).await;
    let many = |n: usize| {
        let entries = (0..n).map(|n| format!("\"s{n}\":null")).collect::<Vec<_>>();
        format!("{{{}}}", entries.join(","))
    };
    let sent = rig
        .send(
            &mut conn,
            1,
            &saving(98, Some("draft"), &many(MAX_SETTINGS), &[]),
        )
        .await;
    assert!(sent.is_ok(), "{sent:?}");
    let more = saving(99, Some("draft"), &many(MAX_SETTINGS + 1), &[]);
    assert!(unported(rig.send(&mut conn, 1, &more).await));
}

/// A changeset of as many bytes as the bound is saved, of one more is not.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_takes_as_many_bytes_as_the_bound() {
    let _saves = SAVES.lock().await;
    let rig = Rig::open("", true).await;
    let mut conn = connect(&rig.db).await;
    let value = |n: usize| format!(r#"{{"blogname":{{"value":"{}"}}}}"#, "x".repeat(n));
    let probe = saving(100, Some("draft"), &value(1), &[]);
    rig.send(&mut conn, 1, &probe).await.unwrap();
    let length = "SELECT LENGTH(post_content) FROM wp_posts WHERE post_name = ?";
    let length: usize = sqlx::query_scalar::<_, i64>(length)
        .bind(uuid(100))
        .fetch_one(&mut conn)
        .await
        .unwrap()
        .try_into()
        .unwrap();
    let fits = MAX_BYTES - (length - 1);
    let sent = rig
        .send(&mut conn, 1, &saving(101, Some("draft"), &value(fits), &[]))
        .await;
    assert!(sent.is_ok(), "{sent:?}");
    let over = saving(102, Some("draft"), &value(fits + 1), &[]);
    assert!(unported(rig.send(&mut conn, 1, &over).await));
}

/// The title of a changeset is kept as its saver may keep it.
#[tokio::test(flavor = "multi_thread")]
async fn a_title_is_filtered_unless_its_saver_may_add_unfiltered_html() {
    let _saves = SAVES.lock().await;
    let rig = Rig::open("", true).await;
    let mut conn = connect(&rig.db).await;
    let title = [("customize_changeset_title", "a & b")];
    for (n, user, kept) in [(103, 1, "a & b"), (104, AUTHOR, "a &amp; b")] {
        let post = saving(n, Some("draft"), "", &title);
        rig.send(&mut conn, user, &post).await.unwrap();
        let row = "SELECT post_title FROM wp_posts WHERE post_name = ?";
        let stored: String = sqlx::query_scalar(row)
            .bind(uuid(n))
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(stored, kept, "user {user}");
    }
}

/// A setting of a changeset is published as the user recorded as saving it,
/// with that user's rights; one with no user as the user who publishes.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_is_published_as_the_user_who_saved_it() {
    let _saves = SAVES.lock().await;
    let css = r#"{"value":"a { top: 0; }<script>x","user_id":1}"#;
    let own = r#"{"value":"Taken","type":"option"}"#;
    let data = format!(r#"{{"custom_css[hyscribe-theme]":{css},"blogname":{own}}}"#);
    let held = format!(
        "{}UPDATE wp_posts SET post_content = '{data}' WHERE post_name = '{}';",
        changeset(105, "draft", AUTHOR),
        uuid(105)
    );
    let rig = Rig::open(&held, true).await;
    let mut conn = connect(&rig.db).await;
    let name = "SELECT option_value FROM wp_options WHERE option_name = 'blogname'";
    let before: String = sqlx::query_scalar(name).fetch_one(&mut conn).await.unwrap();
    let publish = saving(105, Some("publish"), "", &[]);
    let sent = rig.send(&mut conn, AUTHOR, &publish).await;
    assert!(sent.is_ok(), "{sent:?}");
    let row = "SELECT post_author, post_content FROM wp_posts WHERE post_type = 'custom_css'";
    let (author, content): (u64, String) = sqlx::query_as(row).fetch_one(&mut conn).await.unwrap();
    assert_eq!(author, 1);
    assert_eq!(content, "a { top: 0; }<script>x");
    let after: String = sqlx::query_scalar(name).fetch_one(&mut conn).await.unwrap();
    assert_eq!(after, before);
}

/// A theme mod of a changeset that names no setting of the theme is left
/// out when it is published.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_mod_with_no_name_is_left_out() {
    let _saves = SAVES.lock().await;
    let data = r#"{"hyscribe-theme::":{"value":"x","type":"theme_mod","user_id":1},"::x":{"value":"y","type":"theme_mod","user_id":1}}"#;
    let held = format!(
        "{}UPDATE wp_posts SET post_content = '{data}' WHERE post_name = '{}';",
        changeset(106, "draft", 1),
        uuid(106)
    );
    let rig = Rig::new(&held).await;
    let mut conn = connect(&rig.db).await;
    let sent = rig
        .send(&mut conn, 1, &saving(106, Some("publish"), "", &[]))
        .await;
    assert!(sent.is_ok(), "{sent:?}");
}

/// A menu's item is stored as the user recorded as saving it, whose HTML is
/// filtered though the publishing user may add any.
#[tokio::test(flavor = "multi_thread")]
async fn a_menu_item_is_stored_as_the_user_who_saved_it() {
    let _saves = SAVES.lock().await;
    let item = r#"{"type":"custom","title":"Theirs","url":"http://example.test/","description":"<b>k</b><i onclick=x>i</i>","nav_menu_term_id":0,"position":1}"#;
    let data = format!(r#"{{"nav_menu_item[-1]":{{"value":{item},"user_id":{AUTHOR}}}}}"#);
    let held = format!(
        "{}UPDATE wp_posts SET post_content = '{data}' WHERE post_name = '{}';",
        changeset(107, "draft", 1),
        uuid(107)
    );
    let rig = Rig::open(&held, true).await;
    let mut conn = connect(&rig.db).await;
    let publish = saving(107, Some("publish"), "", &[]);
    let sent = rig.send(&mut conn, 1, &publish).await;
    assert!(sent.is_ok(), "{sent:?}");
    let row = "SELECT post_author, post_content FROM wp_posts WHERE post_title = 'Theirs'";
    let (author, content): (u64, String) = sqlx::query_as(row).fetch_one(&mut conn).await.unwrap();
    assert_eq!(author, AUTHOR);
    assert_eq!(content, "<b>k</b><i>i</i>");
}

/// What a menu's save may be refused with has the code of PHP's `WP_Error`;
/// a write that failed stops the save.
#[test]
fn a_menu_s_error_has_php_s_code() {
    use hyscribe_write::menus::MenuError;
    use hyscribe_write::terms::TermError;
    for (err, wanted) in [
        (MenuError::NotAnItem, "update_nav_menu_item_failed"),
        (MenuError::InvalidMenu, "invalid_menu_id"),
        (MenuError::Exists(b"Side".to_vec()), "menu_exists"),
        (MenuError::Term(TermError::MissingParent), "missing_parent"),
    ] {
        assert_eq!(menus::code(err).unwrap(), wanted);
    }
    let failed = MenuError::Term(TermError::Unported("a term"));
    assert!(unported(menus::code(failed)));
    assert!(unported(menus::code(MenuError::Write(Error::Unported(
        "a write"
    )))));
}

/// A setting whose params hold no value takes the one `customized` gives.
#[tokio::test(flavor = "multi_thread")]
async fn params_without_a_value_take_the_customized_one() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let mut conn = connect(&rig.db).await;
    let given = [(
        "customized",
        r#"{"hyscribe_text":"given","blogname":"Kept"}"#,
    )];
    let data = r#"{"hyscribe_text":{"note":"n"},"blogname":null}"#;
    let post = saving(110, Some("draft"), data, &given);
    let sent = rig.send(&mut conn, 1, &post).await.unwrap();
    assert!(masked(&sent).contains(r#""changeset_status":"draft""#));
    let row = "SELECT post_content FROM wp_posts WHERE post_name = ?";
    let content: String = sqlx::query_scalar(row)
        .bind(uuid(110))
        .fetch_one(&mut conn)
        .await
        .unwrap();
    let content = json_decode(content.as_bytes()).unwrap();
    let value = |id: &str| {
        let params = content.get_str(id)?;
        Some(params.get_str("value")?.to_php_string())
    };
    assert_eq!(value("hyscribe-theme::hyscribe_text").unwrap(), b"given");
    assert_eq!(value("blogname").unwrap(), b"Kept");
}

/// One's own changeset that another user is editing is left alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_another_user_edits_is_left_alone() {
    let _saves = SAVES.lock().await;
    let lock = format!(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
         SELECT ID, '_edit_lock', CONCAT(UNIX_TIMESTAMP(), ':{DESIGNER}') FROM wp_posts \
         WHERE post_name = '{}';",
        uuid(111)
    );
    let rig = Rig::new(&format!("{}{lock}", changeset(111, "draft", 1))).await;
    let mut conn = connect(&rig.db).await;
    let post = saving(111, Some("draft"), r#"{"blogname":{"value":"x"}}"#, &[]);
    let answer = rig.send(&mut conn, 1, &post).await;
    let Err(Error::Unported(why)) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!(why, "a changeset another user is editing");
}

/// An item under a menu or an item the changeset holds a bad value for is
/// not made, and a location names no menu for one that was not.
#[tokio::test(flavor = "multi_thread")]
async fn an_item_that_needs_a_refused_setting_is_not_made() {
    let _saves = SAVES.lock().await;
    let kept = concat!(
        r#"{"nav_menu_item[-1]":{"value":{"type":"custom","title":"In no menu","#,
        r#""url":"http://example.test/a","nav_menu_term_id":-5,"position":1}},"#,
        r#""nav_menu_item[-2]":{"value":{"type":"custom","title":"Under none","#,
        r#""url":"http://example.test/b","nav_menu_term_id":801,"menu_item_parent":-3,"position":1}},"#,
        r#""nav_menu[-5]":{"value":"text"},"nav_menu_item[-3]":{"value":"text"}}"#
    );
    let sql = changeset(112, "draft", 1).replacen("'{}'", &format!("'{kept}'"), 1);
    let rig = Rig::new(&format!("{MENUS}{sql}")).await;
    let mut conn = connect(&rig.db).await;
    let post = publishing(112, r#"{"blogname":{"value":"Published"}}"#, &[]);
    let sent = masked(&rig.send(&mut conn, 1, &post).await.unwrap());
    for refused in [
        r#"{"post_id":-1,"previous_post_id":null,"error":"nav_menu_setting_failure","status":"error"}"#,
        r#"{"post_id":-2,"previous_post_id":null,"error":"nav_menu_item_setting_failure","status":"error"}"#,
    ] {
        assert!(sent.contains(refused), "{sent}");
    }
    let made = "SELECT COUNT(*) FROM wp_posts WHERE post_title IN ('In no menu', 'Under none')";
    let made: i64 = sqlx::query_scalar(made).fetch_one(&mut conn).await.unwrap();
    assert_eq!(made, 0);
}

/// A new menu goes only to the locations that name it, where the user may
/// save them, and its update is listed before a later item's.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_menu_goes_where_the_user_may_put_it() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new(LOCATIONS).await;
    let running = rig.site.running.clone().unwrap();
    running.theme.read_from(&Arc::new(rig.site.clone()));
    let setup = async { crate::extensions::after_setup_theme(&running.theme) };
    within(Some(crate::extensions::dispatch(&running)), setup).await;
    let reads = LoginReads::new(&rig.site, Handle::current(), 0);
    let admin = read(|| {
        let row = reads.reads.wait(rig.site.db.user(1)).unwrap();
        Admin::new(&reads, &rig.site, row)
    });
    for (user, placed) in [(1, true), (0, false)] {
        let ctx = context(user, "http://example.test", "", admin.constants());
        let reading = Reading(&admin, &ctx);
        let chain = Site {
            reads: &reading,
            running: rig.site.running.as_ref(),
            stylesheet: "hyscribe-theme",
        };
        let mut write = rig.writer.begin().await.unwrap();
        let settings = saved_settings(
            br#"{"nav_menu_locations[primary]":{"value":-5},"nav_menu_locations[footer]":{"value":801}}"#,
            "hyscribe-theme",
        );
        let theme = ("hyscribe-theme", "HyScribe Theme");
        let publishing = Publishing::new(&mut write, (&admin, &chain), theme, settings);
        let mut publishing = publishing.await.unwrap();
        let menu = json_decode(br#"{"name":"Made"}"#).unwrap();
        let saved = publishing.menu(&mut write, &ctx, (-5, &menu));
        saved.await.unwrap();
        let item = json_decode(br#"{"type":"custom","title":"In it","nav_menu_term_id":0}"#);
        let saved = publishing.item(&mut write, &ctx, -6, item.unwrap());
        saved.await.unwrap();
        let mut response = Vec::new();
        publishing.amend(&mut write, &mut response).await.unwrap();
        let lists: Vec<_> = response
            .iter()
            .map(|(name, _)| name.to_php_string())
            .collect();
        let listed = [
            "nav_menu_updates",
            "widget_nav_menu_updates",
            "nav_menu_item_updates",
        ];
        assert_eq!(lists, listed.map(|name| name.as_bytes().to_vec()));
        let Some(Value::Array(menus)) = lookup(&response, "nav_menu_updates") else {
            panic!("{response:?}");
        };
        let id = field_of(&menus[0].1, "term_id");
        assert!(id > 0);
        let mods = write.option_value("theme_mods_hyscribe-theme").await;
        let mods = String::from_utf8(mods.unwrap().unwrap_or_default()).unwrap();
        let primary = format!("s:7:\"primary\";i:{id};");
        assert_eq!(mods.contains(&primary), placed, "{mods}");
        assert!(!mods.contains("footer"), "{mods}");
        drop(write);
    }
}

/// The number `name` holds in the array `value`.
fn field_of(value: &Value, name: &str) -> i64 {
    value.get_str(name).map_or(0, Value::to_int)
}

/// A post made for a menu without a changeset named goes with the one the
/// manager adopts, or a new one's, and its title keeps the HTML its user may post.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_made_without_a_changeset_goes_with_the_adopted_one() {
    let _saves = SAVES.lock().await;
    let params = object(vec![
        ("post_type", Value::String(b"page".to_vec())),
        (
            "post_title",
            Value::String(b"A <script>1</script> page".to_vec()),
        ),
    ]);
    let post = [(Key::String(b"params".to_vec()), Value::Array(params))];
    for (unfiltered, held) in [(false, true), (true, false)] {
        let draft = changeset(240, "draft", 1);
        let rig = Rig::open(if held { &draft } else { "" }, unfiltered).await;
        let mut conn = connect(&rig.db).await;
        let sent = rig.sent(&mut conn, (create_post, 1), &post).await;
        assert!(matches!(sent, Ok(Ajax::Json(_))));
        let made = "SELECT p.post_title, m.meta_value FROM wp_posts p \
            JOIN wp_postmeta m ON m.post_id = p.ID \
            WHERE m.meta_key = '_customize_changeset_uuid'";
        let made: Vec<(String, String)> = sqlx::query_as(made).fetch_all(&mut conn).await.unwrap();
        let [(title, named)] = &made[..] else {
            panic!("{made:?}");
        };
        assert_eq!(title.contains("<script>"), unfiltered, "{title}");
        assert_eq!(*named == uuid(240), held, "{named}");
        assert_eq!(named.len(), 36);
    }
}

/// The screen and the save agree on what their user may do: post any HTML,
/// and show a draft made for a menu that is theirs to edit and to publish.
#[tokio::test(flavor = "multi_thread")]
async fn the_screen_and_the_save_read_the_same_user() {
    let _saves = SAVES.lock().await;
    let posts = "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES \
            (902, 'wp_capabilities', 'a:1:{s:11:\"contributor\";b:1;}'); \
        INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_registered, display_name) \
            VALUES (902, 'cz-drafts', '', 'cz-drafts', 'cz-drafts@example.test', '2026-01-01 00:00:00', 'cz-drafts'); \
        INSERT INTO wp_posts (ID, post_author, post_status, post_type, post_title, post_content, \
            post_excerpt, to_ping, pinged, post_content_filtered) VALUES \
            (811, 901, 'auto-draft', 'post', 'A', '', '', '', '', ''), \
            (812, 902, 'draft', 'post', 'B', '', '', '', '', ''), \
            (813, 901, 'publish', 'post', 'C', '', '', '', '', '');";
    for unfiltered in [true, false] {
        let rig = Rig::open(posts, unfiltered).await;
        for (user, may) in [
            (1, [true, true, false]),
            (AUTHOR, [true, false, false]),
            (902, [false, false, false]),
        ] {
            let reads = LoginReads::new(&rig.site, Handle::current(), 0);
            read(|| {
                let row = reads.reads.wait(rig.site.db.user(user)).unwrap();
                let admin = Admin::new(&reads, &rig.site, row);
                let ctx = context(user, "", "", rig.site.constants);
                let reading = Reading(&admin, &ctx);
                let both: [&dyn Reads; 2] = [&admin, &reading];
                for of in both {
                    assert_eq!(of.unfiltered_html(), unfiltered && user == 1, "{user}");
                    let made = [811, 812, 813].map(|id| of.created_post(id));
                    assert_eq!(made, may, "{user}");
                    let sizes = of.image_sizes();
                    for size in ["thumbnail", "medium_large", "2048x2048"] {
                        assert!(sizes.iter().any(|known| known == size), "{sizes:?}");
                    }
                }
            });
        }
    }
}

/// `customize_trash` trashes the user's own draft, pending and auto-draft
/// changesets (including an adopted one and any draft stubs made for its
/// menus), reports already-trashed or missing changesets, and refuses
/// another author's, a locked one, one with autosaves, `EMPTY_TRASH_DAYS=0`,
/// or a published/scheduled changeset with 501 (ADR 0037).
#[tokio::test(flavor = "multi_thread")]
async fn trashing_a_changeset_trashes_own_draft_and_stubs_and_refuses_unported() {
    let _saves = SAVES.lock().await;
    for (n, status) in [(301, "draft"), (302, "pending"), (303, "auto-draft")] {
        let rig = Rig::new(&changeset(n, status, 1)).await;
        let mut conn = connect(&rig.db).await;
        let post = vec![field("customize_changeset_uuid", &uuid(n))];
        let routed = crate::admin::saves::ajax_handler(b"customize_trash").unwrap();
        let sent = rig.sent(&mut conn, (routed, 1), &post).await.unwrap();
        assert_eq!(
            sent,
            Ajax::Json(
                r#"{"success":true,"data":{"message":"Changes trashed successfully."}}"#.into()
            ),
            "{status}"
        );
        let row: (String, String) = sqlx::query_as(
            "SELECT p.post_status, m.meta_value FROM wp_posts p \
             JOIN wp_postmeta m ON m.post_id = p.ID AND m.meta_key = '_wp_trash_meta_status' \
             WHERE p.post_name = ?",
        )
        .bind(uuid(n))
        .fetch_one(&mut conn)
        .await
        .unwrap();
        assert_eq!(row, ("trash".into(), status.into()));
    }

    // Adopted draft changeset with a menu draft stub: trashing trashes the stub too,
    // and trashing again answers `changeset_already_trashed`.
    let draft = format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
         post_title, post_excerpt, post_status, comment_status, ping_status, post_password, \
         post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
         post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES \
         (950, 1, NOW(), NOW(), '', 'Stub', '', 'draft', 'closed', 'closed', '', 'stub', \
          '', '', NOW(), NOW(), '', 0, '', 0, 'page', '', 0), \
         (951, 1, NOW(), NOW(), '{{\"nav_menus_created_posts\":{{\"value\":[950]}}}}', '', '', \
          'draft', 'closed', 'closed', '', '{}', '', '', NOW(), NOW(), '', 0, '', 0, \
          'customize_changeset', '', 0);",
        uuid(304)
    );
    let rig = Rig::new(&draft).await;
    let mut conn = connect(&rig.db).await;
    let sent = rig.sent(&mut conn, (trash, 1), &[]).await.unwrap();
    assert_eq!(
        sent,
        Ajax::Json(r#"{"success":true,"data":{"message":"Changes trashed successfully."}}"#.into())
    );
    let stub: (String,) = sqlx::query_as("SELECT post_status FROM wp_posts WHERE ID = 950")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(stub.0, "trash");
    let again = rig
        .sent(
            &mut conn,
            (trash, 1),
            &[field("customize_changeset_uuid", &uuid(304))],
        )
        .await
        .unwrap();
    assert_eq!(
        again,
        Ajax::Json(
            r#"{"success":false,"data":{"message":"Changes have already been trashed.","code":"changeset_already_trashed"}}"#
                .into()
        )
    );
    // Missing changeset.
    let missing = rig
        .sent(
            &mut conn,
            (trash, 1),
            &[field("customize_changeset_uuid", &uuid(399))],
        )
        .await
        .unwrap();
    assert_eq!(
        missing,
        Ajax::Json(
            r#"{"success":false,"data":{"message":"No changes saved yet, so there is nothing to trash.","code":"non_existent_changeset"}}"#
                .into()
        )
    );

    // Unported cases answer 501 (`Error::Unported`): another author, locked by another,
    // autosave revision, `publish`, `future`, and `EMPTY_TRASH_DAYS = 0`.
    let unported_sql = format!(
        "{}{}{}{}{}
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value)
         SELECT ID, '_edit_lock', CONCAT(UNIX_TIMESTAMP() + 60, ':900')
         FROM wp_posts WHERE post_name = '{}';
         INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, post_title, \
          post_excerpt, post_status, comment_status, ping_status, post_password, post_name, \
          to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, \
          guid, menu_order, post_type, post_mime_type, comment_count)
         SELECT 1, NOW(), NOW(), '{{}}', '', '', 'inherit', 'closed', 'closed', '', \
          CONCAT(ID, '-autosave-v1'), '', '', NOW(), NOW(), '', ID, '', 0, 'revision', '', 0
         FROM wp_posts WHERE post_name = '{}';",
        changeset(310, "draft", DESIGNER),
        changeset(311, "draft", 1),
        changeset(312, "draft", 1),
        changeset(313, "publish", 1),
        changeset(314, "future", 1),
        uuid(311),
        uuid(312),
    );
    // One scratch database at a time: the last rig and its connection go first.
    drop((conn, rig));
    let rig = Rig::new(&unported_sql).await;
    let mut conn = connect(&rig.db).await;
    for n in [310, 311, 312, 313, 314] {
        let post = vec![field("customize_changeset_uuid", &uuid(n))];
        let err = rig.sent(&mut conn, (trash, 1), &post).await;
        assert!(matches!(err, Err(Error::Unported(_))), "{n}: {err:?}");
    }
    // On a classic theme (`hyscribe-theme`), `customize_refresh_nonces`
    // includes `update-widget` before `customize-menus`.
    let reads = LoginReads::new(&rig.site, Handle::current(), 0);
    let refreshed = read(|| {
        let user = reads.reads.wait(rig.site.db.user(1)).unwrap();
        let admin = Admin::new(&reads, &rig.site, user);
        crate::admin::customize::refresh_nonces(&admin)
    });
    let refreshed = String::from_utf8(refreshed).unwrap();
    let widget_at = refreshed.find("\"update-widget\":").unwrap();
    let menus_at = refreshed.find("\"customize-menus\":").unwrap();
    assert!(widget_at < menus_at, "{refreshed}");
    drop((conn, rig));
    let mut rig_no_trash = Rig::new(&changeset(315, "draft", 1)).await;
    rig_no_trash.site.constants.empty_trash_days = 0;
    let mut conn2 = connect(&rig_no_trash.db).await;
    let err = rig_no_trash
        .sent(
            &mut conn2,
            (trash, 1),
            &[field("customize_changeset_uuid", &uuid(315))],
        )
        .await;
    assert!(matches!(err, Err(Error::Unported(_))), "{err:?}");
}

/// `customize_dismiss_autosave_or_lock` clears the user's own lock and
/// dismisses their auto-draft changesets, committing lock removal even when
/// no autosave revision exists, and refuses another user's changeset, a lock
/// held by another user, or autosave revisions with 501 (ADR 0037).
#[tokio::test(flavor = "multi_thread")]
async fn dismissing_own_lock_and_auto_drafts_works_and_refuses_unported() {
    let _saves = SAVES.lock().await;
    let sql = format!(
        "{}{}{}{}{}{}
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value)
         SELECT ID, '_edit_lock', CONCAT(UNIX_TIMESTAMP(), ':1')
         FROM wp_posts WHERE post_name IN ('{}', '{}', '{}');
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value)
         SELECT ID, '_edit_lock', CONCAT(UNIX_TIMESTAMP() + 60, ':900')
         FROM wp_posts WHERE post_name = '{}';
         INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, post_title, \
          post_excerpt, post_status, comment_status, ping_status, post_password, post_name, \
          to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, \
          guid, menu_order, post_type, post_mime_type, comment_count)
         SELECT 1, NOW(), NOW(), '{{}}', '', '', 'inherit', 'closed', 'closed', '', \
          CONCAT(ID, '-autosave-v1'), '', '', NOW(), NOW(), '', ID, '', 0, 'revision', '', 0
         FROM wp_posts WHERE post_name = '{}';",
        changeset(320, "draft", 1),
        changeset(321, "draft", 1),
        changeset(322, "draft", 1),
        changeset(323, "draft", 1),
        changeset(324, "draft", DESIGNER),
        changeset(325, "auto-draft", 1),
        uuid(320),
        uuid(321),
        uuid(323),
        uuid(322),
        uuid(323),
    );
    let rig = Rig::new(&sql).await;
    let mut conn = connect(&rig.db).await;
    let lock_count = async |conn: &mut Connection, n: u32| -> i64 {
        let (c,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM wp_postmeta m JOIN wp_posts p ON p.ID = m.post_id \
             WHERE p.post_name = ? AND m.meta_key = '_edit_lock'",
        )
        .bind(uuid(n))
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        c
    };

    // Dismiss own lock alone.
    let routed = crate::admin::saves::ajax_handler(b"customize_dismiss_autosave_or_lock").unwrap();
    let sent = rig
        .sent(
            &mut conn,
            (routed, 1),
            &[
                field("customize_changeset_uuid", &uuid(320)),
                field("dismiss_lock", "1"),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        sent,
        Ajax::Json(r#"{"success":true,"data":"changeset_lock_dismissed"}"#.into())
    );
    assert_eq!(lock_count(&mut conn, 320).await, 0);

    // Dismiss own lock AND autosave on a draft with no autosave revision:
    // lock is removed (committed) and answer is 404 `no_autosave_revision_to_delete`.
    let sent = rig
        .sent(
            &mut conn,
            (dismiss, 1),
            &[
                field("customize_changeset_uuid", &uuid(321)),
                field("dismiss_lock", "1"),
                field("dismiss_autosave", "1"),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        sent,
        Ajax::JsonStatus(
            axum::http::StatusCode::NOT_FOUND,
            r#"{"success":false,"data":"no_autosave_revision_to_delete"}"#.into()
        )
    );
    assert_eq!(lock_count(&mut conn, 321).await, 0);

    // Dismiss autosave alone on own draft locked by another user (no autosaves):
    // returns 404 and leaves the lock untouched.
    let sent = rig
        .sent(
            &mut conn,
            (dismiss, 1),
            &[
                field("customize_changeset_uuid", &uuid(322)),
                field("dismiss_autosave", "1"),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        sent,
        Ajax::JsonStatus(
            axum::http::StatusCode::NOT_FOUND,
            r#"{"success":false,"data":"no_autosave_revision_to_delete"}"#.into()
        )
    );
    assert_eq!(lock_count(&mut conn, 322).await, 1);

    // Dismiss own lock on own draft that has an autosave revision (without `dismiss_autosave`).
    let sent = rig
        .sent(
            &mut conn,
            (dismiss, 1),
            &[
                field("customize_changeset_uuid", &uuid(323)),
                field("dismiss_lock", "1"),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        sent,
        Ajax::Json(r#"{"success":true,"data":"changeset_lock_dismissed"}"#.into())
    );
    assert_eq!(lock_count(&mut conn, 323).await, 0);

    // Unported: another user's changeset, lock held by another user, autosave revision.
    for post in [
        vec![
            field("customize_changeset_uuid", &uuid(324)),
            field("dismiss_lock", "1"),
        ],
        vec![
            field("customize_changeset_uuid", &uuid(322)),
            field("dismiss_lock", "1"),
        ],
        vec![
            field("customize_changeset_uuid", &uuid(323)),
            field("dismiss_autosave", "1"),
        ],
    ] {
        let err = rig.sent(&mut conn, (dismiss, 1), &post).await;
        assert!(matches!(err, Err(Error::Unported(_))), "{post:?}: {err:?}");
    }

    // Dismissing auto-drafts: on an `auto-draft` keeps that one, then with no
    // changeset dismisses the remaining auto-draft and a second call answers 404.
    let auto_sql = format!(
        "{}{}",
        changeset(330, "auto-draft", 1),
        changeset(331, "auto-draft", 1),
    );
    drop((conn, rig));
    let rig = Rig::new(&auto_sql).await;
    let mut conn = connect(&rig.db).await;
    let keep_one = rig
        .sent(
            &mut conn,
            (dismiss, 1),
            &[
                field("customize_changeset_uuid", &uuid(330)),
                field("dismiss_autosave", "1"),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        keep_one,
        Ajax::Json(r#"{"success":true,"data":"auto_draft_dismissed"}"#.into())
    );
    let rest = rig
        .sent(
            &mut conn,
            (dismiss, 1),
            &[field("dismiss_lock", "1"), field("dismiss_autosave", "1")],
        )
        .await
        .unwrap();
    assert_eq!(
        rest,
        Ajax::Json(r#"{"success":true,"data":"auto_draft_dismissed"}"#.into())
    );
    let none_left = rig
        .sent(&mut conn, (dismiss, 1), &[field("dismiss_autosave", "1")])
        .await
        .unwrap();
    assert_eq!(
        none_left,
        Ajax::JsonStatus(
            axum::http::StatusCode::NOT_FOUND,
            r#"{"success":false,"data":"no_auto_draft_to_delete"}"#.into()
        )
    );
}
