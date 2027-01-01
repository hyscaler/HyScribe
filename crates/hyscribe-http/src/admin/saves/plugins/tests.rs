// SPDX-License-Identifier: AGPL-3.0-or-later

//! The activation and deactivation against the write oracle
//! (`reference/writes/actions-plugins.php`), with the test extension's
//! manifest installed in a folder of the test's own.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hyscribe_db::{Connection, Writer};
use hyscribe_ext::decisions;
use hyscribe_phpser::{Key, Value};
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use hyscribe_write::options::{Autoload, Meta, delete_option, update_metadata, update_option};
use hyscribe_write::posts::wp_trash_post;

use super::super::tests::unread::Unread;
use super::super::tests::{SITE, acted, asked, fields, turn, writer};
use super::super::{act, handler};
use super::*;

use crate::admin::saves::posts::tests::{admin, unnonced};
use crate::extensions::REASON_LIMIT;
use crate::extensions::tests::{FILE, MANIFEST, install};

mod at_once;
mod block_template_saves;
mod block_templates;
mod files;

/// A plugins folder with the test extension installed, and its own folder.
fn plugins() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let folder = install(dir.path());
    (dir, folder)
}

fn list(files: &[&str]) -> Value {
    let files = files
        .iter()
        .map(|file| Value::String(file.as_bytes().to_vec()));
    Value::Array((0..).map(Key::Int).zip(files).collect())
}

/// `recently_activated` as the cases that have one start from.
fn recent() -> Value {
    Value::Array(vec![
        (Key::String(FILE.into()), Value::Int(4_102_444_800)),
        (
            Key::String(b"old/old.php".to_vec()),
            Value::Int(1_000_000_000),
        ),
    ])
}

/// `action` of the test extension from the given options, as the golden
/// `admin-plugins-<golden>`, redirecting to `done`, extensions in `dir`.
async fn case(
    writer: &Writer,
    golden: &str,
    (active, recently, hooks): (&[&str], Option<Value>, Option<&str>),
    (action, done): (&'static [u8], &str),
    dir: Option<&Path>,
) {
    in_uploads(
        writer,
        golden,
        (active, recently, hooks),
        (action, done),
        (dir, None),
    )
    .await;
}

/// [`case`] on a site whose extensions place files in `uploads`.
async fn in_uploads(
    writer: &Writer,
    golden: &str,
    (active, recently, hooks): (&[&str], Option<Value>, Option<&str>),
    (action, done): (&'static [u8], &str),
    (dir, uploads): (Option<&Path>, Option<Arc<crate::Uploads>>),
) {
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        update_option(&mut write, "active_plugins", &list(active), None)
            .await
            .unwrap();
        if let Some(recently) = &recently {
            update_option(
                &mut write,
                "recently_activated",
                recently,
                Some(Autoload::Off),
            )
            .await
            .unwrap();
        }
        if let Some(hooks) = hooks {
            let hooks = Value::String(hooks.as_bytes().to_vec());
            update_option(&mut write, "ext_hooks", &hooks, None)
                .await
                .unwrap();
        }
        // The acting user's own locale, in the cases named so.
        if golden.ends_with("-own") {
            let (locale, any) = (Value::String(b"tlh".to_vec()), Value::String(Vec::new()));
            update_metadata(&mut write, Meta::User, 1, "locale", &locale, &any)
                .await
                .unwrap();
        }
        // The Sample Page in the trash, which the extension takes out again.
        if golden.ends_with("-untrash") {
            wp_trash_post(&mut write, &admin(), 2).await.unwrap();
            let id = Value::Int(2);
            update_option(&mut write, "ext_probe", &id, None)
                .await
                .unwrap();
        }
        if golden.ends_with("-zoned") {
            let zone = Value::String(b"America/New_York".to_vec());
            update_option(&mut write, "timezone_string", &zone, None)
                .await
                .unwrap();
        }
        if golden.ends_with("-german") {
            let german = Value::String(b"de_DE".to_vec());
            update_option(&mut write, "WPLANG", &german, None)
                .await
                .unwrap();
        }
        write.commit().await.unwrap();
        Ok::<(), String>(())
    };
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap();
    let action = async |conn: &mut Connection, ()| {
        let get = fields(&format!(
            "action={}&plugin={FILE}&plugin_status=all&paged=1&s=",
            text(action)
        ));
        let asked = Asked {
            now,
            form: None,
            ..asked("/hs-admin/plugins", &get, &[])
        };
        let handler = handler("plugins", action).unwrap();
        let site = Unread(
            Default::default(),
            false,
            dir.map(|dir| Runtime::new(dir, dir)),
            uploads.clone(),
        );
        let answer = match golden {
            // Once, as each run makes every picture; its statements' failures
            // are tested with a small one (`extensions/images/tests.rs`).
            "activate-images" => act(writer.begin_on(conn).await, handler, &asked, &site).await,
            _ => acted(writer, conn, (handler, &site), &asked).await,
        };
        let to = format!("{SITE}/hs-admin/plugins?{done}=true&plugin_status=all&paged=1&s=");
        assert_eq!(answer.map_err(|e| format!("{e:?}"))?, Answer::Redirect(to));
        if golden.ends_with("-hash") {
            settle_key(conn).await;
        }
        Ok(())
    };
    let golden = format!("admin-plugins-{golden}");
    check_writes(&fixture_database(), &golden, setup, action)
        .await
        .unwrap();
}

/// Each case writes PHP's rows, as one action whose every statement can
/// fail; the decided permissions stay through both (ADR 0032).
#[tokio::test(flavor = "multi_thread")]
async fn the_actions_write_php_s_rows() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, folder) = plugins();
    let path = dir.path();
    std::fs::write(folder.join(hyscribe_ext::faults::FILE), "nonsense").unwrap();
    case(
        &writer,
        "activate",
        (&[], None, None),
        (b"activate", "activate"),
        Some(path),
    )
    .await;
    assert!(folder.join(decisions::FILE).is_file());
    assert!(!folder.join(hyscribe_ext::faults::FILE).exists());
    let other = ["wordfence/wordfence.php"];
    case(
        &writer,
        "activate-sorted",
        (&other, None, None),
        (b"activate", "activate"),
        Some(path),
    )
    .await;
    case(
        &writer,
        "activate-recent",
        (&[], Some(recent()), None),
        (b"activate", "activate"),
        Some(path),
    )
    .await;
    case(
        &writer,
        "deactivate",
        (&[FILE], None, None),
        (b"deactivate", "deactivate"),
        Some(path),
    )
    .await;
    assert!(folder.join(decisions::FILE).is_file());
    let both = [FILE, "wordfence/wordfence.php"];
    case(
        &writer,
        "deactivate-kept",
        (&both, None, None),
        (b"deactivate", "deactivate"),
        Some(path),
    )
    .await;
    let inactive = (&[][..], Some(recent()), None);
    case(
        &writer,
        "deactivate-inactive",
        inactive,
        (b"deactivate", "deactivate"),
        Some(path),
    )
    .await;
    // A site without extensions runs none, nor does one whose folder of
    // the plugin is gone, and both write the same rows.
    let gone = tempfile::tempdir().unwrap();
    for path in [None, Some(gone.path())] {
        case(
            &writer,
            "deactivate",
            (&[FILE], None, None),
            (b"deactivate", "deactivate"),
            path,
        )
        .await;
    }
}

/// An activation inserting the extension's posts writes PHP's rows, its
/// save callbacks and the clock included.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_inserts_posts_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let posts = (&[][..], None, Some("posts"));
    let activate = (b"activate".as_slice(), "activate");
    case(&writer, "activate-posts", posts, activate, Some(dir.path())).await;
}

/// An activation scheduling and clearing the extension's cron events
/// writes PHP's `cron` option, a duplicate single event left out.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_schedules_events_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let cron = (&[][..], None, Some("cron"));
    let activate = (b"activate".as_slice(), "activate");
    case(&writer, "activate-cron", cron, activate, Some(dir.path())).await;
}

/// An activation scheduling events of the recurrences the manifest adds
/// writes PHP's `cron` option with their intervals, and refuses a name
/// nobody added as `wp_schedule_event()` does.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_schedules_recurrences_of_its_own_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let recurrence = (&[][..], None, Some("recurrence"));
    let activate = (b"activate".as_slice(), "activate");
    let at = Some(dir.path());
    case(&writer, "activate-recurrence", recurrence, activate, at).await;
}

/// An activation updating, trashing and deleting the extension's posts
/// writes PHP's rows: revisions, old slugs, trash meta and deletes.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_edits_posts_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let edits = (&[][..], None, Some("edits"));
    let activate = (b"activate".as_slice(), "activate");
    case(&writer, "activate-edits", edits, activate, Some(dir.path())).await;
}

/// An activation writing and reading the acting user's options writes and
/// reads them as PHP does, under the table prefix unless global.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_keeps_user_options_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let options = (&[][..], None, Some("user-options"));
    let activate = (b"activate".as_slice(), "activate");
    case(
        &writer,
        "activate-user-options",
        options,
        activate,
        Some(dir.path()),
    )
    .await;
}

/// An activation writing user 1's profile fields and sign in name writes
/// PHP's rows and answers PHP's refusals.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_writes_users_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let writes = (&[][..], None, Some("user-writes"));
    let activate = (b"activate".as_slice(), "activate");
    case(
        &writer,
        "activate-user-writes",
        writes,
        activate,
        Some(dir.path()),
    )
    .await;
}

/// The date functions answer as PHP's in UTC, in a zone with summer time and
/// in a language whose files are not installed.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_formats_dates_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let dates: (&[&str], Option<Value>, Option<&str>) = (&[], None, Some("dates"));
    let activate = (b"activate".as_slice(), "activate");
    for golden in [
        "activate-dates",
        "activate-dates-zoned",
        "activate-dates-german",
    ] {
        case(&writer, golden, dates.clone(), activate, Some(dir.path())).await;
    }
}

/// Checks the key `wp_hash()` drew and stored, then sets it to the `k`s the
/// oracle's `random_password` filter gives PHP, so the rows compare.
async fn settle_key(conn: &mut Connection) {
    let read = "SELECT option_value FROM wp_options WHERE option_name = 'secret_key'";
    let key: String = sqlx::query_scalar(read)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(key.len(), 64, "{key}");
    assert!(
        key.bytes().all(|b| b == b' ' || b.is_ascii_graphic()),
        "{key}"
    );
    let settle =
        "UPDATE wp_options SET option_value = REPEAT('k', 64) WHERE option_name = 'secret_key'";
    sqlx::query(settle).execute(&mut *conn).await.unwrap();
}

/// An activation that asks for the locale stores PHP's answers: the site's,
/// or the acting user's own; switching to it and back is false.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_reads_the_locale_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let locale: (&[&str], Option<Value>, Option<&str>) = (&[], None, Some("locale"));
    let activate = (b"activate".as_slice(), "activate");
    for golden in ["activate-locale", "activate-locale-own"] {
        case(&writer, golden, locale.clone(), activate, Some(dir.path())).await;
    }
}

/// An activation that asks for the site's addresses stores PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_reads_the_site_s_addresses_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let addresses = (&[][..], None, Some("addresses"));
    let activate = (b"activate".as_slice(), "activate");
    case(
        &writer,
        "activate-addresses",
        addresses,
        activate,
        Some(dir.path()),
    )
    .await;
}

/// An activation that signs with the plugin's own scheme stores the site's
/// `secret_key` as PHP's `wp_salt()` does.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_signing_stores_the_secret_key_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let hash = (&[][..], None, Some("hash"));
    let activate = (b"activate".as_slice(), "activate");
    case(&writer, "activate-hash", hash, activate, Some(dir.path())).await;
}

/// An activation writing user meta of its own (SDK 0.8) writes PHP's rows.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_writes_user_meta_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let usermeta = (&[][..], None, Some("usermeta-write"));
    let activate = (b"activate".as_slice(), "activate");
    case(
        &writer,
        "activate-usermeta",
        usermeta,
        activate,
        Some(dir.path()),
    )
    .await;
}

/// An activation adding its role from another's, giving capabilities and
/// bringing the role in line with another's (SDK 0.8) writes PHP's rows.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_adds_roles_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let roles = (&[][..], None, Some("roles"));
    let activate = (b"activate".as_slice(), "activate");
    case(&writer, "activate-roles", roles, activate, Some(dir.path())).await;
}

/// An activation placing a picture of its package in the uploads folder,
/// its attachment with its sizes, and two folders kept from the web, as
/// WooCommerce's installer does, writes PHP's rows and files.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_places_uploads_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, folder) = plugins();
    let public = folder.join("public/assets");
    std::fs::create_dir_all(&public).unwrap();
    let picture = include_bytes!("../../../../../hyscribe-image/tests/corpus/large.png");
    std::fs::write(public.join("placeholder.png"), picture).unwrap();
    let base = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = Arc::new(crate::Uploads::new(base.path().into(), 1 << 20, limits));
    let state = (&[][..], None, Some("uploads"));
    let activate = (b"activate".as_slice(), "activate");
    let at = (Some(dir.path()), Some(uploads));
    in_uploads(&writer, "activate-uploads", state, activate, at).await;
    let mut names: Vec<String> = std::fs::read_dir(base.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let sizes = ["1024x745", "150x150", "300x218", "768x559"];
    let mut expected: Vec<String> = sizes
        .map(|size| format!("ext-placeholder-{size}.png"))
        .into();
    expected.extend(["ext-logs", "ext-placeholder.png", "ext_uploads"].map(String::from));
    expected.sort();
    assert_eq!(names, expected);
    assert_eq!(
        std::fs::read(base.path().join("ext-placeholder.png")).unwrap(),
        picture
    );
    for (folder, htaccess) in [
        ("ext_uploads", "deny from all"),
        ("ext-logs", "Options -Indexes"),
    ] {
        let read = |name: &str| std::fs::read(base.path().join(folder).join(name)).unwrap();
        assert_eq!(
            (read("index.html"), read(".htaccess")),
            (Vec::new(), htaccess.into())
        );
    }
}

/// An activation editing images with the SDK's editor answers what PHP's
/// answers for the same calls and writes PHP's rows for the two it saves as
/// attachments; the files are its own folder's and the month's.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_edits_images_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, folder) = plugins();
    let public = folder.join("public/assets");
    std::fs::create_dir_all(&public).unwrap();
    let picture = include_bytes!("../../../../../hyscribe-image/tests/corpus/large.png");
    let side = include_bytes!("../../../../../hyscribe-image/tests/corpus/orient-6.jpg");
    std::fs::write(public.join("placeholder.png"), picture).unwrap();
    std::fs::write(public.join("side.jpg"), side).unwrap();
    let base = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = Arc::new(crate::Uploads::new(base.path().into(), 1 << 20, limits));
    let state = (&[][..], None, Some("images"));
    let activate = (b"activate".as_slice(), "activate");
    let at = (Some(dir.path()), Some(uploads));
    in_uploads(&writer, "activate-images", state, activate, at).await;
    let names = |folder: &Path| {
        let entries = std::fs::read_dir(folder).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.collect::<std::collections::BTreeSet<_>>()
    };
    let own = names(&base.path().join("ext_uploads"));
    // Twelve edits, the picture edited and what keeps the folder.
    assert_eq!(own.len(), 15, "{own:?}");
    assert!(own.contains("edit-0.png") && !own.contains("edit-3.png"));
    let year = base.path().join(names(base.path()).first().unwrap());
    let month = year.join(names(&year).first().unwrap());
    let made = names(&month);
    let expected = [
        "ext-placeholder-300x400-1-150x150.png",
        "ext-placeholder-300x400-1-225x300.png",
        "ext-placeholder-300x400-1.png",
        "ext-side-100x150.jpg",
        "ext-side-rotated.jpg",
        "ext-side.jpg",
    ];
    assert_eq!(made, expected.map(String::from).into());
}

/// An activation adding its role with WordPress capabilities, creating
/// pages and writing terms of its own taxonomy (SDK 0.8) writes PHP's rows.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_opens_a_shop_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let shop = (&[][..], None, Some("shop"));
    let activate = (b"activate".as_slice(), "activate");
    case(&writer, "activate-shop", shop, activate, Some(dir.path())).await;
}

/// An activation inserting comments of its own type, as they are and
/// through `wp_new_comment()` (SDK 0.9), writes PHP's rows, and the same
/// comment again is refused as a duplicate.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_inserts_reviews_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let reviews = (&[][..], None, Some("reviews"));
    let activate = (b"activate".as_slice(), "activate");
    case(
        &writer,
        "activate-reviews",
        reviews,
        activate,
        Some(dir.path()),
    )
    .await;
}

/// An activation writing terms whose counts the extension's callbacks make,
/// posts of a status of its own, a page out of the trash and no change to
/// the fresh site flag writes PHP's rows.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_counts_and_holds_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let activate = (b"activate".as_slice(), "activate");
    for state in ["counts", "statuses", "untrash", "fresh"] {
        let golden = format!("activate-{state}");
        let given = (&[][..], None, Some(state));
        case(&writer, &golden, given, activate, Some(dir.path())).await;
    }
}

/// The answer of `action` on `get` on a site whose plugins are in `dir`.
async fn answer(
    (writer, conn): (&Writer, &mut Connection),
    action: &'static [u8],
    get: &str,
    dir: Option<PathBuf>,
) -> Result<Answer, hyscribe_write::Error> {
    let get = fields(&format!("action={}&{get}", text(action)));
    let asked = asked("/hs-admin/plugins", &get, &[]);
    let site = Unread(
        Default::default(),
        false,
        dir.map(|dir| Runtime::new(&dir, &dir)),
        None,
    );
    acted(
        writer,
        conn,
        (handler("plugins", action).unwrap(), &site),
        &asked,
    )
    .await
}

/// What PHP dies of, or cannot go on with, writes nothing; a version mark
/// that cannot be written stops the action, its rows rolled back, and an
/// activation with permissions undecided only redirects.
#[tokio::test(flavor = "multi_thread")]
async fn refusals_write_nothing() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, folder) = plugins();
    let path = Some(dir.path().to_path_buf());
    let none = async |_: &mut Connection| Ok::<(), String>(());
    let action = async |conn: &mut Connection, ()| {
        let invalid = answer(
            (&writer, &mut *conn),
            b"activate",
            "plugin=..%2Fx.php",
            path.clone(),
        )
        .await;
        assert!(matches!(invalid, Ok(Answer::Died("Invalid plugin path."))));
        let missing = answer(
            (&writer, &mut *conn),
            b"activate",
            "plugin=missing%2Fmissing.php",
            path.clone(),
        )
        .await;
        assert!(matches!(
            missing,
            Ok(Answer::Died("Plugin file does not exist."))
        ));
        let nowhere = answer(
            (&writer, &mut *conn),
            b"activate",
            &format!("plugin={FILE}"),
            None,
        )
        .await;
        assert!(matches!(
            nowhere,
            Ok(Answer::Died("Plugin file does not exist."))
        ));
        let get = format!("plugin={FILE}&from=import");
        let imported = answer((&writer, &mut *conn), b"activate", &get, path.clone()).await;
        assert!(matches!(imported, Err(hyscribe_write::Error::Unported(_))));
        // Active already, an activation writes only `recently_activated`;
        // a deactivation needs no `active_plugins`, nor an extension.
        let mut write = writer.begin_on(conn).await.unwrap();
        update_option(&mut write, "active_plugins", &list(&[FILE]), None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let again = answer(
            (&writer, &mut *conn),
            b"activate",
            &format!("plugin={FILE}"),
            path.clone(),
        )
        .await;
        assert!(matches!(again, Ok(Answer::Redirect(_))));
        let mut write = writer.begin_on(conn).await.unwrap();
        let text = Value::String(b"x".to_vec());
        update_option(&mut write, "active_plugins", &text, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let unread = answer(
            (&writer, &mut *conn),
            b"activate",
            &format!("plugin={FILE}"),
            path.clone(),
        )
        .await;
        assert!(matches!(unread, Err(hyscribe_write::Error::Unported(_))));
        let mut write = writer.begin_on(conn).await.unwrap();
        hyscribe_write::options::delete_option(&mut write, "active_plugins")
            .await
            .unwrap();
        write.commit().await.unwrap();
        let none = answer(
            (&writer, &mut *conn),
            b"deactivate",
            &format!("plugin={FILE}"),
            None,
        )
        .await;
        assert!(matches!(none, Ok(Answer::Redirect(_))));
        // A fault record that cannot be cleared.
        std::fs::create_dir(folder.join(hyscribe_ext::faults::FILE)).unwrap();
        let get = format!("plugin={FILE}");
        let uncleared = answer((&writer, &mut *conn), b"activate", &get, path.clone()).await;
        assert!(matches!(uncleared, Err(hyscribe_write::Error::Refused(_))));
        std::fs::remove_dir(folder.join(hyscribe_ext::faults::FILE)).unwrap();
        // The version the activation above marked upgraded, made a folder.
        let upgraded = folder.join(installed::UPGRADED);
        let _ = std::fs::remove_file(&upgraded);
        std::fs::create_dir(&upgraded).unwrap();
        let unmarked = answer(
            (&writer, &mut *conn),
            b"activate",
            &format!("plugin={FILE}"),
            path.clone(),
        )
        .await;
        assert!(
            matches!(unmarked, Err(hyscribe_write::Error::Refused(UNWRITTEN))),
            "{unmarked:?}"
        );
        std::fs::remove_dir(&upgraded).unwrap();
        // Undecided permissions send the activation to the permissions screen.
        std::fs::remove_file(folder.join(decisions::FILE)).unwrap();
        let undecided = answer(
            (&writer, &mut *conn),
            b"activate",
            &format!("plugin={FILE}"),
            path.clone(),
        )
        .await;
        let to = format!(
            "{SITE}/hs-admin/plugin-permissions?plugin=hyscribe-test%2Fhyscribe-test.php&activate=1"
        );
        assert!(
            matches!(&undecided, Ok(Answer::Redirect(sent)) if *sent == to),
            "{undecided:?}"
        );
        // So do decisions that do not read, and they stay as they are. No
        // permission is required, so the plugin would run with all refused.
        assert!(!MANIFEST.contains("requires"));
        let damaged = "hyscribe-grants 1\npackage hyscribe-test 0.1.0\n";
        std::fs::write(folder.join(decisions::FILE), damaged).unwrap();
        let unread = answer(
            (&writer, &mut *conn),
            b"activate",
            &format!("plugin={FILE}"),
            path.clone(),
        )
        .await;
        assert!(
            matches!(&unread, Ok(Answer::Redirect(sent)) if *sent == to),
            "{unread:?}"
        );
        let kept = std::fs::read_to_string(folder.join(decisions::FILE)).unwrap();
        assert_eq!(kept, damaged);
        Ok(())
    };
    // Nothing is written: the golden of one that writes tells no rows apart.
    let checked = check_writes(
        &fixture_database(),
        "admin-plugins-deactivate-inactive",
        none,
        action,
    )
    .await;
    assert!(checked.unwrap_err().contains("recently_activated"));
}

/// `deactivate_plugins()` looks a plugin up by `plugin_basename( trim() )`,
/// so a request with spaces around the name deactivates it, and
/// `plugins.php` keeps the name as the request wrote it in
/// `recently_activated`, a whole number as an integer key.
#[tokio::test(flavor = "multi_thread")]
async fn a_deactivation_finds_the_plugin_by_its_basename() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, _folder) = plugins();
    let _ = check_writes(
        &fixture_database(),
        "admin-plugins-deactivate",
        async |_: &mut Connection| Ok::<(), String>(()),
        async |conn: &mut Connection, ()| {
            let option = async |conn: &mut Connection, name: &str| -> String {
                let read = "SELECT option_value FROM wp_options WHERE option_name = ?";
                sqlx::query_scalar(read)
                    .bind(name)
                    .fetch_one(conn)
                    .await
                    .unwrap()
            };
            let other = "wordfence/wordfence.php";
            let mut write = writer.begin_on(conn).await.unwrap();
            update_option(&mut write, "active_plugins", &list(&[FILE, other]), None)
                .await
                .unwrap();
            write.commit().await.unwrap();
            let get = format!("plugin=%20/{FILE}%20");
            let done = answer(
                (&writer, &mut *conn),
                b"deactivate",
                &get,
                Some(dir.path().into()),
            );
            assert!(matches!(done.await, Ok(Answer::Redirect(_))));
            let active = option(conn, "active_plugins").await;
            assert_eq!(
                active,
                format!("a:1:{{i:1;s:{}:\"{other}\";}}", other.len())
            );
            let recent = option(conn, "recently_activated").await;
            assert!(recent.contains(&format!("\" /{FILE} \"")), "{recent}");
            let done = answer((&writer, &mut *conn), b"deactivate", "plugin=5", None);
            assert!(matches!(done.await, Ok(Answer::Redirect(_))));
            let recent = option(conn, "recently_activated").await;
            assert!(recent.starts_with("a:3:{i:5;i:"), "{recent}");
            Ok(())
        },
    )
    .await;
}

/// A view keeps the plugins of the last week, as PHP's does; every
/// statement of it can fail, and nothing is kept then.
#[tokio::test(flavor = "multi_thread")]
async fn a_view_keeps_the_last_week() {
    let _turn = turn().await;
    let writer = writer().await;
    let stale = Value::Array(vec![
        (Key::String(FILE.into()), Value::Int(4_102_444_800)),
        (
            Key::String(b"old/old.php".to_vec()),
            Value::Int(1_000_000_000),
        ),
        (
            Key::String(b"x/x.php".to_vec()),
            Value::String(b"soon".to_vec()),
        ),
    ]);
    for (golden, stored) in [("view", None), ("view-recent", Some(stale))] {
        let setup = async |conn: &mut Connection| {
            if let Some(stored) = &stored {
                let mut write = writer.begin_on(conn).await.unwrap();
                let off = Some(Autoload::Off);
                update_option(&mut write, "recently_activated", stored, off)
                    .await
                    .unwrap();
                write.commit().await.unwrap();
            }
            Ok::<(), String>(())
        };
        let action = async |conn: &mut Connection, ()| {
            let kept = super::super::tests::settled(async |budget| {
                let mut write = writer.begin_on(conn).await?;
                write.fail_after(budget);
                keep_recent(&mut write, 2_000_000_000).await?;
                write.commit().await.map_err(hyscribe_write::Error::from)
            });
            kept.await.map_err(|err| format!("{err:?}"))
        };
        let golden = format!("admin-plugins-{golden}");
        check_writes(&fixture_database(), &golden, setup, action)
            .await
            .unwrap();
    }
    // A value the screen does not read is left as it is.
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let text = Value::String(b"x".to_vec());
        update_option(&mut write, "recently_activated", &text, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        Ok::<(), String>(())
    };
    let action = async |conn: &mut Connection, ()| {
        let mut write = writer.begin_on(conn).await.unwrap();
        keep_recent(&mut write, 0).await.unwrap();
        write.commit().await.map_err(|err| err.to_string())
    };
    let none = check_writes(&fixture_database(), "admin-plugins-view", setup, action).await;
    assert!(none.unwrap_err().contains("recently_activated"));
}

/// A view deactivates the active plugins of an invalid path, as PHP's
/// `validate_active_plugins()` does, silently, keeping the others' keys,
/// those no extension stands in for, whose files PHP has, and every entry
/// stored apart from its `plugin_basename()`; each statement of it can
/// fail, and nothing is kept then.
#[tokio::test(flavor = "multi_thread")]
async fn a_view_keeps_the_plugins_php_has() {
    let _turn = turn().await;
    let writer = writer().await;
    let unported = [
        "gone/gone.php",
        "../x.php",
        " spaced/s.php",
        "back\\slash.php",
        "c:/y.php",
        "/lead/l.php",
        "a//b.php",
        "trail/",
        "gone/gone.php",
    ];
    let cases = [("unported", &unported[..]), ("valid", &[FILE][..])];
    for (golden, active) in cases {
        let setup = async |conn: &mut Connection| {
            let mut write = writer.begin_on(conn).await.unwrap();
            update_option(&mut write, "active_plugins", &list(active), None)
                .await
                .unwrap();
            write.commit().await.unwrap();
            Ok::<(), String>(())
        };
        let action = async |conn: &mut Connection, ()| {
            let kept = super::super::tests::settled(async |budget| {
                let mut write = writer.begin_on(conn).await?;
                write.fail_after(budget);
                keep_recent(&mut write, 2_000_000_000).await?;
                validate_active(&mut write).await?;
                write.commit().await.map_err(hyscribe_write::Error::from)
            });
            kept.await.map_err(|err| format!("{err:?}"))
        };
        let golden = format!("admin-plugins-view-{golden}");
        check_writes(&fixture_database(), &golden, setup, action)
            .await
            .unwrap();
    }
    // What the screen does not read as a list of file names is left as it is.
    for stored in [
        Value::String(b"x".to_vec()),
        Value::Array(vec![(Key::Int(0), Value::Int(1))]),
        Value::Array(vec![(Key::Int(0), Value::String(Vec::new()))]),
    ] {
        let mut write = writer.begin().await.unwrap();
        update_option(&mut write, "active_plugins", &stored, None)
            .await
            .unwrap();
        validate_active(&mut write).await.unwrap();
        assert_eq!(
            get_option(&mut write, "active_plugins").await.unwrap(),
            stored
        );
    }
}

/// An entry is looked up as `plugin_basename()` writes it, so one of an
/// invalid path stored with a slash at its end is not found.
#[test]
fn an_entry_is_looked_up_without_its_slashes() {
    for (stored, name) in [
        ("../x.php", "../x.php"),
        ("../trail//", "../trail"),
        (" /c:\\y.php/ ", "c:/y.php"),
        ("c:/y.php", "C:/y.php"),
        ("//", ""),
    ] {
        assert_eq!(basename(stored.as_bytes()), name.as_bytes(), "{stored}");
    }
}

/// `reference/plugins/golden.sh`'s answers to the actions: a case, its
/// status, its `Location`, its body in hexadecimal and the options after.
const ACTIONS: &str = include_str!("../../../../tests/golden/plugin-actions.tsv");

/// `reference/plugins/golden.sh`'s views of the screen.
const SCREENS: &str = include_str!("../../../../../hyscribe-admin/tests/golden/plugins.tsv");

/// The recorded page of the view `variant` with `query`, as hs-admin
/// prints it, its plugins folder named as HyScribe names it.
fn screen(variant: &str, query: &str) -> String {
    let start = format!("{variant}\t{query}\t");
    let row = SCREENS.lines().find(|line| line.starts_with(&start));
    let page = row.unwrap().rsplit('\t').next().unwrap();
    let page = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
    hyscribe_testkit::hs_admin_page(&page)
        .replace("/var/www/html/wp-content/plugins", "hyscribe/plugins/")
}

/// `page` with its nonces and HyScribe's own part of its rows taken out.
fn compared(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some((before, after)) = rest.split_once("<div class=\"hyscribe-grants ") {
        out.push_str(before);
        rest = after.split_once("</div>").map_or("", |(_, tail)| tail);
    }
    // Times, like nonces, are ten digits.
    crate::admin::saves::posts::tests::unnonced(&(out + rest)).replace("%time%", "%nonce%")
}

/// Fails with where `ours` first differs from `php`.
fn same(php: &str, ours: &str, what: &str) {
    let at = php.bytes().zip(ours.bytes()).position(|(a, b)| a != b);
    let at = at.unwrap_or(php.len().min(ours.len()));
    let near = |text: &str| {
        text.get(at.saturating_sub(80)..)
            .unwrap_or_default()
            .chars()
            .take(240)
            .collect::<String>()
    };
    assert!(
        php == ours,
        "{what}\n  php:  {:?}\n  ours: {:?}",
        near(php),
        near(ours)
    );
}

/// The recorded answer of `case`: its fields after its name.
fn action_row(case: &str) -> Vec<&'static str> {
    let start = format!("{case}\t");
    let row = ACTIONS.lines().find(|line| line.starts_with(&start));
    row.unwrap().split('\t').skip(1).collect()
}

/// hs-admin on `database` with the test extension installed, logged in as
/// user 1, with `writer` if any.
async fn served(
    database: &str,
    writer: Option<Writer>,
    dir: &Path,
) -> (std::sync::Arc<crate::Site>, String, tempfile::TempDir) {
    served_with(database, writer, dir, MANIFEST).await
}

/// The test extension installed in a folder of its own, all it asks for
/// approved.
pub(crate) fn approved() -> tempfile::TempDir {
    let (plugins, folder) = plugins();
    std::fs::write(folder.join("hyscribe.ext.toml"), MANIFEST).unwrap();
    let found = hyscribe_ext::installed::list(plugins.path()).remove(0);
    crate::extensions::tests::approve_every(&found);
    plugins
}

/// [`served`] with the test extension's manifest replaced by `manifest`.
async fn served_with(
    database: &str,
    writer: Option<Writer>,
    dir: &Path,
    manifest: &str,
) -> (std::sync::Arc<crate::Site>, String, tempfile::TempDir) {
    served_full(database, writer, dir, (manifest, false)).await
}

/// [`served_with`], with the `block.json` of the `blocks` state's block
/// types in the extension's folder when `blocks`.
async fn served_full(
    database: &str,
    writer: Option<Writer>,
    dir: &Path,
    (manifest, blocks): (&str, bool),
) -> (std::sync::Arc<crate::Site>, String, tempfile::TempDir) {
    let (plugins, folder) = plugins();
    std::fs::write(folder.join("hyscribe.ext.toml"), manifest).unwrap();
    if blocks {
        let types = [
            (
                "ctx",
                include_str!(
                    "../../../../../../reference/plugins/hyscribe-test/blocks/ctx/block.json"
                ),
            ),
            (
                "hooked",
                include_str!(
                    "../../../../../../reference/plugins/hyscribe-test/blocks/hooked/block.json"
                ),
            ),
            (
                "single",
                include_str!(
                    "../../../../../../reference/plugins/hyscribe-test/blocks/single/block.json"
                ),
            ),
            (
                "live",
                include_str!(
                    "../../../../../../reference/plugins/hyscribe-test/blocks/live/block.json"
                ),
            ),
            (
                "each",
                include_str!(
                    "../../../../../../reference/plugins/hyscribe-test/blocks/each/block.json"
                ),
            ),
            (
                "loop",
                include_str!(
                    "../../../../../../reference/plugins/hyscribe-test/blocks/loop/block.json"
                ),
            ),
        ];
        for (name, json) in types {
            let at = folder.join("blocks").join(name);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("block.json"), json).unwrap();
        }
    }
    // What this manifest asks for, its limits included, approved.
    let found = hyscribe_ext::installed::list(plugins.path()).remove(0);
    crate::extensions::tests::approve_every(&found);
    let (site, cookies) = crate::admin::tests::logged_in(database, dir).await;
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    // The oracle's `upload_max_filesize`, for the forms posted.
    let limits = hyscribe_config::ImageLimits::default();
    let site = site
        .with_extensions(plugins.path(), plugins.path())
        // As PHP serves them, for the page context of an author archive.
        .with_author_archives(true)
        .with_writer(writer)
        .with_uploads(crate::Uploads::new(dir.join("uploads"), 2 << 20, limits));
    (std::sync::Arc::new(site), cookies, plugins)
}

/// `uri` asked as served with extensions, `form` posted when given.
async fn asked_live(
    site: &std::sync::Arc<crate::Site>,
    uri: &str,
    cookies: &str,
    form: Option<String>,
) -> axum::response::Response {
    let kind = "application/x-www-form-urlencoded";
    let request = axum::http::Request::builder()
        .method(if form.is_some() { "POST" } else { "GET" })
        .uri(uri)
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .header(axum::http::header::COOKIE, cookies)
        .header(axum::http::header::CONTENT_TYPE, kind)
        .body(axum::body::Body::from(form.unwrap_or_default()))
        .unwrap();
    let served = tower::ServiceExt::oneshot(crate::live(site.clone()), request);
    served.await.unwrap()
}

/// The screen lists the installed extension as PHP lists the plugin it
/// stands in for, but for what it asks for, shown before activation.
#[tokio::test(flavor = "multi_thread")]
async fn the_screen_lists_installed_extensions() {
    use crate::admin::tests::{page_of, send};
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) = served("wordpress", None, dir.path()).await;
    for query in ["", "?plugin_status=search"] {
        let uri = format!("/hs-admin/plugins{query}");
        let response = send(&site, "GET", &uri, &cookies, None).await;
        assert_eq!(response.status(), 200);
        let page = page_of(response).await;
        assert_eq!(page.contains("hyscribe-grants"), query.is_empty());
        let php = screen("x13inactive", query);
        same(&compared(&php), &compared(&page), query);
    }
    // Its faults in visitors' requests are told.
    let folder = hyscribe_ext::installed::list(plugins.path())
        .remove(0)
        .folder;
    let faults = folder.join(hyscribe_ext::faults::VISITORS);
    std::fs::write(faults, "visitors 3 1795161600 memory ext_hook\n").unwrap();
    let response = send(&site, "GET", "/hs-admin/plugins", &cookies, None).await;
    let page = page_of(response).await;
    let told = "in 3 requests from people who may not manage plugins";
    assert!(page.contains(told), "{page}");
    let last = "The last was at 2026-11-20 08:00 UTC: memory in <code>ext_hook</code>.";
    assert!(page.contains(last), "{page}");
    let response = send(&site, "GET", "/hs-admin/plugins?s=x", &cookies, None).await;
    assert_eq!(response.status(), 501);
}

/// The refusals and the deaths of `reference/plugins/actions.list`, as PHP
/// answers them, writing nothing.
#[tokio::test(flavor = "multi_thread")]
async fn refused_actions_answer_as_php() {
    use crate::admin::tests::{page_of, send, session_nonce, unwritable};
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) = served("wordpress", None, dir.path()).await;
    let site = unwritable(site, "wp_").await;
    let test = "hyscribe-test%2Fhyscribe-test.php";
    let cases = [
        (
            "activate-bad-nonce",
            format!("action=activate&plugin={test}"),
            None,
        ),
        (
            "activate-missing",
            "action=activate&plugin=missing%2Fmissing.php".to_string(),
            Some("activate-plugin_missing/missing.php"),
        ),
        (
            "activate-invalid",
            "action=activate&plugin=..%2Fx.php".to_string(),
            Some("activate-plugin_../x.php"),
        ),
        (
            "deactivate-bad-nonce",
            format!("action=deactivate&plugin={test}"),
            None,
        ),
        (
            "delete",
            format!("action=delete-selected&checked%5B0%5D={test}"),
            Some("bulk-plugins"),
        ),
    ];
    for (case, query, action) in cases {
        let nonce = match action {
            Some(action) => session_nonce(&site, &cookies, action).await,
            None => "0123456789".into(),
        };
        let uri =
            format!("/hs-admin/plugins?{query}&plugin_status=all&paged=1&s=&_wpnonce={nonce}");
        let response = send(&site, "GET", &uri, &cookies, None).await;
        let [status, _, body, ..] = action_row(case)[..] else {
            panic!("{case}");
        };
        assert_eq!(response.status().as_str(), status, "{case}");
        let php = String::from_utf8(hyscribe_testkit::unhex(body)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        same(&php, &page_of(response).await, case);
    }
    drop(plugins);
}

/// Activating and deactivating through hs-admin answer PHP's redirects, the
/// screen after an activation is PHP's whole, and `active_plugins` holds
/// the plugin the extension stands in for, as PHP reads it.
#[tokio::test(flavor = "multi_thread")]
async fn activation_and_deactivation_answer_as_php() {
    use crate::admin::tests::{SAVES, location, page_of, send, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    for action in ["activate", "deactivate"] {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        );
        let response = send(&site, "GET", &uri, &cookies, None).await;
        let [status, php_location, _, active, _] = action_row(action)[..] else {
            panic!("{action}");
        };
        assert_eq!(response.status().as_str(), status, "{action}");
        let to = location(&response).to_string();
        let php_location = php_location.replace("/wp-admin/plugins.php", "/hs-admin/plugins");
        assert_eq!(to, php_location);
        let reloaded = std::sync::Arc::new(site.reloaded().await.unwrap());
        let stored = reloaded.options.get("active_plugins").cloned();
        assert_eq!(format!("{} on", text(&stored.unwrap_or_default())), active);
        if action == "activate" {
            // Through the router, which runs the active extension: its pages
            // are in the menu.
            let response = live(&reloaded, to.trim_start_matches(SITE), &cookies).await;
            let page = page_of(response).await;
            let php = screen("x13active", "?activate=true&plugin_status=all&paged=1&s=");
            assert!(!page.contains("hyscribe-grants notice"));
            same(&compared(&php), &compared(&page), "activated");
        }
    }
}

/// An active plugin no installed extension stands in for is named by every
/// view of the screen as one HyScribe does not run, and stays active; one of
/// an invalid path is deactivated by this screen's view and no other's.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_without_an_extension_stays_active() {
    use crate::admin::tests::{page_of, send};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    let active = list(&["gone/gone.php", "../x.php", FILE]);
    update_option(&mut write, "active_plugins", &active, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), Some(writer), dir.path()).await;
    let notice = "HyScribe does not run these active plugins, as no installed extension stands in for them. They stay active for WordPress: <code>gone/gone.php</code></p>";
    let option = async || {
        let stored = site.db.option("active_plugins").await.unwrap();
        String::from_utf8(stored.unwrap()).unwrap()
    };
    // Another screen whose view writes leaves the list alone.
    let before = option().await;
    let other = send(&site, "GET", "/hs-admin/options-permalink", &cookies, None).await;
    assert_eq!(other.status(), 200);
    assert_eq!(option().await, before);
    let kept = before
        .replace("a:3:", "a:2:")
        .replace("i:1;s:8:\"../x.php\";", "");
    assert_ne!(kept, before);
    for _ in 0..2 {
        let response = send(&site, "GET", "/hs-admin/plugins", &cookies, None).await;
        assert_eq!(response.status(), 200);
        let page = page_of(response).await;
        assert!(page.contains(notice));
        assert_eq!(option().await, kept);
    }
}

/// An activation the extension refuses with its reason answers as PHP's
/// plugin calling `wp_die( esc_html( $reason ) )` in its activation hook:
/// the error page with the reason escaped, after `activate_plugin()`'s
/// redirect was sent, and the plugin stays inactive.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_activation_shows_its_reason() {
    use crate::admin::tests::{SAVES, location, page_of, send, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    let refuse = Value::String(b"refuse".to_vec());
    update_option(&mut write, "ext_hooks", &refuse, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), Some(writer), dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    let response = send(&site, "GET", &uri, &cookies, None).await;
    let [status, php_location, body, active, _] = action_row("activate-refuses")[..] else {
        panic!("activate-refuses");
    };
    assert_eq!(response.status().as_str(), status);
    let php_location = php_location.replace("/wp-admin/plugins.php", "/hs-admin/plugins");
    assert_eq!(unnonced(location(&response)), unnonced(&php_location));
    let php = String::from_utf8(hyscribe_testkit::unhex(body)).unwrap();
    same(
        &hyscribe_testkit::hs_admin_page(&php),
        &page_of(response).await,
        "refused",
    );
    let reloaded = site.reloaded().await.unwrap();
    let stored = reloaded.options.get("active_plugins").cloned();
    assert_eq!(format!("{} on", text(&stored.unwrap_or_default())), active);
    assert!(
        plugins
            .path()
            .join("hyscribe-test")
            .join(decisions::FILE)
            .is_file()
    );
}

/// An activation through the screen places the files its extension asks
/// for in the site's uploads folder, as the site's own uploads settings
/// give it.
#[tokio::test(flavor = "multi_thread")]
async fn a_screen_activation_places_uploads() {
    use crate::admin::tests::{SAVES, location, send, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    let hooks = Value::String(b"uploads".to_vec());
    update_option(&mut write, "ext_hooks", &hooks, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), Some(writer), dir.path()).await;
    let public = plugins.path().join("hyscribe-test/public/assets");
    std::fs::create_dir_all(&public).unwrap();
    let picture = include_bytes!("../../../../../hyscribe-image/tests/corpus/large.png");
    std::fs::write(public.join("placeholder.png"), picture).unwrap();
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    let response = send(&site, "GET", &uri, &cookies, None).await;
    assert_eq!(response.status(), 302);
    assert!(location(&response).contains("activate=true"));
    let placed = dir.path().join("uploads/ext-placeholder.png");
    assert_eq!(std::fs::read(placed).unwrap(), picture);
}

/// An activation through the screen that changes the acting user's sign in
/// name ends their session: the next screen asks them to log in.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_sign_in_name_signs_the_user_out() {
    use crate::admin::tests::{SAVES, location, send, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    let hooks = Value::String(b"user-writes".to_vec());
    update_option(&mut write, "ext_hooks", &hooks, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), Some(writer), dir.path()).await;
    let sessions = site.sessions.clone().unwrap();
    assert_eq!(sessions.count(1, crate::now()), 1);
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    let response = send(&site, "GET", &uri, &cookies, None).await;
    assert!(location(&response).contains("activate=true"));
    assert_eq!(sessions.count(1, crate::now()), 0);
    let response = send(&site, "GET", "/hs-admin/plugins", &cookies, None).await;
    assert!(location(&response).contains("/hs-login?"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_activation_cannot_rename_the_user_someone_switched_to() {
    use crate::admin::tests::{SAVES, page_of, send, session_nonce};

    let _saves = SAVES.lock().await;
    let (site, cookies, _dir) = crate::login::switching::tests::switched_admin().await;
    let mut write = site.writer.as_ref().unwrap().begin().await.unwrap();
    let hooks = Value::String(b"user-writes".to_vec());
    update_option(&mut write, "ext_hooks", &hooks, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let plugins = approved();
    let site = Arc::new(site.with_extensions(plugins.path(), plugins.path()));
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!("/hs-admin/plugins?action=activate&plugin={FILE}&_wpnonce={nonce}");
    let response = send(&site, "GET", &uri, &cookies, None).await;
    let page = page_of(response).await;
    let reason = "a switched person switches back first";
    assert!(page.contains(reason), "{page}");
    assert_eq!(site.sessions.as_ref().unwrap().count(1, crate::now()), 1);
    assert_eq!(site.db.user(1).await.unwrap().unwrap().login, b"admin");
}

/// An activation whose export fails writes nothing of its own (PHP's
/// writes nothing, as the write oracle says of it), and answers PHP's
/// redirect to the screen's error.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_activation_writes_nothing() {
    let _turn = turn().await;
    let writer = writer().await;
    let (dir, folder) = plugins();
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let trap = Value::String(b"trap".to_vec());
        update_option(&mut write, "ext_hooks", &trap, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        Ok::<(), String>(())
    };
    let action = async |conn: &mut Connection, ()| {
        let get = format!("plugin={FILE}");
        let path = Some(dir.path().to_path_buf());
        let failed = answer((&writer, &mut *conn), b"activate", &get, path).await;
        let to = format!(
            "{SITE}/hs-admin/plugins?error=true&plugin=hyscribe-test%2Fhyscribe-test.php&_error_nonce=nonce-plugin-activation-error_{FILE}&reason="
        );
        // The reason is in the redirect, with a nonce for exactly it.
        let reasoned = |at: &str| -> Option<String> {
            let rest = at.strip_prefix(&to)?;
            let (reason, nonce) = rest.split_once("&_reason_nonce=")?;
            let reason = String::from_utf8(hyscribe_phpser::urldecode(reason.as_bytes())).ok()?;
            let action = hyscribe_admin::plugins::reason_action(FILE, &reason);
            (nonce == format!("nonce-{action}")).then_some(reason)
        };
        assert!(
            matches!(failed, Ok(Answer::Redirect(ref at)) if reasoned(at).is_some_and(|why| why.starts_with("it "))),
            "{failed:?}"
        );
        let newer = hyscribe_testkit::hyx::importing("0.11.0", "unknown");
        std::fs::write(folder.join("extension.wasm"), newer).unwrap();
        let path = Some(dir.path().to_path_buf());
        let newer = answer((&writer, &mut *conn), b"activate", &get, path).await;
        let why = "it was not loaded: built for SDK 0.11.0, this HyScribe supports up to SDK 0.10";
        assert!(
            matches!(&newer, Ok(Answer::Redirect(at)) if reasoned(at).as_deref() == Some(why)),
            "{newer:?}"
        );
        // Its component refused: the same answer, nothing run.
        std::fs::write(folder.join("extension.wasm"), b"not wasm").unwrap();
        let get = format!("plugin={FILE}");
        let path = Some(dir.path().to_path_buf());
        let refused = answer((&writer, &mut *conn), b"activate", &get, path).await;
        assert!(
            matches!(refused, Ok(Answer::Redirect(ref at)) if reasoned(at).is_some_and(|why| why.starts_with("it was not loaded: "))),
            "{refused:?}"
        );
        Ok(())
    };
    let checked = check_writes(
        &fixture_database(),
        "admin-plugins-deactivate-inactive",
        setup,
        action,
    )
    .await;
    let differences = checked.unwrap_err();
    assert!(differences.contains("recently_activated"), "{differences}");
    assert!(!differences.contains("ext_active"), "{differences}");
    assert!(!differences.contains("active_plugins"), "{differences}");
    assert!(folder.join(decisions::FILE).is_file());
}

/// A request through the router that reloads the site, as `serve` serves it.
async fn live(
    site: &std::sync::Arc<crate::Site>,
    uri: &str,
    cookies: &str,
) -> axum::response::Response {
    let request = axum::http::Request::builder()
        .uri(uri)
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .header(axum::http::header::COOKIE, cookies)
        .body(axum::body::Body::empty())
        .unwrap();
    tower::ServiceExt::oneshot(crate::live(site.clone()), request)
        .await
        .unwrap()
}

/// The body tag of `page`.
fn body_tag(page: &str) -> String {
    let start = page.find("<body class=\"").unwrap();
    let tag = page.get(start..).unwrap();
    tag.get(..=tag.find('>').unwrap()).unwrap().to_string()
}

/// `reference/plugins/golden.sh`'s body tag of the front end `path` in
/// `variant`: the page hooks on (`x13hooks`), set to trap (`x13fail`),
/// which is the page they do not change, or the page context (`x16context`).
fn php_body(variant: &str, path: &str) -> String {
    let golden = include_str!("../../../../tests/golden/extension-pages.tsv");
    let start = format!("{variant}\t{path}\t");
    let row = golden
        .lines()
        .find(|line| line.starts_with(&start))
        .unwrap();
    String::from_utf8(hyscribe_testkit::unhex(row.split('\t').nth(2).unwrap())).unwrap()
}

/// The marks the extension's `the_content` callbacks leave in `page`, in order.
fn content_marks(page: &str) -> String {
    let mut marks = String::new();
    let mut rest = page;
    while let Some(mark) = rest.find("<!-- ext").and_then(|at| rest.get(at..)) {
        let (mark, after) = mark.split_at(mark.find("-->").unwrap() + 3);
        marks.push_str(mark);
        rest = after;
    }
    marks
}

/// `reference/plugins/golden.sh`'s forms posted to the front end with the
/// page hooks on: the path, PHP's body tag, the content type and the body.
fn posts() -> Vec<[String; 4]> {
    let golden = include_str!("../../../../tests/golden/extension-pages.tsv");
    let rows = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    let unhex = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
    let posted = rows.filter_map(|row| match row[..] {
        [_, path, tag, kind, body] => Some([path.into(), unhex(tag), unhex(kind), unhex(body)]),
        _ => None,
    });
    posted.collect()
}

/// The head of `page`, or a feed's first title.
#[allow(clippy::string_slice)]
fn head_of(page: &str) -> String {
    let (start, end) = match page.find("<head>") {
        Some(start) => (start, page.find("</head>").unwrap() + 7),
        None => {
            let start = page.find("<title>").unwrap();
            (start, start + page[start..].find("</title>").unwrap() + 8)
        }
    };
    page[start..end].to_string()
}

/// The script tags of `page` and its `</head>`, in order, a line each.
fn script_tags(page: &str) -> String {
    let mut found = Vec::new();
    let mut rest = page;
    loop {
        let script = rest.find("<script").filter(|at| {
            let after = rest.as_bytes().get(at + 7).copied().unwrap_or_default();
            !after.is_ascii_alphanumeric() && after != b'_'
        });
        let head = rest.find("</head>");
        let (at, end) = match (script, head) {
            (Some(at), head) if head.is_none_or(|head| at < head) => {
                let close = rest.get(at..).unwrap().find("</script>").unwrap();
                (at, at + close + "</script>".len())
            }
            (_, Some(head)) => (head, head + "</head>".len()),
            _ => break,
        };
        found.push(rest.get(at..end).unwrap());
        rest = rest.get(end..).unwrap();
    }
    found.join("\n")
}

/// The style element of the extension's style with no source, as
/// `golden.sh` keeps it: none for a link to it.
fn inline_style(page: &str) -> String {
    let link = page.contains("id='ext-inline-css'");
    let from = page.find("<style id=\"ext-inline-inline-css\">");
    let style = from.and_then(|from| {
        let close = page.get(from..)?.find("</style>")?;
        page.get(from..from + close + "</style>".len())
    });
    assert!(!link, "a style with no source has no link");
    style.unwrap_or_default().to_string()
}

/// `reference/plugins/golden.sh`'s front end heads in `variant`, by path,
/// as HyScribe names itself.
fn php_heads(variant: &str) -> Vec<(String, String)> {
    let golden = include_str!("../../../../tests/golden/extension-head.tsv");
    let rows = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    rows.filter(|row| row[0] == variant)
        .map(|row| {
            let head = String::from_utf8(hyscribe_testkit::unhex(row[2])).unwrap();
            (row[1].to_string(), crate::tests::as_hyscribe(head))
        })
        .collect()
}

/// What `reference/plugins/golden.sh` kept of the content the extension's
/// `the_content` filters changed: from the first `<!--ext9-->` to the last
/// `<!-- ext -->`, and the same cut of `page`.
fn content_cut(page: &str) -> String {
    let start = page.find("<!--ext9-->").unwrap_or(0);
    let end = page
        .rfind("<!-- ext -->")
        .map_or(0, |end| end + "<!-- ext -->".len());
    page.get(start..end).unwrap_or_default().to_string()
}

/// What `reference/plugins/values-golden.sh` deletes of `values.sql`.
const VALUES_GONE: &str = "DELETE FROM wp_posts WHERE ID BETWEEN 7301 AND 7307; \
    DELETE FROM wp_postmeta WHERE meta_id BETWEEN 7301 AND 7335; \
    DELETE FROM wp_terms WHERE term_id = 7301; DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id = 7301; \
    DELETE FROM wp_term_relationships WHERE object_id BETWEEN 7301 AND 7306; \
    DELETE FROM wp_comments WHERE comment_ID BETWEEN 7301 AND 7303; \
    UPDATE wp_term_taxonomy SET count = count - 1 WHERE term_taxonomy_id = 1";

/// What `reference/plugins/trace-golden.sh` deletes of `trace.sql`.
const TRACE_GONE: &str = "DELETE FROM wp_posts WHERE ID BETWEEN 7311 AND 7315; \
    DELETE FROM wp_postmeta WHERE meta_id BETWEEN 7351 AND 7352; \
    DELETE FROM wp_comments WHERE comment_ID BETWEEN 7311 AND 7312; \
    DELETE FROM wp_users WHERE ID = 7311; DELETE FROM wp_usermeta WHERE umeta_id = 7351";

/// What `reference/plugins/trace-golden.sh` keeps of a page: the plugin's
/// `<!--ext-...-->` comments, the time elements, the links that have an
/// `#ext:` fragment, the emoji settings' script, the resource hints' links of
/// the head and the `/*ext...*/` comments of its styles, in order.
#[allow(clippy::string_slice)]
fn trace_marks(page: &str) -> String {
    let starts = [
        ("<!--ext-", "-->", ""),
        ("<time ", "</time>", ""),
        ("<a ", ">", "#ext:"),
        ("<script ", "</script>", "wp-emoji-settings"),
        (
            "<link rel=",
            ">",
            "'dns-prefetch'|'preconnect'|'prefetch'|'prerender'",
        ),
        ("/*ext", "*/", ""),
    ];
    let mut found = Vec::new();
    let mut at = 0;
    loop {
        let rest = &page[at..];
        let next = starts
            .iter()
            .filter_map(|&(start, end, id)| Some((rest.find(start)?, end, id)))
            .min_by_key(|found| found.0);
        let Some((start, end, id)) = next else {
            break;
        };
        let tag = &rest[start..];
        let len = tag.find(end).map_or(tag.len(), |len| len + end.len());
        let opening = &tag[..tag.find('>').unwrap_or(tag.len())];
        if id.split('|').any(|id| opening.contains(id)) {
            found.push(&tag[..len]);
            at += start + len;
        } else {
            at += start + 1;
        }
    }
    found.join("\n")
}

/// `reference/plugins/trace-golden.sh`'s marks of each page of a `kind`, by path.
fn php_trace(kind: &str) -> Vec<(String, String)> {
    let golden = include_str!("../../../../tests/golden/extension-trace.tsv");
    let prefix = format!("{kind}\t");
    let rows = golden
        .lines()
        .filter_map(|line| line.strip_prefix(prefix.as_str()));
    rows.map(|row| {
        let (path, hex) = row.split_once('\t').unwrap();
        (
            path.to_string(),
            String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap(),
        )
    })
    .collect()
}

/// Runs `sql` on the database `config` names.
async fn raw_sql(config: &hyscribe_config::Database, sql: &str) {
    let ran = hyscribe_testkit::writes::run_sql(config, sql.to_string());
    ran.await.unwrap();
}

/// What `reference/plugins/values-golden.sh` keeps of a page: the plugin's
/// `<!--ext-...-->` comments, the images and the password forms, in order.
#[allow(clippy::string_slice)]
fn marks(page: &str) -> String {
    let mut found = Vec::new();
    let mut at = 0;
    loop {
        let rest = &page[at..];
        let starts = [("<!--ext-", "-->"), ("<img ", ">"), ("<form ", "</form>")];
        let next = starts
            .iter()
            .filter_map(|(start, end)| Some((rest.find(start)?, *end)))
            .min();
        let Some((start, end)) = next else {
            break;
        };
        let tag = &rest[start..];
        let len = tag.find(end).map_or(tag.len(), |len| len + end.len());
        let opening = &tag[..tag.find('>').unwrap_or(tag.len())];
        if !tag.starts_with("<form ") || opening.contains("post-password-form") {
            found.push(&tag[..len]);
            at += start + len;
        } else {
            at += start + 1;
        }
    }
    found.join("\n")
}

/// What `reference/plugins/values-golden.sh` adds of `template.sql`.
const TEMPLATE_GONE: &str = "DELETE FROM wp_posts WHERE ID BETWEEN 7311 AND 7313";

/// What `reference/plugins/values-golden.sh` keeps of a page in its template
/// state: the plugin's comments, the excerpts, the more links and the query
/// title, in order.
#[allow(clippy::string_slice)]
fn template_marks(page: &str) -> String {
    let mut found = Vec::new();
    let mut rest = page;
    loop {
        let starts = [
            ("<!--ext-", "", "-->"),
            ("<p class=\"wp-block-post-excerpt__excerpt\">", "", "</p>"),
            ("<a ", "class=\"more-link\"", "</a>"),
            ("<h1", "wp-block-query-title", "</h1>"),
        ];
        let next = starts
            .iter()
            .filter_map(|&(start, within, end)| Some((rest.find(start)?, start, within, end)))
            .min();
        let Some((at, start, within, end)) = next else {
            break;
        };
        let tag = &rest[at..];
        let opening = &tag[..tag.find('>').unwrap_or(tag.len())];
        if !opening.contains(within) {
            rest = &tag[start.len()..];
            continue;
        }
        let len = tag.find(end).map_or(tag.len(), |len| len + end.len());
        found.push(&tag[..len]);
        rest = &tag[len..];
    }
    found.join("\n")
}

/// The rows of `reference/plugins/values-golden.sh`'s golden of a `kind`:
/// the path and what PHP kept of it.
fn php_rows(kind: &str) -> Vec<(String, String)> {
    let golden = include_str!("../../../../tests/golden/extension-values.tsv");
    let rows = golden
        .lines()
        .filter_map(|line| line.strip_prefix(kind)?.strip_prefix('\t'));
    rows.map(|row| {
        let (path, hex) = row.split_once('\t').unwrap();
        (
            path.to_string(),
            String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap(),
        )
    })
    .collect()
}

/// The test extension installed and activated changes the front end and
/// hs-admin as its hooks say, as the plugin it stands in for changes PHP's
/// (the head hooks over the default install's pages and a feed too),
/// each request in an instance of its own, two at once too; three traps in
/// an administrator's requests, and none of a visitor's, disable it until
/// it is activated again; deactivated, it changes nothing,
/// and an activation whose export traps leaves it inactive as PHP leaves a
/// plugin whose activation ends in a fatal error.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_runs_as_its_hooks_say() {
    use crate::admin::tests::{SAVES, location, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let folder = plugins.path().join("hyscribe-test");
    let act = async |action: &str| {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        );
        location(&live(&site, &uri, &cookies).await).to_string()
    };
    let front = async |path: &str| body_tag(&page_of(live(&site, path, "").await).await);
    let option = async |name: &str| {
        let mut write = writer.begin().await.unwrap();
        write.option_value(name).await.unwrap()
    };
    let hooks = async |value: &str| {
        let mut write = writer.begin().await.unwrap();
        let value = Value::String(value.as_bytes().to_vec());
        update_option(&mut write, "ext_hooks", &value, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
    };
    let done =
        |action| format!("{SITE}/hs-admin/plugins?{action}=true&plugin_status=all&paged=1&s=");
    let nonce = session_nonce(&site, &cookies, "wp_rest").await;
    let rest = async |method: &str, body: &str| {
        let request = axum::http::Request::builder()
            .method(method)
            .uri("/?rest_route=/wp/v2/posts/1&context=edit")
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .header(axum::http::header::COOKIE, &cookies)
            .header(
                axum::http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .header("x-wp-nonce", &nonce)
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request).await;
        let response = response.unwrap();
        (response.status(), page_of(response).await)
    };
    // The page cache keeps a page no extension runs on, and one whose
    // extension read `$_POST` and `$_FILES`, empty in every `GET`; not one
    // whose extension read `$_GET` (ADR 0027).
    let cacheable = async |path: &str| {
        let response = live(&site, path, "").await;
        response
            .extensions()
            .get::<crate::page_cache::Cacheable>()
            .is_some()
    };
    assert!(cacheable("/").await);
    let before = rest("GET", "").await;
    assert_eq!(act("activate").await, done("activate"));
    assert_eq!(option("ext_active").await.as_deref(), Some(&b"1"[..]));
    // Its `the_content` filter marks the rendered content.
    let (status, after) = rest("GET", "").await;
    assert_eq!((status, after.replace("<!-- ext -->", "")), before);
    let (status, saved) = rest("POST", "title=Kept").await;
    assert_eq!(status, 200);
    assert!(saved.contains("\"title\":{\"raw\":\"Kept\""), "{saved}");
    let mut write = writer.begin().await.unwrap();
    assert_eq!(write.post(1).await.unwrap().unwrap().title, b"Kept");
    drop(write);
    assert_eq!(front("/").await, php_body("x13fail", "/"));
    hooks("asks").await;
    assert!(!cacheable("/").await);
    hooks("on").await;
    assert!(cacheable("/").await);
    for path in ["/", "/?p=1"] {
        assert_eq!(front(path).await, php_body("x13hooks", path), "{path}");
        // Its priority 9 filter runs after do_blocks() and before the 10s, and
        // its priority 10 one after core's (the template's texturizing comes
        // after both, as PHP's does).
        let page = page_of(live(&site, path, "").await).await;
        let kept = php_body("x13hooks-content", path);
        assert!(kept.contains("&#8220;ext9&#8221; &#8212; raw"), "{kept}");
        assert_eq!(content_cut(&page), kept, "{path}");
    }
    // Forms posted to the front end, read on `parse_request`.
    let mut posted = 0;
    for [path, tag, kind, body] in posts() {
        let request = axum::http::Request::builder()
            .method("POST")
            .uri(&path)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .header(axum::http::header::CONTENT_TYPE, kind)
            .header(axum::http::header::USER_AGENT, "HyScribe-Test/1.0")
            .header(axum::http::header::REFERER, "http://127.0.0.1:8081/?p=1")
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()))
            .body(axum::body::Body::from(body))
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request).await;
        assert_eq!(body_tag(&page_of(response.unwrap()).await), tag, "{path}");
        posted += 1;
    }
    assert_eq!(posted, 2);
    // A form posted where no page is served, or to a PHP file of WordPress's
    // other than `index.php`, which fires no `parse_request`, is not handled yet.
    for uri in ["/?feed=rss2", "/wp-mail.php"] {
        let request = axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request).await;
        assert_eq!(response.unwrap().status(), 405, "{uri}");
    }
    let page = page_of(live(&site, "/hs-admin/plugins", &cookies).await).await;
    same(
        &compared(&screen("x13hooks", "")),
        &compared(&page),
        "hooks",
    );
    let (home, single) = tokio::join!(front("/"), front("/?p=1"));
    assert_eq!(
        (home, single),
        (php_body("x13hooks", "/"), php_body("x13hooks", "/?p=1"))
    );
    // The post's title as PHP's heads were recorded with.
    assert_eq!(rest("POST", "title=Hello+world%21").await.0, 200);
    let heads = [
        ("x22head", "head"),
        ("x22title", "title"),
        ("x22remove", "remove"),
    ];
    for (variant, on) in heads {
        hooks(on).await;
        for (path, php) in php_heads(variant) {
            let page = page_of(live(&site, &path, "").await).await;
            assert_eq!(head_of(&page), php, "{variant} {path}");
        }
    }
    // Its scripts, in the head and the footer (SDK 0.6).
    hooks("scripts").await;
    for (path, php) in php_heads("x25scripts") {
        let page = page_of(live(&site, &path, "").await).await;
        assert_eq!(script_tags(&page), php, "{path}");
    }
    // Its style with no source prints only its inline style.
    let mut styled = 0;
    for (path, php) in php_heads("x25styles") {
        assert!(
            php.starts_with("<style id=\"ext-inline-inline-css\">"),
            "{php}"
        );
        let page = page_of(live(&site, &path, "").await).await;
        assert_eq!(inline_style(&page), php, "{path}");
        styled += 1;
    }
    assert_eq!(styled, 2);
    // An asset with no source prints its inline code alone, whether it is
    // enqueued on its own or reached only as another's dependency, on a page
    // of the front end and on a screen of hs-admin: no tag of the handle and
    // no address of the package's folder.
    hooks("alias").await;
    let at_front = page_of(live(&site, "/?p=1", "").await).await;
    let at_admin = page_of(live(&site, "/hs-admin/plugins", &cookies).await).await;
    let sourceless = [
        (".ext-alias{color:red}", "ext-alias"),
        (".ext-alias-dep{color:blue}", "ext-alias-dep"),
        ("var extAlias=1;", "ext-alias-js"),
        ("var extAliasDep=1;", "ext-alias-js-dep"),
    ];
    for (printed, on) in [
        (at_front.as_str(), "the front end"),
        (at_admin.as_str(), "hs-admin"),
    ] {
        assert!(printed.contains("css/style.css"), "its stylesheet on {on}");
        assert!(printed.contains("js/app.js"), "its script on {on}");
        for (code, handle) in sourceless {
            assert!(printed.contains(code), "{handle} on {on}");
            assert!(
                !["'", "\""]
                    .iter()
                    .any(|q| printed.contains(&format!("{handle}-css{q}"))),
                "{handle} has a link on {on}"
            );
            assert!(
                !["'", "\""]
                    .iter()
                    .any(|q| printed.contains(&format!("{handle}-js{q}"))),
                "{handle} has a script tag on {on}"
            );
        }
        assert!(
            !printed.contains("/hyscribe-test/?ver="),
            "the package's folder on {on}"
        );
    }
    // What its page context and escaping answer (SDK 0.6), page by page,
    // signing under the key the oracle stored.
    hooks("context").await;
    let mut write = writer.begin().await.unwrap();
    let key = Value::String(b"A key the oracle stores.".to_vec());
    update_option(&mut write, "secret_key", &key, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let pages = [
        "/",
        "/?p=1",
        "/?page_id=2",
        "/?cat=1",
        "/?author=1",
        "/?s=welcome",
        "/?s=nothing",
        "/?p=999",
        "/?paged=2",
    ];
    for path in pages {
        assert_eq!(front(path).await, php_body("x16context", path), "{path}");
    }
    // In a feed `is_feed()` is true: `the_content` gains its mark for it.
    let feed = page_of(live(&site, "/?feed=rss2", "").await).await;
    let marked = php_body("x16context", "/?feed=rss2");
    assert_eq!(marked, "<!-- ext --><!-- ext-feed -->");
    assert_eq!(content_marks(&feed), marked);
    // Hooks whose values are arrays or objects, over more content.
    let values = include_str!("../../../../../../reference/plugins/values.sql");
    raw_sql(&config, values).await;
    hooks("values").await;
    let mut marked = 0;
    for (path, php) in php_rows("page") {
        let page = page_of(live(&site, &path, "").await).await;
        assert_eq!(marks(&page), php, "{path}");
        marked += 1;
    }
    assert_eq!(marked, 4);
    // The avatar URLs of a user, of comments and of a pingback, which has none.
    let mut routes = 0;
    for (route, php) in php_rows("avatars") {
        let uri = format!("/?rest_route={route}&_fields=avatar_urls,author_avatar_urls,code");
        let ours = page_of(live(&site, &uri, "").await).await;
        assert_eq!(ours, php, "{route}");
        routes += 1;
    }
    assert_eq!(routes, 5);
    raw_sql(&config, VALUES_GONE).await;
    // The hooks of the templates' tags and of what a page prints around its
    // content, over a post with a "more" mark and a calendar.
    raw_sql(
        &config,
        include_str!("../../../../../../reference/plugins/template.sql"),
    )
    .await;
    hooks("template").await;
    let mut marked = 0;
    for (path, php) in php_rows("template") {
        let page = page_of(live(&site, &path, "").await).await;
        assert_eq!(template_marks(&page), php, "{path}");
        marked += 1;
    }
    assert_eq!(marked, 9);
    for (route, php) in php_rows("rest") {
        let uri = format!("/?rest_route={route}");
        let body = page_of(live(&site, &uri, "").await).await;
        let json = hyscribe_phpser::json_decode(body.as_bytes()).unwrap();
        let excerpt = json.get_str("excerpt").and_then(|e| e.get_str("rendered"));
        let rendered = excerpt.unwrap().to_php_string();
        assert_eq!(String::from_utf8(rendered).unwrap(), php, "{route}");
    }
    for (path, php) in php_rows("login") {
        let path = path.replace("/wp-login.php", "/hs-login");
        let page = page_of(live(&site, &path, "").await).await;
        assert_eq!(marks(&page), php, "{path}");
    }
    raw_sql(&config, TEMPLATE_GONE).await;
    // The filters of core's output, over content of their own: the archive
    // links, a comment's date and time and an attachment's link are marked
    // with their arguments as PHP's plugin marks them.
    raw_sql(
        &config,
        include_str!("../../../../../../reference/plugins/trace.sql"),
    )
    .await;
    hooks("traced").await;
    let mut traced = 0;
    for (path, php) in php_trace("page") {
        let page = page_of(live(&site, &path, "").await).await;
        assert_eq!(trace_marks(&page), php, "{path}");
        traced += 1;
    }
    assert_eq!(traced, 4);
    // The footer's actions run around core's footer scripts, and the SVG
    // emoji's URL and the plugin's own script tags are filtered.
    for (state, kind) in [("traced-footer", "footer"), ("scripts-tagged", "tagged")] {
        hooks(state).await;
        for (path, php) in php_trace(kind) {
            let page = page_of(live(&site, &path, "").await).await;
            assert_eq!(trace_marks(&page), php, "{state} {path}");
            traced += 1;
        }
    }
    assert_eq!(traced, 6);
    // The lists, widgets, embeds, resource hints, Additional CSS, theme JSON,
    // attachments and authors, over the front page as the posts' page and as a
    // static page, and the registration screen with registration open.
    hooks("traced-more").await;
    let set = async |name: &str, value: &str| {
        let mut write = writer.begin().await.unwrap();
        let value = Value::String(value.as_bytes().to_vec());
        update_option(&mut write, name, &value, None).await.unwrap();
        write.commit().await.unwrap();
    };
    // The Additional CSS post is looked up again, which an earlier page that
    // found none (and kept -1) would not do.
    let mut write = writer.begin().await.unwrap();
    delete_option(&mut write, "theme_mods_twentytwentyfive")
        .await
        .unwrap();
    write.commit().await.unwrap();
    for (kind, options) in [
        ("more", &[][..]),
        (
            "static",
            &[("show_on_front", "page"), ("page_on_front", "2")][..],
        ),
        ("login", &[("users_can_register", "1")][..]),
    ] {
        for (name, value) in options {
            set(name, value).await;
        }
        for (path, php) in php_trace(kind) {
            // The login screen is hs-login's.
            let ours = path.replace("/wp-login.php", "/hs-login");
            let page = page_of(live(&site, &ours, "").await).await;
            // Its admin assets are the ones under /hs-admin/, where PHP's are
            // under /wp-admin/ (ADR 0008).
            let marks = trace_marks(&page).replace("/hs-admin/", "/wp-admin/");
            assert_eq!(marks, php, "traced-more {path}");
            traced += 1;
        }
    }
    for (name, value) in [
        ("show_on_front", "posts"),
        ("page_on_front", "0"),
        ("users_can_register", "0"),
    ] {
        set(name, value).await;
    }
    assert_eq!(traced, 12);
    raw_sql(&config, TRACE_GONE).await;
    hooks("trap").await;
    for _ in 0..4 {
        assert_eq!(front("/").await, php_body("x13fail", "/"));
    }
    let record = hyscribe_ext::faults::read(&folder);
    assert_eq!(record, Some(hyscribe_ext::faults::Record::default()));
    hooks("on").await;
    assert_eq!(front("/").await, php_body("x13hooks", "/"));
    let row = async || {
        let screen = page_of(live(&site, "/hs-admin/plugins", &cookies).await).await;
        screen.contains("This plugin failed in 1 request from people who may not manage plugins")
    };
    assert!(row().await);
    hooks("trap").await;
    for _ in 0..3 {
        live(&site, "/", &cookies).await;
    }
    let record = hyscribe_ext::faults::read(&folder).unwrap();
    assert!(record.disabled().is_some(), "{record:?}");
    hooks("on").await;
    assert_eq!(front("/").await, php_body("x13fail", "/"));
    // Activating again enables it again; nothing else is run.
    assert_eq!(act("activate").await, done("activate"));
    assert!(!folder.join(hyscribe_ext::faults::FILE).exists());
    assert!(!row().await);
    assert_eq!(front("/").await, php_body("x13hooks", "/"));
    assert_eq!(act("deactivate").await, done("deactivate"));
    assert_eq!(option("ext_active").await, None);
    assert_eq!(front("/").await, php_body("x13fail", "/"));
    // As the screen PHP's activation sends to was recorded from.
    let mut write = writer.begin().await.unwrap();
    hyscribe_write::options::delete_option(&mut write, "recently_activated")
        .await
        .unwrap();
    write.commit().await.unwrap();
    hooks("trap").await;
    let to = act("activate").await;
    // PHP's redirect has no reason, which HyScribe's adds at its end.
    let (to, reason) = to.split_once("&reason=").unwrap();
    assert!(reason.contains("&_reason_nonce="), "{reason}");
    let to = to.to_string();
    let [_, php_location, ..] = action_row("activate-fails")[..] else {
        panic!("activate-fails");
    };
    let php_location = php_location.replace("/wp-admin/plugins.php", "/hs-admin/plugins");
    assert_eq!(unnonced(&to), unnonced(&php_location));
    let active = option("active_plugins").await.unwrap_or_default();
    assert_eq!(text(&active), "a:0:{}");
    let page = page_of(live(&site, to.trim_start_matches(SITE), &cookies).await).await;
    let query = php_location.split_once("plugins").unwrap().1;
    same(
        &compared(&screen("x13inactive", query)),
        &compared(&page),
        "failed",
    );
}

/// An extension asking for more than the defaults is listed with its limits.
#[test]
fn limits_asked_for_are_listed() {
    let text = format!("{MANIFEST}\n[limits]\ncall_ms = 100\n");
    let installed = hyscribe_ext::installed::Installed {
        manifest: hyscribe_ext::Manifest::parse(text.as_bytes()).unwrap(),
        sha256: "ab".into(),
        folder: PathBuf::new(),
        approved: false,
        disabled: false,
        visitors: None,
        failed_upgrade: None,
    };
    let plugin = crate::admin::listed(installed, None);
    assert_eq!(plugin.limits, Some((100, 250, 16)));
    assert_eq!(plugin.sha256, "ab");
    assert_eq!(plugin.file, FILE);
}

/// Keeps in `folder` a key list of test roots 1 and 2 naming key 10 for the
/// index, and an index of `serial` expiring at `expires` that lists the
/// test extension with `latest` as its newest version.
fn keep_registry(folder: &Path, (serial, expires): (u64, u64), latest: &str) {
    use hyscribe_testkit::minisign::{Key, key_list, sign_keys};
    std::fs::create_dir_all(folder).unwrap();
    let keys = [(&Key(10), r#""index""#, expires - 2000, expires + 10)];
    let list = key_list(1, expires + 10, &keys, &[]);
    for (n, signature) in sign_keys(&list, 1, expires + 10, &[&Key(1), &Key(2)])
        .iter()
        .enumerate()
    {
        let file = folder.join(format!("keys.json.{}.minisig", n + 1));
        std::fs::write(file, signature).unwrap();
    }
    std::fs::write(folder.join("keys.json"), list).unwrap();
    let sdk = hyscribe_ext::manifest::SDK.last().unwrap();
    let index = format!(
        r#"{{"serial":{serial},"expires":{expires},"extensions":[{{"id":"hyscribe-test","kind":"plugin","latest":{{"{sdk}":"{latest}"}},"sha256":"{}","size":10}}],"revoked":[]}}"#,
        "0".repeat(64)
    );
    let comment = format!("hyscribe-index serial={serial} expires={expires}");
    let signature = Key(10).sign(index.as_bytes(), &comment);
    std::fs::write(folder.join("index.json.minisig"), signature).unwrap();
    std::fs::write(folder.join("index.json"), index).unwrap();
}

/// The kept registry index offers a newer version in PHP's update row,
/// with the command that installs it; a revoked version gets an error row,
/// an unsigned package says so, and an index out of date gives no rows
/// and a notice. Rendering writes nothing to `registry/`.
#[tokio::test(flavor = "multi_thread")]
async fn the_screen_shows_what_the_kept_registry_says() {
    use crate::admin::tests::{page_of, send};
    use hyscribe_testkit::minisign::Key as Signer;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) = served("wordpress", None, dir.path()).await;
    let registry = dir.path().join("registry");
    let now = u64::try_from(crate::now()).unwrap();
    keep_registry(&registry, (2, now + 1000), "0.2.0");
    let roots = (1..=3).map(|seed| Signer(seed).public());
    let roots = roots.filter_map(|key| hyscribe_ext::signature::PublicKey::parse(&key));
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let site = std::sync::Arc::new(site.with_registry(&registry, roots.collect()));
    let folder = plugins.path().join("hyscribe-test");
    let sha256 = "a".repeat(64);
    let origin = |text: String| std::fs::write(folder.join("origin.txt"), text).unwrap();
    origin(format!("registry {} {sha256}\n", Signer(10).id()));
    let page =
        async || page_of(send(&site, "GET", "/hs-admin/plugins", &cookies, None).await).await;
    let offered = page().await;
    assert!(
        offered.contains("<tr class=\"inactive update\""),
        "{offered}"
    );
    assert!(offered.contains("<tr class=\"plugin-update-tr\" id=\"hyscribe-test-update\""));
    assert!(offered.contains("View version 0.2.0 details</a>. Install it on the server with <code>hyscribe plugin update hyscribe-test</code>."));
    assert!(!offered.contains("out of date"));
    origin(format!(
        "registry {} {sha256}\nrevoked 1 a <b>bad</b> build\n",
        Signer(10).id()
    ));
    let revoked = page().await;
    assert!(revoked.contains("notice-error notice-alt\"><p>The registry revoked version 0.1.0 of HyScribe Test: <em>a &lt;b&gt;bad&lt;/b&gt; build</em>."));
    origin(format!("unsigned {sha256}\n"));
    let unsigned = page().await;
    assert!(unsigned.contains("<p>Unsigned package, installed from a local file"));
    assert!(!unsigned.contains("hyscribe-test-update"));
    origin(format!("trusted {} {sha256}\n", Signer(4).id()));
    let trusted = page().await;
    assert!(trusted.contains("<p>Signed by a key this site trusts.</p>"));
    origin(format!("registry {} {sha256}\n", Signer(10).id()));
    keep_registry(&registry, (3, now - 1), "0.2.0");
    let stale = page().await;
    assert!(stale.contains("The update information from the plugin registry is out of date"));
    assert!(!stale.contains("hyscribe-test-update"));
    assert!(!registry.join("state").exists());
    std::fs::remove_dir_all(&registry).unwrap();
    let none = page().await;
    assert!(!none.contains("out of date") && !none.contains("hyscribe-test-update"));
}

/// The test extension's admin pages, activated, as PHP serves the plugin's
/// to the administrator: in the menu, under their URLs, their callbacks'
/// output inside hs-admin's frame.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_admin_pages_are_php_s() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let title = Value::String(b"Hello World".to_vec());
    update_option(&mut write, "ext_title", &title, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let golden = include_str!("../../../../tests/golden/extension-admin.tsv");
    let mut seen = 0;
    // User 1 as each role in turn, as the golden lists them.
    for asked_as in ["administrator", "editor"] {
        crate::admin::media::tests::as_role(&config, asked_as).await;
        for line in golden.lines() {
            let [variant, path, role, status, page] = line.split('\t').collect::<Vec<_>>()[..]
            else {
                panic!("{line}");
            };
            if role != asked_as || variant != "x14page" {
                continue;
            }
            seen += 1;
            let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
            let php = hyscribe_testkit::hs_admin_page(&php);
            let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
            let response = live(&site, &asked, &cookies).await;
            assert_eq!(response.status().as_str(), status, "{role} {path}");
            same(&compared(&php), &compared(&page_of(response).await), path);
        }
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, 13);
    // The admin hooks (SDK 0.8): its head, notices, footer, assets and
    // the Plugins screen's links, on its page and core's screens.
    let mut write = writer.begin().await.unwrap();
    let admin = Value::String(b"admin".to_vec());
    update_option(&mut write, "ext_hooks", &admin, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    for line in golden.lines().filter(|line| line.starts_with("x28admin\t")) {
        let [_, path, _, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{path}");
        let ours = page_of(response).await;
        // The Plugins screen's own paths differ: the row's links and meta
        // are compared, not the grants hs-admin lists after them.
        let row = |page: &str| {
            let between = |from: &str, to: &str| {
                let rest = page.get(page.find(from).unwrap()..).unwrap_or_default();
                rest.get(..rest.find(to).unwrap())
                    .unwrap_or_default()
                    .to_string()
            };
            let actions = between(
                "data-plugin=\"hyscribe-test/hyscribe-test.php\"",
                "<td class='column-description",
            );
            let row = actions + &between("plugin-version-author-uri'>", "</div>");
            // Each nonce, up to the quote after it.
            let mut kept = String::new();
            let mut rest = row.as_str();
            while let Some((before, after)) = rest.split_once("_wpnonce=") {
                kept.push_str(before);
                rest = after
                    .get(after.find('"').unwrap_or(0)..)
                    .unwrap_or_default();
            }
            kept + rest
        };
        match path {
            "plugins.php" => assert_eq!(row(&ours), row(&php)),
            _ => same(&compared(&php), &compared(&ours), path),
        }
        seen += 1;
    }
    // The block editor's assets of its own (SDK 0.9): the post editor's
    // lines that enqueue them, in PHP's order.
    let assets = |page: &str| {
        let lines = page.lines();
        let found = lines.filter(|line| {
            // As `golden.sh` picks them.
            [
                "ext-editor-css",
                "ext-editor-js",
                "ext-admin-css",
                "ext-admin-js",
            ]
            .iter()
            .any(|id| line.contains(id))
        });
        found.collect::<Vec<_>>().join("\n")
    };
    let mut editors = 0;
    for line in golden
        .lines()
        .filter(|line| line.starts_with("x28editor\t"))
    {
        let [_, path, _, status, lines] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(lines)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{path}");
        let ours = assets(&page_of(response).await);
        assert!(ours.contains("ext-editor-js"), "{ours}");
        assert_eq!(ours, assets(&php), "{path}");
        editors += 1;
    }
    assert_eq!(editors, 1);
    // The media modal its `admin_enqueue_scripts` enqueues (SDK 0.9), with
    // and without a post, and its page asked with arguments of its own.
    for (variant, hooks) in [
        ("x31media", "media"),
        ("x31mediapost", "media-post"),
        ("x31path", "off"),
    ] {
        let mut write = writer.begin().await.unwrap();
        if hooks == "off" {
            delete_option(&mut write, "ext_hooks").await.unwrap();
        } else {
            let asked = Value::String(hooks.as_bytes().to_vec());
            update_option(&mut write, "ext_hooks", &asked, None)
                .await
                .unwrap();
        }
        write.commit().await.unwrap();
        let line = golden.lines().find(|line| line.starts_with(variant));
        let [_, path, _, status, page] = line.unwrap().split('\t').collect::<Vec<_>>()[..] else {
            panic!("{variant}");
        };
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{variant}");
        let ours = page_of(response).await;
        same(&compared(&php), &compared(&ours), variant);
        seen += 1;
    }
    // On a screen the browser isolates, its modal uploads through a frame.
    for (hooks, framed) in [("media", true), ("off", false)] {
        let mut write = writer.begin().await.unwrap();
        let asked = Value::String(hooks.into());
        update_option(&mut write, "ext_hooks", &asked, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let request = axum::http::Request::builder()
            .uri("/hs-admin/media-new")
            .header(axum::http::header::HOST, "localhost:8081")
            .header(axum::http::header::USER_AGENT, "Chrome/137.0.0.0")
            .header(axum::http::header::COOKIE, &cookies)
            .body(axum::body::Body::empty())
            .unwrap();
        let served = tower::ServiceExt::oneshot(crate::live(site.clone()), request);
        let response = served.await.unwrap();
        assert!(response.headers().contains_key("document-isolation-policy"));
        let page = page_of(response).await;
        assert_eq!(page.contains("media-frame-upload"), framed, "{hooks}");
    }
    // Its page's load action (SDK 0.8): wp_die() and wp_safe_redirect().
    for line in golden.lines().filter(|line| line.starts_with("x29")) {
        let [variant, path, _, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let mut write = writer.begin().await.unwrap();
        let asked = Value::String(variant.trim_start_matches("x29").as_bytes().to_vec());
        update_option(&mut write, "ext_hooks", &asked, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{variant}");
        let location = response.headers().get(axum::http::header::LOCATION);
        let location = location.map(|to| format!("Location: {}\n", to.to_str().unwrap()));
        let ours = location.unwrap_or_default() + &page_of(response).await;
        same(&compared(&php), &compared(&ours), variant);
        seen += 1;
    }
    assert_eq!(seen, 22);
    // A page named like a file, shown for either of two capabilities (SDK
    // 0.9, x84file), as the administrator and an editor, and its load
    // action's CSV download (x84export): the two headers, then the body.
    let mut write = writer.begin().await.unwrap();
    let file = Value::String(b"file".to_vec());
    update_option(&mut write, "ext_hooks", &file, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let mut files = 0;
    for asked_as in ["administrator", "editor"] {
        crate::admin::media::tests::as_role(&config, asked_as).await;
        for line in golden.lines().filter(|line| line.starts_with("x84")) {
            let [variant, path, role, status, page] = line.split('\t').collect::<Vec<_>>()[..]
            else {
                panic!("{line}");
            };
            if role != asked_as {
                continue;
            }
            let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
            let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
            let response = live(&site, &asked, &cookies).await;
            assert_eq!(response.status().as_str(), status, "{variant} {path}");
            if variant == "x84export" {
                let header = |name| {
                    let value = response.headers().get(name).unwrap();
                    value.to_str().unwrap().to_string()
                };
                let (kind, saved) = (header("content-type"), header("content-disposition"));
                assert_eq!(header("x-content-type-options"), "nosniff");
                let ours = format!(
                    "Content-Disposition: {saved}\nContent-Type: {kind}\n{}",
                    page_of(response).await
                );
                assert_eq!(ours, php, "{variant}");
            } else {
                let php = hyscribe_testkit::hs_admin_page(&php);
                same(&compared(&php), &compared(&page_of(response).await), path);
            }
            files += 1;
        }
    }
    assert_eq!(files, 4);
    crate::admin::media::tests::as_role(&config, "administrator").await;
    let mut write = writer.begin().await.unwrap();
    delete_option(&mut write, "ext_hooks").await.unwrap();
    write.commit().await.unwrap();
    // A page no active extension has does not exist, and one asked with more
    // arguments does, which its callbacks read.
    let unknown = live(&site, "/hs-admin/admin?page=nope", &cookies).await;
    assert_eq!(unknown.status(), 404);
    let more = "/hs-admin/admin?page=hyscribe-test-top&x=1";
    assert_eq!(live(&site, more, &cookies).await.status(), 200);
    let notpage = live(&site, "/hs-admin/admin?path=%2Fhome", &cookies).await;
    assert_eq!(notpage.status(), 501);
    // Under another menu, its parent is that menu's, whose page it is not: no
    // page, as `wp_admin_page_exists()` answers (the golden's x14page row).
    let refused = live(&site, "/hs-admin/tools?page=hyscribe-test", &cookies).await;
    assert_eq!(refused.status(), 404);
    // A site in a folder serves the page below it, and still refuses it
    // to the editor.
    let folder = "http://127.0.0.1:8081/blog";
    let (site, cookies) =
        crate::admin::tests::logged_in_at(hyscribe_testkit::saves::name(), dir.path(), folder)
            .await;
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let site = site.with_extensions(plugins.path(), plugins.path());
    let site = std::sync::Arc::new(site.with_writer(open().await));
    let asked = "/blog/hs-admin/admin?page=hyscribe-test-admin";
    let response = live(&site, asked, &cookies).await;
    assert_eq!(response.status(), 200);
    assert!(
        page_of(response)
            .await
            .contains("<p id=\"ext-admin\">true</p>")
    );
    let outside = live(&site, "/hs-admin/admin?page=hyscribe-test-admin", &cookies).await;
    assert!(!page_of(outside).await.contains("ext-admin"));
    crate::admin::media::tests::as_role(&config, "editor").await;
    assert_eq!(live(&site, asked, &cookies).await.status(), 403);
    let asked = "/blog/hs-admin/upload?page=hyscribe-test-admin";
    assert_eq!(live(&site, asked, &cookies).await.status(), 500);
    crate::admin::media::tests::as_role(&config, "administrator").await;
}

/// The files under `folder`, as paths within it, sorted.
fn files_under(folder: &Path) -> Vec<String> {
    fn walk(at: &Path, within: &str, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let name = format!("{within}{}", entry.file_name().to_string_lossy());
            match entry.path().is_dir() {
                true => walk(&entry.path(), &format!("{name}/"), found),
                false => found.push(name),
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, "", &mut found);
    found.sort();
    found
}

/// A file upload to `async-upload.php`: the picture `small.jpg` as
/// `async-upload` with `fields` beside it.
async fn uploaded(
    site: &std::sync::Arc<crate::Site>,
    cookies: &str,
    fields: &[(&str, &str)],
) -> axum::response::Response {
    let picture = include_bytes!("../../../../../hyscribe-image/tests/corpus/small.jpg");
    uploaded_file(site, cookies, ("small.jpg", picture), fields).await
}

/// [`uploaded`] of the file `name` holding `bytes`.
async fn uploaded_file(
    site: &std::sync::Arc<crate::Site>,
    cookies: &str,
    (name, bytes): (&str, &[u8]),
    fields: &[(&str, &str)],
) -> axum::response::Response {
    let mut body = format!("--BOUNDARY\r\nContent-Disposition: form-data; name=\"async-upload\"; filename=\"{name}\"\r\nContent-Type: image/jpeg\r\n\r\n").into_bytes();
    body.extend_from_slice(bytes);
    for (key, value) in fields {
        let field = format!(
            "\r\n--BOUNDARY\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}"
        );
        body.extend_from_slice(field.as_bytes());
    }
    body.extend_from_slice(b"\r\n--BOUNDARY--\r\n");
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-admin/async-upload")
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .header(axum::http::header::COOKIE, cookies)
        .header(
            axum::http::header::CONTENT_TYPE,
            "multipart/form-data; boundary=BOUNDARY",
        )
        .body(axum::body::Body::from(body))
        .unwrap();
    tower::ServiceExt::oneshot(crate::live(site.clone()), request)
        .await
        .unwrap()
}

/// A file posted as a downloadable one goes where the plugin's `upload_dir`
/// and `wp_unique_filename` filters send it, as PHP sends it
/// (`upload-dir.tsv` of `reference/upload-dir/golden.sh`), and into no
/// folder the manifest does not grant: the same filters aiming outside
/// leave the upload where it would have gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_downloadable_file_goes_where_the_filters_say() {
    use crate::admin::tests::{SAVES, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), Some(writer), dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let media = session_nonce(&site, &cookies, "media-form").await;
    let set = async |name: &str, value: &str| {
        let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
            .unwrap();
        let mut write = writer.begin().await.unwrap();
        let value = Value::String(value.as_bytes().to_vec());
        update_option(&mut write, name, &value, None).await.unwrap();
        write.commit().await.unwrap();
    };
    let golden = include_str!("../../../../tests/golden/upload-dir.tsv");
    let cases: Vec<_> = include_str!("../../../../../../reference/upload-dir/cases.list")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert_eq!(cases.len(), golden.lines().count());
    let uploads = dir.path().join("uploads");
    for (case, line) in cases.iter().zip(golden.lines()) {
        let [number, status, files, rows] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let (flat, form) = case.split_once('\t').unwrap();
        set("ext_hooks", "downloads").await;
        set(
            "uploads_use_yearmonth_folders",
            if flat == "flat" { "0" } else { "1" },
        )
        .await;
        let mut fields: Vec<(&str, &str)> =
            form.split('&').filter_map(|p| p.split_once('=')).collect();
        fields.push(("_wpnonce", &media));
        let response = uploaded(&site, &cookies, &fields).await;
        assert_eq!(response.status().as_str(), status, "case {number}");
        let body = crate::admin::tests::page_of(response).await;
        let now = hyscribe_render::date::format_unix(
            "Y/m/",
            crate::now(),
            hyscribe_render::date::Zone::Utc,
        );
        let made = files_under(&uploads).join(" ").replace(&now, "%ym%/");
        assert_eq!(made, files, "case {number}");
        // The attachment's URL is the golden's GUID.
        let guid = rows
            .split(';')
            .next()
            .unwrap()
            .split('|')
            .nth(1)
            .unwrap_or_default();
        let url = guid.replace("%ym%/", &now);
        assert!(
            body.contains(&url.replace('/', "\\/")),
            "case {number}: {url} in {body}"
        );
        std::fs::remove_dir_all(&uploads).unwrap();
        std::fs::create_dir_all(&uploads).unwrap();
    }
    // A filter that aims at a folder the manifest does not grant.
    set("ext_hooks", "downloads-bad").await;
    set("uploads_use_yearmonth_folders", "1").await;
    let mut fields = vec![
        ("action", "upload-attachment"),
        ("name", "small.jpg"),
        ("type", "downloadable_product"),
    ];
    fields.push(("_wpnonce", &media));
    let response = uploaded(&site, &cookies, &fields).await;
    assert_eq!(response.status(), 200);
    let now =
        hyscribe_render::date::format_unix("Y/m/", crate::now(), hyscribe_render::date::Zone::Utc);
    assert_eq!(
        files_under(&uploads),
        [format!("{now}small-100x90.jpg"), format!("{now}small.jpg")]
    );
    // Its `wp_handle_upload` reads the file: named by its size or refused,
    // and a name the bytes may not have leaves it as it was.
    std::fs::remove_dir_all(&uploads).unwrap();
    std::fs::create_dir_all(&uploads).unwrap();
    set("ext_hooks", "handled").await;
    for (name, bytes, says) in [
        ("notes.txt", &b"Plain notes."[..], "size-12.txt"),
        ("bad.txt", b"infected notes", "This file is infected."),
        ("again.txt", b"Other notes.", "size-12-1.txt"),
    ] {
        let fields = [
            ("action", "upload-attachment"),
            ("name", name),
            ("_wpnonce", &media),
        ];
        let response = uploaded_file(&site, &cookies, (name, bytes), &fields).await;
        assert_eq!(response.status(), 200, "{name}");
        let body = crate::admin::tests::page_of(response).await;
        assert!(body.contains(says), "{name}: {body}");
    }
    let fields = [
        ("action", "upload-attachment"),
        ("name", "small.jpg"),
        ("_wpnonce", &media),
    ];
    assert_eq!(uploaded(&site, &cookies, &fields).await.status(), 200);
    assert_eq!(
        files_under(&uploads),
        [
            "size-12-1.txt",
            "size-12.txt",
            "small-100x90.jpg",
            "small.jpg"
        ]
        .map(|name| format!("{now}{name}"))
    );
}

/// A POST of `body` through the router that reloads the site.
async fn posted(
    site: &std::sync::Arc<crate::Site>,
    uri: &str,
    cookies: &str,
    body: String,
) -> axum::response::Response {
    let kind = "application/x-www-form-urlencoded";
    posted_as(site, uri, cookies, (kind, body.into_bytes())).await
}

/// A POST of `body` of the content type `kind`.
async fn posted_as(
    site: &std::sync::Arc<crate::Site>,
    uri: &str,
    cookies: &str,
    (kind, body): (&str, Vec<u8>),
) -> axum::response::Response {
    let request = axum::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .header(axum::http::header::COOKIE, cookies)
        .header(axum::http::header::CONTENT_TYPE, kind)
        .body(axum::body::Body::from(body))
        .unwrap();
    tower::ServiceExt::oneshot(crate::live(site.clone()), request)
        .await
        .unwrap()
}

/// The value of the option `name` as the write oracle's `golden` added it.
fn golden_option(golden: &str, name: &str) -> String {
    let start = format!("wp_options\t{name}\t+\toption_value\t");
    let line = golden.lines().find(|line| line.starts_with(&start));
    line.unwrap().strip_prefix(&start).unwrap().to_string()
}

/// The test extension's settings page saved through `options.php` as the
/// plugin it stands in for is (`x30` of `reference/plugins/golden.sh`):
/// its form's group, nonce and referer, its option through its sanitize
/// callback, the rows of the write oracle's `admin-options-plugin`, the
/// page sent back with its notice, and the save refused to an editor,
/// with an expired nonce and for a group no extension registered.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_settings_save_as_php() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let golden = include_str!("../../../../tests/golden/extension-admin.tsv");
    let rows = include_str!(
        "../../../../../hyscribe-testkit/tests/golden/writes/admin-options-plugin.tsv"
    );
    let page = "/hs-admin/options-general?page=hyscribe-test";
    // The form the settings page prints, which a browser posts.
    let form = page_of(live(&site, page, &cookies).await).await;
    assert!(form.contains("<input type='hidden' name='option_page' value='hyscribe_test' />"));
    let referer = "<input type=\"hidden\" name=\"_wp_http_referer\" value=\"/hs-admin/options-general?page=hyscribe-test\" />";
    assert!(form.contains(referer), "{form}");
    let mut seen = 0;
    for line in golden.lines().filter(|line| line.starts_with("x30")) {
        let [variant, path, role, status, php] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        crate::admin::media::tests::as_role(&config, role).await;
        let mut write = writer.begin().await.unwrap();
        let title = Value::String(b"Hello World".to_vec());
        if variant != "x30saved" {
            update_option(&mut write, "ext_title", &title, None)
                .await
                .unwrap();
        }
        write.commit().await.unwrap();
        let group = match variant {
            "x30unknown" => "hyscribe_other",
            _ => "hyscribe_test",
        };
        let given = match variant {
            "x30expired" => "0123456789".to_string(),
            _ => session_nonce(&site, &cookies, &format!("{group}-options")).await,
        };
        let response = match variant {
            "x30saved" => {
                live(
                    &site,
                    &format!("/hs-admin/{}", path.replacen(".php", "", 1)),
                    &cookies,
                )
                .await
            }
            _ => {
                let body = format!(
                    "option_page={group}&action=update&_wpnonce={given}&_wp_http_referer=%2Fhs-admin%2Foptions-general%3Fpage%3Dhyscribe-test&ext_title=+Hello+%3Cb%3EWorld%3C%2Fb%3E%21+&submit=Save+Changes"
                );
                posted(&site, "/hs-admin/options", &cookies, body).await
            }
        };
        assert_eq!(response.status().as_str(), status, "{variant}");
        let location = response.headers().get(axum::http::header::LOCATION);
        let location = location.map(|to| format!("Location: {}\n", to.to_str().unwrap()));
        let ours = location.unwrap_or_default() + &page_of(response).await;
        let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        same(&compared(&php), &compared(&ours), variant);
        if variant == "x30save" {
            let sql = "SELECT option_value FROM wp_options WHERE option_name IN ('ext_title', '_transient_settings_errors') ORDER BY option_name";
            let saved = rows_of(&config, sql).await;
            let expected = ["_transient_settings_errors", "ext_title"]
                .map(|name| vec![Some(golden_option(rows, name))]);
            assert_eq!(saved, expected);
        }
        seen += 1;
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, 5);
}

/// Forms posted to the test extension's top page (`x31` of
/// `reference/plugins/golden.sh`, `ext_hooks` forms), as the plugin it
/// stands in for serves them: the page's `$_GET`, `$_POST` and `$_FILES`
/// read in its load action and its callback, its own nonce and capability
/// checked, the note saved with a settings error the page prints, and the
/// redirect back with its `Location`.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_page_serves_posted_forms_as_php() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let forms = Value::String(b"forms".to_vec());
    update_option(&mut write, "ext_hooks", &forms, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let golden = include_str!("../../../../tests/golden/extension-admin.tsv");
    let note = "ext_note=+Hello+%3Cb%3EWorld%3C%2Fb%3E%21+";
    let mut seen = 0;
    let elsewhere = ["x31media", "x31path"];
    let forms = |line: &&str| {
        line.starts_with("x31") && !elsewhere.iter().any(|other| line.starts_with(other))
    };
    for line in golden.lines().filter(forms) {
        let [variant, path, role, status, php] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        crate::admin::media::tests::as_role(&config, role).await;
        let mut write = writer.begin().await.unwrap();
        delete_option(&mut write, "ext_form_note").await.unwrap();
        write.commit().await.unwrap();
        let uri = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let given = match variant {
            "x31expired" => "0123456789".to_string(),
            _ => session_nonce(&site, &cookies, "ext-form").await,
        };
        let form = |extra: &str| format!("ext_form=1&_wpnonce={given}&{note}{extra}");
        let response = match variant {
            "x31get" => live(&site, &uri, &cookies).await,
            "x31stay" => posted(&site, &uri, &cookies, form("&ext_stay=1")).await,
            "x31redirect" | "x31expired" | "x31editor" => {
                posted(&site, &uri, &cookies, form("")).await
            }
            "x31other" => {
                let other = "other=1&list%5B%5D=a&list%5B%5D=b".to_string();
                posted(&site, &uri, &cookies, other).await
            }
            "x31upload" => {
                let field = |name: &str, value: &str| {
                    format!(
                        "--B\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                    )
                };
                let file = "--B\r\nContent-Disposition: form-data; name=\"ext_file\"; filename=\"notes.txt\"\r\nContent-Type: text/plain\r\n\r\nPlain notes.\r\n--B--\r\n";
                let body = field("ext_form", "1")
                    + &field("_wpnonce", &given)
                    + &field("ext_stay", "1")
                    + &field("ext_note", "With+file")
                    + file;
                let kind = "multipart/form-data; boundary=B";
                posted_as(&site, &uri, &cookies, (kind, body.into_bytes())).await
            }
            other => panic!("{other}"),
        };
        assert_eq!(response.status().as_str(), status, "{variant}");
        let location = response.headers().get(axum::http::header::LOCATION);
        let location = location.map(|to| format!("Location: {}\n", to.to_str().unwrap()));
        let ours = location.unwrap_or_default() + &page_of(response).await;
        let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        same(&compared(&php), &compared(&ours), variant);
        // A save is kept, as the note it saved says; the others write nothing.
        let sql = "SELECT option_value FROM wp_options WHERE option_name = 'ext_form_note'";
        let saved = rows_of(&config, sql).await;
        let kept = match variant {
            "x31stay" | "x31redirect" => vec![" Hello <b>World</b>! ".to_string()],
            "x31upload" => vec!["With+file".to_string()],
            _ => Vec::new(),
        };
        let saved: Vec<String> = saved.into_iter().flatten().flatten().collect();
        assert_eq!(saved, kept, "{variant}");
        seen += 1;
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, 7);
}

/// The default install with `state` and the test extension active.
async fn activated(dir: &Path, state: &str) -> (std::sync::Arc<crate::Site>, tempfile::TempDir) {
    let config = crate::rest::tests::writes::saves();
    crate::rest::tests::writes::fresh_with(state).await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap();
    let manifest = crate::extensions::tests::wide_manifest();
    let name = hyscribe_testkit::saves::name();
    let (site, cookies, plugins) = served_with(name, writer, dir, &manifest).await;
    let action = format!("activate-plugin_{FILE}");
    let nonce = crate::admin::tests::session_nonce(&site, &cookies, &action).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    (site, plugins)
}

/// The block widgets editor's preview of the widget the test extension
/// registers, and of core's with it active, as PHP answers with the plugin it
/// stands in for (`reference/rest/widget-render.list`).
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_widget_is_previewed_as_php() {
    use crate::rest::tests::roles::replay;
    use crate::rest::tests::widget_preview::{cases_but, salted};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _plugins) = activated(dir.path(), "").await;
    let site = salted(std::sync::Arc::try_unwrap(site).ok().unwrap());
    let golden = include_str!("../../../../../hyscribe-rest/tests/golden/widget-render.tsv");
    let cases = cases_but(golden, &["media_video"]);
    assert_eq!(cases.len(), 58);
    // The calendar marks today, so the day is the one of the recording.
    let clock = include_str!("../../../../../hyscribe-rest/tests/golden/widget-render.clock");
    let clock = crate::tests::recorded_at(clock);
    let answers = replay(&site, &cases, "");
    crate::tests::PINNED_NOW.scope(clock, answers).await;
}

/// The template part areas the test extension registers, on the REST routes
/// and in the rendered block (`reference/rest/part-areas.list`).
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_template_part_areas_are_php_s() {
    use crate::rest::tests::roles::replay;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let on = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'areas', 'on');";
    let state = include_str!("../../../../../../reference/rest/part-areas.sql");
    let restore = "DELETE FROM wp_posts WHERE ID > 713; DELETE FROM wp_term_relationships WHERE object_id > 713; ALTER TABLE wp_posts AUTO_INCREMENT = 714;";
    for (state, count, golden) in [
        (
            "",
            6,
            include_str!("../../../../../hyscribe-rest/tests/golden/part-areas-unsaved.tsv"),
        ),
        (
            state,
            84,
            include_str!("../../../../../hyscribe-rest/tests/golden/part-areas.tsv"),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (site, _plugins) = activated(dir.path(), &format!("{on}{state}")).await;
        let cases = hyscribe_testkit::rest_cases(golden);
        assert_eq!(cases.len(), count);
        replay(&site, &cases, restore).await;
    }
}

/// The test extension's REST routes (SDK 0.5) answer as the plugin it
/// stands in for answers them (`reference/rest/extension.list`), user 1
/// taking each role in turn: the routes, their arguments, permissions, an
/// option saved through them, a fatal error's page, its queries over
/// `extension.sql`'s posts, `get_post()` and `wp_mail()`, whose message
/// reaches the transport, and forms posted to them (multipart ones read
/// as PHP reads them, files kept in memory, the client 127.0.0.1). PHP's
/// JSON for the fatal error carries the PHP error too, which an extension
/// has none of; the requests under pretty permalinks are replayed by
/// `hyscribe-rest`.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_rest_routes_are_php_s() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let state = include_str!("../../../../../../reference/rest/extension.sql");
    let state = state.split("\n-- cleanup\n").next().unwrap().to_string();
    let mut conn = crate::admin::media::tests::connect(&config).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(state))
        .execute(&mut conn)
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    // The routes are compared here, not the limits: a busy machine ends no call.
    let manifest = crate::extensions::tests::wide_manifest();
    let name = hyscribe_testkit::saves::name();
    let (site, cookies, plugins) = served_with(name, open().await, dir.path(), &manifest).await;
    let recorder = std::sync::Arc::new(crate::mail::tests::Recorder::default());
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let (site, _) = site.with_mail(&Default::default(), recorder.clone());
    let site = std::sync::Arc::new(site);
    let folder = plugins.path().join("hyscribe-test");
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let rest_nonce = session_nonce(&site, &cookies, "wp_rest").await;
    // The nonce sent and the next tick's: a response carries that one once
    // the tick begins mid-run while the nonce sent still verifies.
    let masks = crate::rest::tests::sent_nonces(&site, 1, &cookies, &rest_nonce).await;
    let golden = include_str!("../../../../../hyscribe-rest/tests/golden/extension.tsv");
    // PHP's critical error for a JSON request, without the PHP error it adds.
    let error = r#"{"code":"internal_server_error","message":"<p>There has been a critical error on this website.<\/p><p><a href=\"https:\/\/wordpress.org\/documentation\/article\/faq-troubleshooting\/\">Learn more about troubleshooting WordPress.<\/a><\/p>","data":{"status":500"#;
    let mut seen = 0;
    for case in hyscribe_testkit::rest_cases(golden) {
        if case.flag("pretty") || basics(&case) {
            continue;
        }
        let visitor = case.who == "visitor";
        if !visitor {
            crate::admin::media::tests::as_role(&config, &case.who).await;
        }
        let mut request = axum::http::Request::builder()
            .method(case.method.as_str())
            .uri(&case.target)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
        if !visitor {
            request = request
                .header(axum::http::header::COOKIE, &cookies)
                .header("x-wp-nonce", &rest_nonce);
        }
        if case.flag("origin") {
            request = request.header("origin", "http://example.test");
        }
        let headers = [
            ("json", "content-type", "application/json"),
            ("form", "content-type", "application/x-www-form-urlencoded"),
            ("json", "content-type", "application/json"),
            (
                "multipart",
                "content-type",
                "multipart/form-data; boundary=B",
            ),
            ("agent", "user-agent", "HyScribe-Test/1.0"),
            ("referer", "referer", "http://127.0.0.1:8081/?p=1"),
        ];
        for (flag, name, value) in headers {
            if case.flag(flag) {
                request = request.header(name, value);
            }
        }
        let body = axum::body::Body::from(case.sent.clone());
        let response =
            tower::ServiceExt::oneshot(crate::live(site.clone()), request.body(body).unwrap());
        let response = response.await.unwrap();
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        assert_eq!(response.status().as_u16(), case.status, "{what}");
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(name, value)| {
                let value = crate::rest::tests::unnonced(value.to_str().unwrap(), &masks);
                (name.to_string(), value)
            })
            .collect();
        let php = own_headers(&case);
        assert_eq!(hyscribe_testkit::rest_headers(&headers), php, "{what}");
        let ours = page_of(response).await;
        let php = String::from_utf8(case.body.clone()).unwrap();
        if case.status == 500 && case.flag("json") {
            assert!(php.starts_with(error), "{php}");
            assert_eq!(
                ours,
                format!("{error}}},\"additional_errors\":[]}}"),
                "{what}"
            );
        } else if !crate::rest::tests::listed_like(&php, &ours) {
            // A namespace index lists the routes served only.
            assert_eq!(ours, php, "{what}");
        }
        // A trap is counted, toward disabling the extension in the
        // administrator's requests only: activated again, so it keeps running.
        if case.status == 500 {
            let counts = case.who == "administrator";
            let kept = |name: &str| folder.join(name).exists();
            assert_eq!(kept(hyscribe_ext::faults::FILE), counts, "{what}");
            assert_eq!(kept(hyscribe_ext::faults::VISITORS), !counts, "{what}");
            crate::admin::media::tests::as_role(&config, "administrator").await;
            for action in ["deactivate", "activate"] {
                let nonce = format!("{action}-plugin_{FILE}");
                let nonce = session_nonce(&site, &cookies, &nonce).await;
                let uri = format!(
                    "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
                );
                assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
            }
        }
        seen += 1;
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, 6 * 80);
    let mut write = writer.begin().await.unwrap();
    let saved = write.option_value("ext").await.unwrap();
    assert_eq!(saved.as_deref(), Some(&b"Saved"[..]));
    // `wp_mail()`'s lists, joined as it splits its text arguments.
    let mail = hyscribe_mail::Mail {
        to: b"a@example.test,Bee <b@example.test>".to_vec(),
        subject: b"Hello".to_vec(),
        message: b"Hi there".to_vec(),
        headers: b"Cc: c@example.test\nReply-To: r@example.test\n".to_vec(),
        attachments: Vec::new(),
    };
    assert_eq!(recorder.taken(), vec![mail; 6]);
    // `_locale=user` asks for the user's own locale, a visitor's the site's.
    let context = "/?rest_route=/ext/v1/context";
    for locale in ["", "&_locale=user", "&_locale=x"] {
        let asked = live(&site, &format!("{context}{locale}"), "").await;
        assert_eq!(asked.status(), 200, "{locale}");
    }
    // An `Err` the callback returns answers as a trap does, in JSON and as a
    // page.
    let mut write = writer.begin().await.unwrap();
    let fails = Value::String(b"page-fails".to_vec());
    update_option(&mut write, "ext_hooks", &fails, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let fatal = hyscribe_testkit::rest_cases(golden)
        .into_iter()
        .find(|case| {
            case.who == "visitor"
                && case.method == "GET"
                && case.target == "/?rest_route=/ext/v1/trap"
        })
        .unwrap();
    let json = axum::http::Request::builder()
        .uri(context)
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .header(axum::http::header::ACCEPT, "application/json")
        .body(axum::body::Body::empty())
        .unwrap();
    let asked = tower::ServiceExt::oneshot(crate::live(site.clone()), json)
        .await
        .unwrap();
    assert_eq!(asked.status(), 500);
    assert_eq!(
        asked.headers()[axum::http::header::CONTENT_TYPE]
            .to_str()
            .unwrap(),
        "application/json; charset=UTF-8"
    );
    assert_eq!(
        page_of(asked).await,
        format!("{error}}},\"additional_errors\":[]}}"),
        "an Err answered to a JSON request"
    );
    let page = live(&site, context, "").await;
    assert_eq!(page.status(), 500);
    assert_eq!(
        page.headers()[axum::http::header::CONTENT_TYPE]
            .to_str()
            .unwrap(),
        "text/html; charset=UTF-8"
    );
    assert_eq!(
        page_of(page).await,
        String::from_utf8(fatal.body).unwrap(),
        "an Err answered to a browser"
    );
}

/// PHP's headers for `case`, with the `nocache_headers()` HyScribe adds
/// where the extension read the client's address or a cookie.
fn own_headers(case: &hyscribe_testkit::RestCase) -> Vec<String> {
    let mut php = case.headers.clone();
    let reads = [
        "/ext/v1/form",
        "/ext/v1/basics/request",
        "/ext/store/whoami",
    ];
    let reads = reads.iter().any(|route| case.target.contains(route));
    if reads && !php.iter().any(|line| line.starts_with("cache-control")) {
        php.extend(headers::NOCACHE.map(String::from));
    }
    php.sort();
    php
}

/// Whether `case` is of SDK 0.8's basics: its REST groups and its Ajax
/// actions, which answer for each role's own user.
fn basics(case: &hyscribe_testkit::RestCase) -> bool {
    case.target.contains("/ext/v1/basics/") || case.target.contains("/admin-ajax.php")
}

/// `case` as user `user` logs in with `cookies`, sending their `nonce`, as
/// the oracle was asked: PHP's status, headers and body, the site's URLs
/// under hs-admin's and the login screen's paths, its uploads folder in
/// `dir`. Headers mask the nonce sent and the next tick's, which a response
/// carries once that tick begins mid-run.
async fn basics_are_php_s(
    site: &std::sync::Arc<crate::Site>,
    case: &hyscribe_testkit::RestCase,
    (user, cookies, nonce): (u64, &str, &str),
    dir: &Path,
) {
    let masks = match nonce.is_empty() {
        true => Vec::new(),
        false => crate::rest::tests::sent_nonces(site, user, cookies, nonce).await,
    };
    // hs-admin answers `admin-ajax.php` under its own path.
    let target = case.target.replace("%nonce%", nonce);
    let target = target.replace("/wp-admin/admin-ajax.php", "/hs-admin/admin-ajax");
    let mut request = axum::http::Request::builder()
        .method(case.method.as_str())
        .uri(&target)
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
    if !cookies.is_empty() {
        request = request
            .header(axum::http::header::COOKIE, cookies)
            .header("x-wp-nonce", nonce);
    }
    let flags = [
        ("form", "content-type", "application/x-www-form-urlencoded"),
        ("json", "content-type", "application/json"),
        (
            "cookie",
            "cookie",
            "ext_pref=dark%20blue; ext_c_1=it%27s; wp-settings-1=x",
        ),
    ];
    for (flag, name, value) in flags {
        if case.flag(flag) {
            request = request.header(name, value);
        }
    }
    let body = axum::body::Body::from(case.sent.clone());
    let response =
        tower::ServiceExt::oneshot(crate::live(site.clone()), request.body(body).unwrap());
    let response = response.await.unwrap();
    let what = format!("{} {} {}", case.who, case.method, case.target);
    assert_eq!(response.status().as_u16(), case.status, "{what}");
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            let value = crate::rest::tests::unnonced(value.to_str().unwrap(), &masks);
            (name.to_string(), value)
        })
        .collect();
    let php = own_headers(case);
    assert_eq!(hyscribe_testkit::rest_headers(&headers), php, "{what}");
    let php = hyscribe_testkit::hs_admin_page(&String::from_utf8(case.body.clone()).unwrap());
    let uploads = dir
        .join("uploads")
        .display()
        .to_string()
        .replace('/', "\\/");
    let php = php.replace("\\/var\\/www\\/html\\/wp-content\\/uploads", &uploads);
    assert_eq!(crate::admin::tests::page_of(response).await, php, "{what}");
}

/// What the user-meta route answers for a user hidden from the reader.
const NO_VALUES: &str = r#"{"values":[]}"#;

/// `target` of the REST API as the user `cookies` and `nonce` log in, or a
/// visitor without them: the body.
async fn rest_body(
    site: &std::sync::Arc<crate::Site>,
    target: &str,
    (cookies, nonce): (&str, &str),
) -> String {
    let mut request = axum::http::Request::builder()
        .uri(target)
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
    if !cookies.is_empty() {
        request = request
            .header(axum::http::header::COOKIE, cookies)
            .header("x-wp-nonce", nonce);
    }
    let request = request.body(axum::body::Body::empty()).unwrap();
    let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request);
    let response = response.await.unwrap();
    assert_eq!(response.status(), 200, "{target}");
    crate::admin::tests::page_of(response).await
}

/// An extension's post types on `wp/v2/ext-tickets` over the real site: a
/// user without the type's capabilities (an author) is refused a draft, a
/// private and a trashed ticket item by item, in the view and edit contexts,
/// and the comments of each, as PHP refuses them (`reference/rest/own-posts.list`);
/// a visitor is told to log in, and the administrator reads them.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_unread_tickets_are_refused_over_the_real_site() {
    use crate::admin::tests::{SAVES, nonce_of, session_nonce};
    use crate::tests::private_views;
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let posts = include_str!("../../../../../../reference/rest/own-posts.sql");
    let posts = posts.split("\n-- cleanup\n").next().unwrap();
    // The administrator holds the tickets' capabilities in its role, as
    // the host reads them (the stand-in extension's filter is not run).
    let caps = crate::admin::saves::tests::types::TICKET_CAPS;
    let held: String = caps
        .iter()
        .map(|cap| format!("s:{}:\"{cap}\";b:1;", cap.len()))
        .collect();
    let held = format!("a:{}:{{s:13:\"administrator\";b:1;{held}}}", caps.len() + 1);
    let grant = format!(
        "UPDATE wp_usermeta SET meta_value = '{held}' WHERE user_id = 1 AND meta_key = 'wp_capabilities';"
    );
    let sql = [
        include_str!("../../../../../../reference/rest/users.sql"),
        grant.as_str(),
        posts,
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_screens', 'terms', 'off');",
    ]
    .join("\n");
    let mut conn = crate::admin::media::tests::connect(&config).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&mut conn)
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &admin, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &admin).await.status(), 302);
    let (site, _) =
        crate::admin::tests::logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let site = site
        .with_extensions(plugins.path(), plugins.path())
        .with_writer(open().await);
    let site = std::sync::Arc::new(site);
    let editor = private_views::logged_in(&site, "editor").await;
    let editor_nonce = nonce_of(&site, &editor, 701, "wp_rest").await;
    let author = private_views::logged_in(&site, "author").await;
    let author_nonce = nonce_of(&site, &author, 702, "wp_rest").await;
    let admin_nonce = nonce_of(&site, &admin, 1, "wp_rest").await;
    let ask = async |target: &str, cookies: &str, nonce: &str| {
        let mut request = axum::http::Request::builder()
            .uri(target)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
        if !cookies.is_empty() {
            request = request
                .header(axum::http::header::COOKIE, cookies)
                .header("x-wp-nonce", nonce);
        }
        let request = request.body(axum::body::Body::empty()).unwrap();
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request)
            .await
            .unwrap();
        let status = response.status().as_u16();
        (status, crate::admin::tests::page_of(response).await)
    };
    for id in [9802, 9803, 9804] {
        for query in ["", "&context=edit"] {
            let target = format!("/?rest_route=/wp/v2/ext-tickets/{id}{query}");
            let (status, body) = ask(&target, "", "").await;
            assert_eq!(status, 401, "visitor {target}");
            assert!(body.contains("rest_forbidden"), "{body}");
            // An editor can edit others' posts, but not these without the
            // capabilities of their type.
            for (who, cookies, nonce) in [
                ("author", &author, &author_nonce),
                ("editor", &editor, &editor_nonce),
            ] {
                let (status, body) = ask(&target, cookies, nonce).await;
                assert_eq!(status, 403, "{who} {target}");
                assert!(body.contains("rest_forbidden"), "{body}");
                assert!(!body.contains("\"title\""), "{body}");
            }
            let (status, body) = ask(&target, &admin, &admin_nonce).await;
            assert_eq!(status, 200, "administrator {target}: {body}");
        }
    }
    // The meta the extension registered for its type, as PHP shows it,
    // to a visitor of a published ticket and in edit context.
    let meta = r#""meta":{"ext_priority":"high","ext_labels":["a","b"],"ext_count":7,"_ext_secret":"s","footnotes":""}"#;
    for (cookies, nonce, query) in [
        ("", "", ""),
        (admin.as_str(), admin_nonce.as_str(), "&context=edit"),
    ] {
        let target = format!("/?rest_route=/wp/v2/ext-tickets/9801{query}");
        let (status, body) = ask(&target, cookies, nonce).await;
        assert_eq!(status, 200, "{target}");
        assert!(body.contains(meta), "{body}");
    }
    let target = "/?rest_route=/wp/v2/comments&post=9802";
    let (status, body) = ask(target, &author, &author_nonce).await;
    assert_eq!(status, 403, "{body}");
    assert!(body.contains("rest_cannot_read_post"), "{body}");
    let (status, body) = ask("/?rest_route=/wp/v2/comments/9802", &author, &author_nonce).await;
    assert_eq!(status, 403, "{body}");
    assert!(body.contains("rest_cannot_read"), "{body}");
    let (status, body) = ask("/?rest_route=/wp/v2/comments/9802", &admin, &admin_nonce).await;
    assert_eq!(status, 200, "{body}");
}

/// The `meta` interface reads users' meta as the `[users]` reads show users
/// (ADR 0022, 2026-12-01), each role logged in as its own user of
/// `reference/rest/users.sql`: PHP's answer (`reference/rest/extension.list`)
/// where the reader may see the user (an author of published posts, their
/// own meta, any user's for an administrator, who may list users) and no
/// values where the site hides the user, which PHP, with no such rule, never
/// does. Then the same on hs-admin screens and on the front end, where no
/// one may list users, while `ext_hooks` is `usermeta`, and with author
/// archives on or the public users list off.
#[tokio::test(flavor = "multi_thread")]
async fn user_meta_follows_the_visitor_rule() {
    use crate::admin::tests::{SAVES, logged_in, nonce_of, page_of, session_nonce};
    use crate::tests::private_views;
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let users = include_str!("../../../../../../reference/rest/users.sql");
    let state = include_str!("../../../../../../reference/rest/extension.sql");
    let state = state.split("\n-- cleanup\n").next().unwrap();
    let mut conn = crate::admin::media::tests::connect(&config).await;
    for sql in [users, state] {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    hyscribe_db::cache::flush(&config);
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &admin, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &admin).await.status(), 302);
    let variant = async |author_archives: bool, public_users: bool| {
        let (site, _) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
        let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
        let site = site
            .with_extensions(plugins.path(), plugins.path())
            .with_writer(open().await)
            .with_author_archives(author_archives)
            .with_public_users(public_users)
            .with_uploads(crate::Uploads::new(
                dir.path().join("uploads"),
                1,
                hyscribe_config::ImageLimits::default(),
            ));
        std::sync::Arc::new(site)
    };
    let site = variant(false, true).await;
    let mut who = std::collections::BTreeMap::new();
    who.insert("visitor", (0, String::new(), String::new()));
    let roles = [
        ("administrator", "admin", 1),
        ("editor", "editor", 701),
        ("author", "author", 702),
        ("contributor", "contributor", 703),
        ("subscriber", "subscriber", 704),
    ];
    for (role, login, user) in roles {
        let cookies = match user {
            1 => admin.clone(),
            _ => private_views::logged_in(&site, login).await,
        };
        let nonce = nonce_of(&site, &cookies, user, "wp_rest").await;
        who.insert(role, (user, cookies, nonce));
    }
    let golden = include_str!("../../../../../hyscribe-rest/tests/golden/extension.tsv");
    let cases = hyscribe_testkit::rest_cases(golden);
    let replayed = cases.iter().filter(|case| basics(case));
    let mut count = 0;
    for case in replayed {
        let (user, cookies, nonce) = &who[case.who.as_str()];
        basics_are_php_s(&site, case, (*user, cookies, nonce), dir.path()).await;
        count += 1;
    }
    assert_eq!(count, 6 * 12 + 1 + 28);
    let cases: Vec<_> = cases
        .iter()
        .filter(|case| case.target.contains("/ext/v1/user-meta/"))
        .collect();
    assert_eq!(cases.len(), 6 * 3);
    let php = |id: u64| {
        let found = cases
            .iter()
            .find(|case| case.target.ends_with(&format!("/{id}")));
        String::from_utf8(found.unwrap().body.clone()).unwrap()
    };
    for case in &cases {
        let id: u64 = case.target.rsplit('/').next().unwrap().parse().unwrap();
        let (user, cookies, nonce) = &who[case.who.as_str()];
        let shown = id == 1 || case.who == "administrator" || *user == id;
        let answer = String::from_utf8(case.body.clone()).unwrap();
        // PHP has no visitor rule: it answers every user's values.
        assert_ne!(answer, NO_VALUES);
        let expected = if shown { answer } else { NO_VALUES.into() };
        let ours = rest_body(&site, &case.target, (cookies, nonce)).await;
        assert_eq!(ours, expected, "{} {}", case.who, case.target);
    }
    let ask = async |site: &std::sync::Arc<crate::Site>, id: u64, role: &str| {
        let (_, cookies, nonce) = &who[role];
        let target = format!("/?rest_route=/ext/v1/user-meta/{id}");
        rest_body(site, &target, (cookies, nonce)).await
    };
    // Author archives show every user; with the users list off too, a
    // visitor sees none, an administrator still every one.
    let archives = variant(true, true).await;
    assert_eq!(ask(&archives, 701, "visitor").await, php(701));
    let closed = variant(false, false).await;
    assert_eq!(ask(&closed, 1, "visitor").await, NO_VALUES);
    assert_eq!(ask(&closed, 701, "administrator").await, php(701));
    assert_eq!(ask(&closed, 704, "subscriber").await, php(704));
    assert_eq!(ask(&closed, 701, "subscriber").await, NO_VALUES);
    let mut write = writer.begin().await.unwrap();
    let usermeta = Value::String(b"usermeta".to_vec());
    update_option(&mut write, "ext_hooks", &usermeta, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let screens = [
        ("administrator", "1-1-701-1-704-2"),
        ("editor", "1-1-701-1-704-0"),
        ("subscriber", "1-1-701-0-704-2"),
    ];
    for (role, bios) in screens {
        let page = page_of(live(&site, "/hs-admin/", &who[role].1).await).await;
        let span = format!("<span id=\"ext-bios\">{bios}</span>");
        assert!(page.contains(&span), "{role}");
    }
    let pages = [
        ("visitor", "1-1-701-0-704-0"),
        ("administrator", "1-1-701-0-704-0"),
        ("subscriber", "1-1-701-0-704-2"),
    ];
    for (role, bios) in pages {
        let page = page_of(live(&site, "/", &who[role].1).await).await;
        assert!(
            body_tag(&page).contains(&format!("ext-bios-{bios}")),
            "{role}"
        );
    }
    // A core action, which no extension answers, goes on as it does
    // without them.
    // The test extension hooks `wp_ajax_heartbeat` too; core's goes first.
    for (cookies, status) in [("", 200), (who["administrator"].1.as_str(), 400)] {
        let core = live(&site, "/hs-admin/admin-ajax?action=heartbeat", cookies).await;
        assert_eq!(core.status().as_u16(), status);
    }
    // No action, or one that is not UTF-8, is no extension's: refused as
    // an action that is not registered.
    for target in ["/hs-admin/admin-ajax", "/hs-admin/admin-ajax?action=%FF"] {
        for cookies in ["", who["administrator"].1.as_str()] {
            let refused = live(&site, target, cookies).await;
            assert_eq!(refused.status().as_u16(), 400, "{target}");
        }
    }
}

/// ADR 0025's row scopes over the fixture: a statement over `options`,
/// `postmeta` or `usermeta` reads exactly the values `options.get` and
/// `meta.get` answer under the same grants, as each role and a visitor;
/// none where the grant or the visitor rule refuses, a secret never, a key
/// equal to a granted one but for its case never. `users` reads the users
/// the visitor rule shows the reader.
#[tokio::test(flavor = "multi_thread")]
async fn scoped_reads_answer_as_the_interfaces() {
    use crate::admin::tests::{SAVES, logged_in, nonce_of, session_nonce};
    use crate::tests::private_views;
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let users = include_str!("../../../../../../reference/rest/users.sql");
    let state = include_str!("../../../../../../reference/rest/extension.sql");
    let state = state.split("\n-- cleanup\n").next().unwrap();
    raw_sql(&config, users).await;
    raw_sql(&config, state).await;
    raw_sql(
        &config,
        "INSERT INTO wp_postmeta VALUES (9807,9801,'_EXT_HASH','upper'),(9808,9801,'_ext_hash','again'); \
         INSERT INTO wp_usermeta VALUES (9805,1,'_ext_capabilities','a:0:{}'),(9806,1,'_ext_user_level','10'),\
         (9807,1,'session_tokens','a:0:{}'),(9808,702,'_ext_bio','An author.'); \
         INSERT INTO wp_options (option_name, option_value) VALUES ('ext', 'one')",
    )
    .await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &admin, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &admin).await.status(), 302);
    let (site, _) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let site = std::sync::Arc::new(
        site.with_extensions(plugins.path(), plugins.path())
            .with_writer(open().await)
            .with_author_archives(false)
            .with_public_users(true),
    );
    let mut who = vec![("visitor", 0, String::new(), String::new())];
    for (role, login, user) in [
        ("administrator", "admin", 1),
        ("editor", "editor", 701),
        ("author", "author", 702),
        ("subscriber", "subscriber", 704),
    ] {
        let cookies = match user {
            1 => admin.clone(),
            _ => private_views::logged_in(&site, login).await,
        };
        let nonce = nonce_of(&site, &cookies, user, "wp_rest").await;
        who.push((role, user, cookies, nonce));
    }
    let cases = [
        "kind=option&id=0&key=blogname",
        "kind=option&id=0&key=ext",
        "kind=option&id=0&key=admin_email",
        "kind=option&id=0&key=secret_key",
        "kind=option&id=0&key=wp_user_roles",
        "kind=post&id=9801&key=_ext_hash",
        "kind=post&id=9802&key=_ext_hash",
        "kind=post&id=1&key=_ext_note",
        "kind=post&id=9804&key=_wp_trash_meta_status",
        "kind=user&id=1&key=_ext_bio",
        "kind=user&id=701&key=_ext_bio",
        "kind=user&id=702&key=_ext_bio",
        "kind=user&id=704&key=_ext_bio",
        "kind=user&id=1&key=_ext_capabilities",
        "kind=user&id=1&key=_ext_user_level",
        "kind=user&id=1&key=session_tokens",
        "kind=user&id=701&key=wp_capabilities",
    ];
    let every = rows_of(&config, "SELECT ID FROM wp_users ORDER BY ID").await;
    let every: Vec<String> = every.into_iter().filter_map(|row| row[0].clone()).collect();
    let quoted = |ids: &[String]| {
        let ids: Vec<String> = ids.iter().map(|id| format!("\"{id}\"")).collect();
        ids.join(",")
    };
    let mut answered = std::collections::BTreeMap::new();
    for (role, user, cookies, nonce) in &who {
        for case in cases {
            let target = format!("/?rest_route=/ext/v1/query/scoped&{case}");
            let body = rest_body(&site, &target, (cookies, nonce)).await;
            let api = body.strip_prefix("{\"api\":").unwrap_or_default();
            let (api, sql) = api.split_once(",\"sql\":").unwrap_or_default();
            let (sql, error) = sql.split_once(",\"error\":").unwrap_or_default();
            assert_eq!((api, error), (sql, "\"\"}"), "{role} {case}: {body}");
            answered.insert((*role, case), sql.to_string());
        }
        // The authors of published posts and the reader; every user for one
        // who may list them.
        let target = "/?rest_route=/ext/v1/query/scoped&kind=users";
        let body = rest_body(&site, target, (cookies, nonce)).await;
        let ids: Vec<String> = match (*role, *user) {
            ("administrator", _) => every.clone(),
            (_, 0) => vec!["1".into()],
            (_, user) => vec!["1".into(), user.to_string()],
        };
        assert_eq!(
            body,
            format!("{{\"api\":[],\"sql\":[{}],\"error\":\"\"}}", quoted(&ids)),
            "{role}"
        );
    }
    // Not vacuous: values read where granted and shown, none elsewhere.
    let read = |role: &'static str, case: &'static str| answered[&(role, case)].clone();
    assert_eq!(read("visitor", "kind=option&id=0&key=ext"), r#"["one"]"#);
    assert_eq!(
        read("visitor", "kind=option&id=0&key=blogname"),
        r#"["HyScribe Default Install"]"#
    );
    assert_eq!(
        read("visitor", "kind=post&id=9801&key=_ext_hash"),
        r#"["abc123def","again"]"#
    );
    assert_eq!(
        read("visitor", "kind=user&id=1&key=_ext_bio"),
        r#"["The administrator."]"#
    );
    assert_eq!(read("visitor", "kind=user&id=704&key=_ext_bio"), "[]");
    assert_eq!(
        read("subscriber", "kind=user&id=704&key=_ext_bio"),
        r#"["A subscriber.","Twice."]"#
    );
    assert_eq!(
        read("administrator", "kind=user&id=702&key=_ext_bio"),
        r#"["An author."]"#
    );
    assert_eq!(read("editor", "kind=user&id=702&key=_ext_bio"), "[]");
    for role in ["visitor", "administrator"] {
        for secret in [
            "kind=option&id=0&key=secret_key",
            "kind=user&id=1&key=_ext_capabilities",
            "kind=user&id=1&key=session_tokens",
        ] {
            assert_eq!(read(role, secret), "[]", "{role} {secret}");
        }
    }
}

/// The rows of `golden` (state, `ext_reads` group, PHP's body or its SHA-256)
/// answered by the test extension, and the answers to `hidden`'s groups after.
async fn replayed_reads(
    config: &hyscribe_config::Database,
    golden: (&str, &[&str]),
    hashed: bool,
    hidden: &[&str],
) -> (usize, Vec<String>) {
    let (golden, states) = golden;
    use crate::admin::tests::{page_of, session_nonce};
    use sha2::{Digest, Sha256};
    let open = async || {
        Writer::open(config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    // The shop's catalog is on before the extension starts, as it reads it then.
    if states.contains(&"catalog") {
        let mut write = writer.begin().await.unwrap();
        let on = Value::String(b"1".to_vec());
        update_option(&mut write, "ext_catalog", &on, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut seen = 0;
    for state in states {
        if *state == "pretty" {
            let mut write = writer.begin().await.unwrap();
            let structure = Value::String(b"/%postname%/".to_vec());
            update_option(&mut write, "permalink_structure", &structure, None)
                .await
                .unwrap();
            write.commit().await.unwrap();
        }
        let rows = golden
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>());
        for row in rows.filter(|row| row[0] == *state) {
            let response = live(&site, &format!("/?ext_reads={}", row[1]), "").await;
            let what = format!("{state} {}", row[1]);
            assert_eq!(response.status(), 200, "{what}");
            let page = page_of(response).await;
            if hashed {
                let hash: String = Sha256::digest(page.as_bytes())
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                assert_eq!(hash, row[2], "{what}");
            } else {
                let php = String::from_utf8(hyscribe_testkit::unhex(row[2])).unwrap();
                assert!(
                    page == php,
                    "{what}: {}",
                    crate::tests::first_difference(&php, &page)
                );
            }
            seen += 1;
        }
    }
    let mut refused = Vec::new();
    for group in hidden {
        let response = live(&site, &format!("/?ext_reads={group}"), "").await;
        refused.push(page_of(response).await);
    }
    (seen, refused)
}

/// The test extension's links and reads of posts, terms and users are
/// those of the plugin it stands in for in PHP
/// (`reference/reads/golden.sh`), with plain and with pretty permalinks.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_links_and_reads_are_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = crate::extensions::tests::reads_content().await;
    let golden = include_str!("../../../../tests/golden/extension-reads.tsv");
    let ties = match hyscribe_testkit::mysql() {
        true => include_str!("../../../../tests/golden/extension-reads-mysql.tsv"),
        false => "",
    };
    // MySQL's own line of a state and group stands in for the shared one.
    let own = |line: &&str| {
        let (named, _) = line.rsplit_once('\t').unwrap();
        ties.lines().find(|tie| tie.starts_with(named))
    };
    let golden: Vec<&str> = golden
        .lines()
        .map(|line| own(&line).unwrap_or(line))
        .collect();
    let golden = &golden.join("\n");
    let states = ["plain", "pretty"];
    assert_eq!(
        replayed_reads(&config, (golden, &states), false, &[])
            .await
            .0,
        20
    );
}

/// The test extension reads the taxonomies of a shop's catalog, which it
/// registers while `ext_catalog` is set, as PHP does, and what it is not
/// to read it is told as nothing (no PHP counterpart for the refusals: PHP
/// answers every question, a host refuses an extension what its manifest
/// does not name).
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_catalog_taxonomies_are_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = crate::extensions::tests::reads_content().await;
    let golden = include_str!("../../../../tests/golden/extension-reads.tsv");
    let (seen, refused) = replayed_reads(
        &config,
        (golden, &["catalog"]),
        false,
        &["taxonomies-private", "capabilities-hidden", "types-private"],
    )
    .await;
    assert_eq!(seen, 2);
    // `nav_menu` is no taxonomy the manifest names, and `nope` is none: PHP
    // says the one exists and the other does not, and the host refuses each
    // read of either alike, so no answer shows which taxonomies a site has.
    let denied = |what: &str| format!("Err(SdkError::Denied(\"{what}\"))");
    let not_named =
        |name: &str| format!("taxonomy {name} is not in the manifest's [taxonomies] read");
    let want: String = [
        ("exists", "nav_menu"),
        ("object", "nav_menu"),
        ("by_slug", "nav_menu"),
        ("terms", "nav_menu"),
        ("none_exists", "nope"),
        ("none_object", "nope"),
        ("none_by_slug", "nope"),
    ]
    .iter()
    .map(|(name, taxonomy)| format!("{name}={}\n", denied(&not_named(taxonomy))))
    .collect();
    assert_eq!(refused[0], want);
    // Posts a visitor does not see: PHP lets the administrator edit a draft
    // and read a private post, an extension is told no such post is there.
    assert_eq!(refused[1], "draft=false\nprivate=false\nown_secret=false\n");
    // Nor does a type's answer: `nav_menu_item` is no type the manifest
    // names and `nope` is none, which the host refuses alike.
    let not_named = r#"Err(SdkError::Failed("the post's type is not in the manifest"))"#;
    assert_eq!(refused[2], format!("nav={not_named}\nnone={not_named}\n"));
}

/// The requests of `reference/main-query/singular.list` as PHP answers
/// them: the status, the posts listed, what the hooks saw and the page.
async fn singular_golden(writer: &Writer, site: &Arc<crate::Site>) {
    use crate::admin::tests::page_of;
    let golden = include_str!("../../../../tests/golden/main-query-singular.tsv");
    let mut seen = 0;
    for row in golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
    {
        let mut write = writer.begin().await.unwrap();
        let state = Value::String(row[0].as_bytes().to_vec());
        update_option(&mut write, "ext_catalog", &state, None)
            .await
            .unwrap();
        delete_option(&mut write, "ext_vars").await.unwrap();
        write.commit().await.unwrap();
        let response = live(site, row[1], "").await;
        let what = format!("{} {}", row[0], row[1]);
        assert_eq!(response.status().as_str(), row[2], "{what}");
        let page = page_of(response).await;
        assert_eq!(crate::tests::listed_ids(row[1], &page), row[3], "{what}");
        if row[0] == "vars" {
            let mut write = writer.begin().await.unwrap();
            let got = hyscribe_write::options::get_option(&mut write, "ext_vars").await;
            let got = String::from_utf8(got.unwrap().to_php_string()).unwrap();
            drop(write);
            assert_eq!(got, row[5], "{what}");
        }
        let php = String::from_utf8(hyscribe_testkit::unhex(row[4])).unwrap();
        let php = crate::tests::as_hyscribe(php);
        assert!(
            page == php,
            "{what}: {}",
            crate::tests::first_difference(&php, &page)
        );
        seen += 1;
    }
    assert_eq!(seen, 34);
}

async fn singular_reads_without_hooks(site: &Arc<crate::Site>) {
    use std::collections::HashMap;

    let _cache = hyscribe_testkit::cache::on(&site.db).await;
    let vars = HashMap::from([("pagename".into(), "sample-page".into())]);
    let found = crate::by_slug(site, None, &vars, None, None).await.unwrap();
    assert!(matches!(
        found,
        Some(crate::Slug::Post(("pagename", 2, "page"), _))
    ));

    let vars = HashMap::from([("name".into(), "item-a".into())]);
    let post = site.db.post_by_name("item-a").await.unwrap().unwrap();
    let hits = site.db.cache_stats().hits;
    let found = crate::by_slug(site, None, &vars, None, None).await.unwrap();
    assert!(matches!(found, Some(crate::Slug::Post(("name", id, "post"), _)) if id == post.id));
    assert_eq!(site.db.cache_stats().hits, hits + 1);

    // Without filters the failed lookup already answered get_post() for the redirect.
    let uri: axum::http::Uri = "/?p=99999&feed=rss2&error=404".parse().unwrap();
    let vars = HashMap::from([
        ("p".into(), "99999".into()),
        ("feed".into(), "rss2".into()),
        ("error".into(), "404".into()),
    ]);
    let hits = site.db.cache_stats().hits;
    let outcome = crate::found(site, (&uri, &uri), &vars, None, &mut None)
        .await
        .unwrap();
    assert!(matches!(outcome, crate::Outcome::Feed(page, _) if page.request.posts.is_empty()));
    assert_eq!(site.db.cache_stats().hits, hits);
}

/// The conditional tags before the lookup and on `template_redirect`, and
/// the filters of `reference/main-query/singular.list`.
async fn singular_queries(site: &Arc<crate::Site>, writer: &Writer, cookies: &str) {
    use crate::admin::tests::page_of;
    let options = async |pairs: &[(&str, &str)]| {
        let mut write = writer.begin().await.unwrap();
        for &(name, value) in pairs {
            let value = Value::String(value.as_bytes().to_vec());
            update_option(&mut write, name, &value, None).await.unwrap();
        }
        write.commit().await.unwrap();
    };
    let state = async |name: &str| options(&[("ext_catalog", name)]).await;
    state("vars").await;
    let single = r#""is_singular","is_single""#;
    let page = r#""is_singular","is_page""#;
    let attachment = r#""is_singular","is_single","is_attachment""#;
    let error = r#""is_404""#;
    let recorded = async |uri: &str, flags: &str| {
        let mut write = writer.begin().await.unwrap();
        delete_option(&mut write, "ext_vars").await.unwrap();
        write.commit().await.unwrap();
        let response = live(site, uri, "").await;
        assert!(!response.status().is_server_error(), "{uri}");
        let mut write = writer.begin().await.unwrap();
        let got = hyscribe_write::options::get_option(&mut write, "ext_vars").await;
        let got = String::from_utf8(got.unwrap().to_php_string()).unwrap();
        assert!(
            got.contains(&format!(r#""flags":[{flags}],"global":["#)),
            "{uri} {got}"
        );
        (got, response.status())
    };
    for (uri, flags, status) in [
        ("/?p=851", single, 200),
        ("/?name=item-a", single, 200),
        ("/?page_id=2", page, 200),
        ("/?pagename=sample-page", page, 200),
        ("/?attachment_id=870", attachment, 200),
        ("/?attachment=catalogue-photo", attachment, 200),
        ("/?subpost_id=870", attachment, 200),
        ("/?p=99999", single, 404),
        ("/?pagename=absent", page, 404),
        ("/?attachment_id=99999", attachment, 404),
        ("/?error=404", error, 404),
        ("/?p=-1", error, 200),
        ("/?post_type=ext_product&p=872", single, 200),
        // PHP sends a feed asked in another order to the link's own, as the
        // goldens of the feeds' redirects have it.
        (
            "/?p=851&feed=rss2",
            r#""is_feed","is_singular","is_single""#,
            301,
        ),
        (
            "/?feed=rss2&p=851",
            r#""is_feed","is_singular","is_single""#,
            200,
        ),
    ] {
        let (got, actual) = recorded(uri, flags).await;
        assert_eq!(actual, status, "{uri}");
        if uri == "/?subpost_id=870" {
            assert!(got.contains(r#""attachment_id":870"#), "{got}");
        }
        if uri == "/?p=-1" {
            assert!(got.contains(r#""p":0"#) && got.contains(r#""error":"404""#));
        }
    }
    let preview = live(site, "/?p=851&preview=true", "").await;
    assert_eq!(preview.status(), 301);
    assert_eq!(
        preview.headers()["location"],
        "http://127.0.0.1:8081/?p=851"
    );
    assert_eq!(live(site, "/?p=851&preview=0", "").await.status(), 200);
    let draft = "/?pagename=privacy-policy";
    assert_eq!(live(site, draft, "").await.status(), 404);
    assert_eq!(live(site, draft, cookies).await.status(), 200);
    let feed_error = r#""is_feed","is_404""#;
    recorded("/?name=item-a&error=404&feed=rss2", feed_error).await;
    for uri in [
        "/?p=-1&feed=rss2",
        "/?p%5B%5D=1&feed=rss2",
        "/?p=-1&name=item-a&feed=rss2",
        "/?p=-1&page_id=2&feed=rss2",
        "/?p%5B%5D=1&name=item-a&feed=rss2",
    ] {
        let (got, _) = recorded(uri, feed_error).await;
        assert!(got.contains(r#""p":0"#) && got.contains(r#""error":"404""#));
    }
    for uri in [
        "/?attachment_id=870&p=851",
        "/?attachment_id=870&page_id=2",
        "/?attachment=catalogue-photo&name=item-a",
        "/?subpost=catalogue-photo&page_id=2",
    ] {
        recorded(uri, attachment).await;
    }
    recorded("/?page_id=2&name=item-a", single).await;
    let (got, _) = recorded("/?page_id=2&name=%20", page).await;
    assert!(got.contains(r#""name":"""#), "{got}");
    recorded("/?page_id=2&p=851", single).await;
    for uri in [
        "/?post_type=ext_product&p=-1",
        "/?post_type=ext_product&error=404",
    ] {
        let (got, _) = recorded(uri, error).await;
        assert!(got.contains(r#""post_type":"ext_product""#), "{got}");
    }
    for (uri, flags) in [
        ("/?ext_product=book", single),
        ("/?ext_product=book&error=404", error),
        ("/?ext_product=book&error=404&feed=rss2", feed_error),
    ] {
        let (got, _) = recorded(uri, flags).await;
        for field in [
            r#""post_type":"ext_product""#,
            r#""name":"book""#,
            r#""ext_product":"book""#,
        ] {
            assert!(got.contains(field), "{uri} {got}");
        }
    }
    let (got, _) = recorded("/?p=851&ext_ctx=query&unset_var=no", single).await;
    assert!(got.contains(r#""ext_ctx":"query""#), "{got}");
    assert!(got.contains(r#""unset_var":"""#), "{got}");
    let (got, _) = recorded("/?ext_product=book&ext_product_tag=red", single).await;
    assert!(got.contains(r#""ext_product_tag":"red""#), "{got}");
    let (got, _) = recorded("/?ext_product=book&ext_product_tag=red+blue", single).await;
    assert!(got.contains(r#""ext_product_tag":"red+blue""#), "{got}");
    let (got, _) = recorded("/?ext_product=0&error=404", error).await;
    assert!(got.contains(r#""ext_product":"0""#), "{got}");
    assert!(got.contains(r#""post_type":"""#), "{got}");
    assert!(got.contains(r#""name":"""#), "{got}");
    for (mode, uri) in [
        ("vars", "/?p=99999&ext_ctx=query"),
        ("empty", "/?p=851&ext_ctx=query"),
    ] {
        state(mode).await;
        let context = page_of(live(site, uri, "").await).await;
        for tag in ["is_404=true", "is_singular=false", "is_single=false"] {
            assert!(context.lines().any(|line| line == tag), "{uri} {context}");
        }
    }
    for (mode, uri, status) in [
        ("vars", "/?pagename=absent/sample-page", 301),
        ("vars", "/?post_type=post&name=sample-page", 404),
        ("vars", "/?name=item-a&post_type=attachment", 404),
        ("vars", "/?name=hel&page=2", 404),
        ("vars", "/?name=hel&feed=rss2", 200),
        ("empty", "/?p=851", 404),
        ("empty", "/?page_id=2", 404),
        ("empty", "/?attachment_id=870", 404),
        ("empty", "/?post_type=ext_product&p=872", 301),
        ("empty", "/?ext_product=book", 404),
        ("only", "/?p=852", 200),
        ("only", "/?page_id=2", 200),
        ("only", "/?attachment_id=870", 200),
        ("only", "/?name=item-b", 301),
        ("only", "/?pagename=sample-page", 301),
        ("only", "/?p=871", 404),
        ("hide", "/?p=852", 200),
        ("terms", "/?p=852", 200),
        ("terms", "/?p=858", 404),
        ("filter", "/?p=851", 404),
        ("filter", "/?p=852", 200),
        ("dangling", "/?p=851", 404),
    ] {
        state(mode).await;
        let response = live(site, uri, "").await;
        assert_eq!(response.status(), status, "{mode} {uri}");
        if status == 404 {
            let body = page_of(response).await;
            assert!(!body.contains("Staff copy") && !body.contains("Item A words"));
        }
    }
    for (mode, id, expected) in [
        ("filter", 851, ""),
        ("filter", 852, "852"),
        ("dangling", 851, ""),
        ("hide", 852, ""),
        ("terms", 851, "851"),
        ("terms", 852, ""),
        ("terms", 858, ""),
        ("only", 852, "852"),
        ("empty", 851, "851"),
    ] {
        state(mode).await;
        let uri = format!("/?p={id}&feed=rss2&error=404");
        let response = live(site, &uri, "").await;
        assert_eq!(response.status(), 404, "{mode} {uri}");
        let body = page_of(response).await;
        assert!(body.contains("<rss"), "{mode} {uri}");
        assert_eq!(
            crate::tests::listed_ids(&uri, &body),
            expected,
            "{mode} {uri}"
        );
        if expected.is_empty() {
            assert!(!body.contains("<item>") && !body.contains("Item A"));
        }
    }
    state("only").await;
    for (uri, status, ids) in [
        ("/?feed=rss2&withcomments=1&error=404", 404, "851"),
        ("/?feed=rss2&withcomments=1&p=-1", 200, "851"),
        ("/?feed=rss2&withcomments=1&paged=2", 404, ""),
        ("/?feed=rss2&year=1999", 200, ""),
    ] {
        let response = live(site, uri, "").await;
        assert_eq!(response.status(), status, "{uri}");
        let body = page_of(response).await;
        assert!(
            body.contains("<rss") && !body.contains("Comments for"),
            "{uri}"
        );
        assert_eq!(crate::tests::listed_ids(uri, &body), ids, "{uri}");
    }
    let comments = live(site, "/?feed=rss2&withcomments=1", "").await;
    assert_eq!(comments.status(), 200);
    assert!(page_of(comments).await.contains("Comments for"));
    state("filter").await;
    let moved = live(site, "/?feed=rss2&p=851&error=404", "").await;
    assert_eq!(moved.status(), 301);
    assert_eq!(
        moved.headers()["location"],
        "http://127.0.0.1:8081/?p=851&feed=rss2&error=404"
    );
    state("empty").await;
    for (uri, to) in [("/?p=2", "/?page_id=2"), ("/?page_id=851", "/?p=851")] {
        let moved = live(site, uri, "").await;
        assert_eq!(moved.status(), 301, "{uri}");
        assert_eq!(
            moved.headers()["location"],
            format!("http://127.0.0.1:8081{to}")
        );
    }
    let hidden = live(site, "/?p=871&cat=", "").await;
    assert_eq!(hidden.status(), 404);
    assert!(!hidden.headers().contains_key("location"));
    let uri = "/?p=871&feed=rss2&error=404&cat=";
    let hidden = live(site, uri, "").await;
    assert_eq!(hidden.status(), 404);
    assert!(!hidden.headers().contains_key("location"));
    assert!(!page_of(hidden).await.contains("Staff copy"));
    state("only").await;
    let private = live(site, "/?p=871", cookies).await;
    assert_eq!(private.status(), 200);
    assert!(page_of(private).await.contains("Staff copy"));
    state("personal").await;
    for uri in [
        "/?p=851",
        "/?page_id=2",
        "/?attachment_id=870",
        "/?error=404",
    ] {
        let response = live(site, uri, "").await;
        let cacheable = response.extensions().get::<crate::page_cache::Cacheable>();
        assert!(cacheable.is_none(), "{uri}");
    }
    state("vars").await;
    options(&[("show_on_front", "page"), ("page_for_posts", "2")]).await;
    let (got, _) = recorded("/?page_id=2&year=2020", r#""is_home""#).await;
    assert!(got.contains(r#""page_id":2"#), "{got}");
    recorded("/?pagename=sample-page&year=2020", r#""is_home""#).await;
    let blog_feed = r#""is_home","is_feed""#;
    recorded("/?pagename=sample-page&feed=rss2", blog_feed).await;
    let uri = "/?pagename=sample-page&error=404&feed=rss2";
    let (_, status) = recorded(uri, feed_error).await;
    assert_eq!(status, 404);
    state("only").await;
    let response = live(site, uri, "").await;
    assert_eq!(response.status(), 404);
    assert_eq!(
        crate::tests::listed_ids(uri, &page_of(response).await),
        "851"
    );
    state("vars").await;
    options(&[("page_for_posts", "0"), ("page_on_front", "2")]).await;
    let front = r#""is_front_page","is_singular","is_page""#;
    recorded("/?pagename=sample-page", front).await;
    recorded("/?page_id=2", page).await;
    options(&[
        ("show_on_front", "posts"),
        ("page_on_front", "0"),
        ("permalink_structure", "/%postname%/"),
    ])
    .await;
    state("empty").await;
    for uri in [
        "/item-a/",
        "/sample-page/",
        "/ext-product/book/",
        "/item-a/?x=1",
    ] {
        let response = live(site, uri, "").await;
        assert_eq!(response.status(), 404, "{uri}");
        assert!(!response.headers().contains_key("location"), "{uri}");
    }
    for uri in ["/?p=851", "/item-a", "/item-a/?p=851"] {
        let moved = live(site, uri, "").await;
        assert_eq!(moved.status(), 301, "{uri}");
        assert_eq!(moved.headers()["location"], "http://127.0.0.1:8081/item-a/");
    }
    let paged = live(site, "/?name=hel&page=2", "").await;
    assert_eq!(paged.status(), 301);
    assert_eq!(
        paged.headers()["location"],
        "http://127.0.0.1:8081/hello-world/2/"
    );
    let private = live(site, "/?p=871", cookies).await;
    assert_eq!(private.status(), 301);
    assert_eq!(
        private.headers()["location"],
        "http://127.0.0.1:8081/staff-notes/"
    );
    state("only").await;
    for uri in ["/item-b/", "/sample-page/", "/ext-product/book/"] {
        let response = live(site, uri, "").await;
        assert_eq!(response.status(), 404, "{uri}");
        assert!(!response.headers().contains_key("location"), "{uri}");
    }
    assert_eq!(live(site, "/item-a/", "").await.status(), 200);
    options(&[("permalink_structure", "")]).await;
}

/// The test extension changes the main query through typed calls as the
/// plugin it stands in for changes it in PHP, its SQL included
/// (`reference/main-query/golden.sh`): the posts listed and the pages.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_main_query_changes_are_php_s() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let content = include_str!("../../../../../../reference/main-query/content.sql");
    let config = crate::extensions::tests::content_reads(content).await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let golden = include_str!("../../../../tests/golden/main-query.tsv");
    let mut seen = 0;
    for row in golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
    {
        let state = if row[0] == "-" { "" } else { row[0] };
        let mut write = writer.begin().await.unwrap();
        let value = Value::String(state.as_bytes().to_vec());
        update_option(&mut write, "ext_catalog", &value, None)
            .await
            .unwrap();
        // A state `sticky-<name>` is `<name>` with post 856 sticky.
        let sticky = match state.starts_with("sticky-") {
            true => vec![(Key::Int(0), Value::Int(856))],
            false => Vec::new(),
        };
        update_option(&mut write, "sticky_posts", &Value::Array(sticky), None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let response = live(&site, row[1], "").await;
        let what = format!("{} {}", row[0], row[1]);
        assert_eq!(response.status().as_str(), row[2], "{what}");
        let page = page_of(response).await;
        assert_eq!(crate::tests::listed_ids(row[1], &page), row[3], "{what}");
        // What `get()` answers and which conditional tags hold.
        if state == "vars" {
            let mut write = writer.begin().await.unwrap();
            let got = hyscribe_write::options::get_option(&mut write, "ext_vars").await;
            let got = String::from_utf8(got.unwrap().to_php_string()).unwrap();
            drop(write);
            assert_eq!(got, row[5], "{what}");
        }
        let php = String::from_utf8(hyscribe_testkit::unhex(row[4])).unwrap();
        let php = crate::tests::as_hyscribe(php);
        assert!(
            page == php,
            "{what}: {}",
            crate::tests::first_difference(&php, &page)
        );
        seen += 1;
    }
    assert_eq!(seen, 48);
    let extra = include_str!("../../../../../../reference/main-query/singular.sql");
    raw_sql(&config, extra).await;
    hyscribe_db::cache::flush(&config);
    singular_golden(&writer, &site).await;
    singular_reads_without_hooks(&site).await;
    singular_queries(&site, &writer, &cookies).await;
    // A var `WP_Query` reads that the site does not serve is refused.
    let mut write = writer.begin().await.unwrap();
    let probe = Value::String(b"probe".to_vec());
    update_option(&mut write, "ext_catalog", &probe, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert_eq!(live(&site, "/", "").await.status(), 200);
    let mut write = writer.begin().await.unwrap();
    let ran = hyscribe_write::options::get_option(&mut write, "ext_ran").await;
    let ran = String::from_utf8(ran.unwrap().to_php_string()).unwrap();
    drop(write);
    let refused = "Err(SdkError::Invalid(\"s is not served on the main query\"))";
    assert!(ran.contains(refused), "{ran}");
    // A failed read of the terms a `tax_query` names fails the page.
    let mut write = writer.begin().await.unwrap();
    let terms = Value::String(b"terms".to_vec());
    update_option(&mut write, "ext_catalog", &terms, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    // The page view's own reads of the terms fail it first; the hooks' read,
    // which a request with its extensions makes after those, fails the call
    // and the list.
    let now = site.reloaded().await.unwrap();
    let running = crate::extensions::request(&now, "/");
    let per_request = crate::Site { running, ..now };
    raw_sql(&config, "RENAME TABLE wp_terms TO wp_terms_gone").await;
    assert_eq!(live(&site, "/", "").await.status(), 500);
    let flags = crate::extensions::main_query::Flags {
        feed: false,
        posts_page: false,
        search: false,
        paged: false,
        front: true,
        date: false,
        archive: false,
        kinds: Vec::new(),
    };
    let asked = std::collections::HashMap::new();
    let mut query = hyscribe_model::PostQuery::default();
    let change = crate::extensions::main_query::change;
    assert!(
        change(&per_request, &asked, &flags, &mut query)
            .await
            .is_err()
    );
    let listed = crate::list(
        &per_request,
        &asked,
        false,
        (hyscribe_model::PostQuery::default(), Default::default()),
        None,
    )
    .await;
    assert!(listed.is_err());
    // So does the read of a grouped one.
    let mut write = writer.begin().await.unwrap();
    let any = Value::String(b"any".to_vec());
    update_option(&mut write, "ext_catalog", &any, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let grouped = change(&per_request, &asked, &flags, &mut query).await;
    let mut write = writer.begin().await.unwrap();
    update_option(&mut write, "ext_catalog", &terms, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert!(grouped.is_err());
    let feed = std::collections::HashMap::from([
        ("p".into(), "851".into()),
        ("feed".into(), "rss2".into()),
        ("error".into(), "404".into()),
    ]);
    let result = crate::extensions::main_query::by_id(&per_request, &feed, "p", 851).await;
    raw_sql(&config, "RENAME TABLE wp_terms_gone TO wp_terms").await;
    assert!(result.is_err());
    // The terms state also adds a meta query. A regular lookup needs that
    // table, but a 404 feed only needs the slug for its canonical guess.
    let site = Arc::new(per_request);
    let slug = async |key: &str, value: &str, error: bool| {
        let mut vars = std::collections::HashMap::from([(key.to_owned(), value.to_owned())]);
        if error {
            vars.insert("error".into(), "404".into());
            vars.insert("feed".into(), "rss2".into());
        }
        let hooks = crate::extensions::main_query::hooks(&site);
        crate::by_slug(&site, None, &vars, None, hooks).await
    };
    raw_sql(&config, "RENAME TABLE wp_postmeta TO wp_postmeta_gone").await;
    site.db.flush();
    let regular = slug("name", "item-a", false).await;
    let post = slug("name", "item-a", true).await;
    let page = slug("pagename", "sample-page", true).await;
    raw_sql(&config, "RENAME TABLE wp_postmeta_gone TO wp_postmeta").await;
    assert!(regular.is_err());
    for result in [post, page] {
        assert!(matches!(result, Ok(Some(crate::Slug::Moved(_)))));
    }
    let dropped = "DROP TABLE wp_ext_lookup".to_string();
    hyscribe_testkit::writes::run_sql(&config, dropped)
        .await
        .unwrap();
}

/// The columns of `wp_posts`.
const POST_COLUMNS: [&str; 23] = [
    "ID",
    "post_author",
    "post_date",
    "post_date_gmt",
    "post_content",
    "post_title",
    "post_excerpt",
    "post_status",
    "comment_status",
    "ping_status",
    "post_password",
    "post_name",
    "to_ping",
    "pinged",
    "post_modified",
    "post_modified_gmt",
    "post_content_filtered",
    "post_parent",
    "guid",
    "menu_order",
    "post_type",
    "post_mime_type",
    "comment_count",
];

/// Puts the view of [`POST_COLUMNS`] in the place of `wp_posts`, with the
/// excerpt of post `broken` unreadable.
async fn break_post(config: &hyscribe_config::Database, broken: u64) {
    let columns: Vec<String> = POST_COLUMNS
        .iter()
        .map(|&name| match name {
            "post_excerpt" => format!(
                "IF(ID = {broken}, (SELECT 1 UNION SELECT 2), post_excerpt) AS post_excerpt"
            ),
            _ => name.to_string(),
        })
        .collect();
    let sql = format!(
        "RENAME TABLE wp_posts TO wp_posts_real; CREATE VIEW wp_posts AS SELECT {} FROM wp_posts_real",
        columns.join(", ")
    );
    raw_sql(config, &sql).await;
    hyscribe_db::cache::flush(config);
}

/// Puts the posts table back.
async fn mend_posts(config: &hyscribe_config::Database) {
    let sql = "DROP VIEW IF EXISTS wp_posts; RENAME TABLE wp_posts_real TO wp_posts";
    raw_sql(config, sql).await;
    hyscribe_db::cache::flush(config);
}

/// A post that cannot be read fails the request that reaches it after the
/// reads that leave it out: the lookups an extension's main query hooks
/// excluded it from, a miss by ID that goes to the post's own link, and
/// the guess at a slug.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_that_cannot_be_read_fails_the_request_that_reaches_it() {
    use crate::admin::tests::{SAVES, session_nonce};
    let _saves = SAVES.lock().await;
    let content = include_str!("../../../../../../reference/main-query/content.sql");
    let config = crate::extensions::tests::content_reads(content).await;
    let extra = include_str!("../../../../../../reference/main-query/singular.sql");
    raw_sql(&config, extra).await;
    hyscribe_db::cache::flush(&config);
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut answers = Vec::new();
    for (state, query, broken) in [
        // Left out by the hooks, then read to find where it is.
        ("terms", "p=2&error=404&feed=rss2", 2),
        // Not the type asked, so the type's lookup misses it.
        ("vars", "post_type=ext_product&p=851", 851),
        // The type's own lookup reads it.
        ("vars", "post_type=ext_product&name=book", 872),
        // The main query of its slug reads it.
        ("vars", "name=hello-world", 1),
        // No post has the name, and a post's name starts with it.
        ("vars", "name=item", 851),
    ] {
        let mut write = writer.begin().await.unwrap();
        let value = Value::String(state.as_bytes().to_vec());
        update_option(&mut write, "ext_catalog", &value, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        // A view of the site lets its extension register for the state.
        assert_eq!(live(&site, "/", "").await.status(), 200);
        let now = site.reloaded().await.unwrap();
        let running = crate::extensions::request(&now, "/");
        let mut per_request = crate::Site { running, ..now };
        per_request.build_rewriter();
        let per_request = Arc::new(per_request);
        let asked: std::collections::HashMap<String, String> = query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        let uri: axum::http::Uri = format!("/?{query}").parse().unwrap();
        break_post(&config, broken).await;
        per_request.db.flush();
        let routed = crate::found(&per_request, (&uri, &uri), &asked, None, &mut None).await;
        mend_posts(&config).await;
        answers.push((query, routed.err().map(|err| err.to_string())));
    }
    for (query, error) in answers {
        let error = error.unwrap_or_else(|| panic!("{query} was answered"));
        assert!(error.contains("more than 1 row"), "{query}: {error}");
    }
}

/// The test extension reads posts' content as the plugin it stands in for
/// renders it in PHP (`reference/content-reads/golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_content_reads_are_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = include_str!("../../../../../../reference/content-reads/content.sql");
    let config = crate::extensions::tests::content_reads(content).await;
    let golden = include_str!("../../../../tests/golden/extension-content-reads.tsv");
    let hidden = [
        "content-863",
        "attachment-872",
        "thumbnail-863",
        "content-866",
        "hidden-file",
        "post-863",
    ];
    let states = ["plain", "pretty"];
    let (seen, refused) = replayed_reads(&config, (golden, &states), false, &hidden).await;
    assert_eq!(seen, 46);
    // A private post and an image of it are no visitor's, whatever PHP shows.
    let denied = |id| format!("Err(SdkError::Denied(\"a visitor does not see post {id}\"))");
    assert_eq!(refused[0], format!("content={}\n", denied(863)));
    let hidden_image = format!(
        "url={0}\nlink=http://127.0.0.1:8081/?attachment_id=872\nback={0}\n",
        denied(872)
    );
    assert!(refused[1].starts_with(&hidden_image), "{}", refused[1]);
    assert_eq!(refused[2], format!("thumbnail={}\n", denied(863)));
    assert_eq!(refused[3], format!("content={}\n", denied(866)));
    assert_eq!(refused[4], "file=0\n");
    let unseen = r#"Err(SdkError::Failed("a visitor does not see the post"))"#;
    let fields = [
        "title_attribute",
        "title",
        "excerpt",
        "name",
        "mime_type",
        "date",
        "date_gmt",
        "modified",
        "modified_gmt",
    ];
    let fields: String = fields
        .iter()
        .map(|field| format!("{field}={unseen}\n"))
        .collect();
    assert_eq!(refused[5], fields);
}

/// And over the Theme Test Data (`reference/content-reads/golden.sh ttd`),
/// its many images, galleries and links among them.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_content_reads_are_php_s_over_theme_test_data() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let dump = std::fs::read_to_string(hyscribe_testkit::writes::THEME_TEST_DATA).unwrap();
    hyscribe_testkit::writes::load_theme_test_data(&config, &dump)
        .await
        .unwrap();
    let golden = include_str!("../../../../tests/golden/extension-content-reads-ttd.tsv");
    let states = ["plain", "pretty"];
    assert_eq!(
        replayed_reads(&config, (golden, &states), true, &[])
            .await
            .0,
        746
    );
}

/// The test extension answers its front end URLs as the plugin it stands
/// in for does in PHP (`reference/front-routes/golden.sh`), in both states.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_front_end_urls_are_php_s() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let golden = include_str!("../../../../tests/golden/extension-front.tsv");
    let mut seen = 0;
    for state in ["plain", "pretty"] {
        if state == "pretty" {
            let mut write = writer.begin().await.unwrap();
            let structure = Value::String(b"/%postname%/".to_vec());
            update_option(&mut write, "permalink_structure", &structure, None)
                .await
                .unwrap();
            write.commit().await.unwrap();
        }
        let rows = golden
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>());
        for row in rows.filter(|row| row[0] == state) {
            let response = live(&site, row[1], "").await;
            let what = format!("{state} {}", row[1]);
            assert_eq!(response.status().as_str(), row[2], "{what}");
            let header = |name: &str| {
                let value = response.headers().get(name);
                value
                    .map_or("", |value| value.to_str().unwrap())
                    .to_string()
            };
            let php: Vec<String> = row[3..10]
                .iter()
                .map(|value| value.replace("/wp-admin/", "/hs-admin/"))
                .collect();
            let names = [
                "content-type",
                "location",
                "x-redirect-by",
                "x-robots-tag",
                "pragma",
                "cache-control",
                "expires",
            ];
            let mut ours: Vec<String> = names.iter().map(|name| header(name)).collect();
            // Core's canonical redirects lack the type `WP::send_headers()`
            // sends, a gap of core's that is not this feature's.
            if row[5] == "WordPress" && !row[1].contains("ext_map") {
                ours[0] = php[0].clone();
            }
            assert_eq!(ours, php, "{what}");
            let page = page_of(response).await;
            let php = String::from_utf8(hyscribe_testkit::unhex(row[10])).unwrap();
            let php = if php.starts_with("<!DOCTYPE html>") {
                crate::tests::as_hyscribe(php)
            } else {
                php
            };
            assert!(
                page == php,
                "{what}: {}",
                crate::tests::first_difference(&php, &page)
            );
            seen += 1;
        }
        if state == "plain" {
            // Logged in, `WP::send_headers()`'s `nocache_headers()` come
            // first and the extension's replace those of their name.
            let response = live(&site, "/?ext_style=1", &cookies).await;
            let header = |name| response.headers().get(name).unwrap().to_str().unwrap();
            assert_eq!(header("cache-control"), "max-age=2592000");
            assert_eq!(header("expires"), "Wed, 11 Jan 1984 05:00:00 GMT");
            assert_eq!(header("content-type"), "text/css; charset=UTF-8");
            // A maintenance page is a visitor's: the user gets the page.
            let response = live(&site, "/?ext_ctx=maint", &cookies).await;
            assert_eq!(response.status(), 200);
        }
    }
    assert_eq!(seen, golden.lines().count());
}

/// The test extension hears `wp_loaded`, `wp` and `shutdown` where PHP
/// fires them, and a redirect on the first two ends the request there
/// (`reference/lifecycle/golden.sh`), in both states.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_lifecycle_hooks_are_php_s() {
    use crate::admin::tests::{SAVES, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let golden = include_str!("../../../../tests/golden/extension-lifecycle.tsv");
    let logged = async || {
        let mut write = writer.begin().await.unwrap();
        let log = write.option_value("ext_life").await.unwrap();
        String::from_utf8(log.unwrap_or_default()).unwrap()
    };
    let mut seen = 0;
    for state in ["plain", "pretty"] {
        if state == "pretty" {
            let mut write = writer.begin().await.unwrap();
            let structure = Value::String(b"/%postname%/".to_vec());
            update_option(&mut write, "permalink_structure", &structure, None)
                .await
                .unwrap();
            write.commit().await.unwrap();
        }
        let rows = golden
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>());
        for row in rows.filter(|row| row[0] == state) {
            let mut write = writer.begin().await.unwrap();
            delete_option(&mut write, "ext_life").await.unwrap();
            write.commit().await.unwrap();
            let response = live(&site, row[1], "").await;
            let what = format!("{state} {}", row[1]);
            assert_eq!(response.status().as_str(), row[2], "{what}");
            let header = |name: &str| {
                let value = response.headers().get(name);
                value.map_or("", |value| value.to_str().unwrap())
            };
            assert_eq!(header("location"), row[3], "{what}");
            assert_eq!(header("x-redirect-by"), row[4], "{what}");
            // `shutdown` runs once the response is on its way.
            let php = String::from_utf8(hyscribe_testkit::unhex(row[5])).unwrap();
            let mut ours = logged().await;
            for _ in 0..200 {
                if ours == php {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                ours = logged().await;
            }
            assert_eq!(ours, php, "{what}");
            seen += 1;
        }
    }
    assert_eq!(seen, golden.lines().count());
}

/// The query vars reach `get_query_var()` in its head with no callback of
/// its on `parse_request` or `template_redirect`, its manifest granting
/// neither, as PHP fills the main query's before any template hook
/// (`reference/plugins/golden.sh`'s `x26vars`).
#[tokio::test(flavor = "multi_thread")]
async fn query_vars_reach_a_head_without_front_hooks() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let manifest = MANIFEST.replace("\"parse_request\", \"template_redirect\", ", "");
    assert_ne!(manifest, MANIFEST);
    let installed = plugins.path().join("hyscribe-test/hyscribe.ext.toml");
    std::fs::write(installed, manifest).unwrap();
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let vars = Value::String(b"vars".to_vec());
    update_option(&mut write, "ext_hooks", &vars, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let mut seen = 0;
    for (path, php) in php_heads("x26vars") {
        let page = page_of(live(&site, &path, "").await).await;
        // Its `parse_request` callback would add this class.
        assert!(!body_tag(&page).contains("ext-parsed"), "{path}");
        let meta = page.find("<meta name=\"ext-vars\"").map_or("", |at| {
            let meta = page.get(at..).unwrap_or_default();
            meta.get(..=meta.find('>').unwrap()).unwrap()
        });
        assert_eq!(meta, php, "{path}");
        seen += 1;
    }
    assert_eq!(seen, 5);
}

/// The import map, the module tags, the preloads and the module data of
/// `page`, and its classic script of the plugin's and `</head>`, in order, a
/// line each, as `reference/plugins/modules-golden.sh` keeps them.
fn module_tags(page: &str) -> String {
    let mut found = Vec::new();
    let mut rest = page;
    loop {
        let script = rest.find("<script ");
        let link = rest.find("<link rel=\"modulepreload\"");
        let head = rest.find("</head>");
        let first = [script, link, head].into_iter().flatten().min();
        let Some(at) = first else {
            break;
        };
        let tail = rest.get(at..).unwrap();
        let open = tail.find('>').unwrap() + 1;
        let tag = tail.get(..open).unwrap();
        let kept = if Some(at) == head {
            Some("</head>".len())
        } else if Some(at) == link {
            Some(open)
        } else if ["wp-importmap\"", "wp-script-module-data"]
            .iter()
            .any(|id| tag.contains(&format!("id=\"{id}")))
        {
            Some(tail.find("</script>").unwrap() + "</script>".len())
        } else if (tag.contains("-js-module\"") || tag.contains("id=\"ext-classic-js\""))
            && tail.get(open..).unwrap().starts_with("</script>")
        {
            Some(open + "</script>".len())
        } else {
            None
        };
        match kept {
            Some(len) => {
                found.push(tail.get(..len).unwrap());
                rest = tail.get(len..).unwrap();
            }
            None => rest = tail.get(open..).unwrap(),
        }
    }
    found.join("\n")
}

/// The extension's script modules, registered and enqueued, print on a
/// block theme's pages as the plugin it stands in for prints them in PHP:
/// the import map with what its classic script imports, the modules by
/// their dependencies and priorities, in the head and the footer, among
/// core's own, and the preloads.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_script_modules_print_as_php_s() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let on = Value::String(b"modules".to_vec());
    update_option(&mut write, "ext_hooks", &on, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let golden = include_str!("../../../../tests/golden/extension-modules.tsv");
    let mut checked = 0;
    for row in golden.lines().map(|line| line.split_once('\t').unwrap()) {
        let page = page_of(live(&site, row.0, "").await).await;
        let php = String::from_utf8(hyscribe_testkit::unhex(row.1)).unwrap();
        assert_eq!(module_tags(&page), php, "{}", row.0);
        checked += 1;
    }
    assert_eq!(checked, 3);
}

/// A configured `SECRET_KEY` is the key plugins sign with, on a page and
/// in an activation, and the `secret_key` option is never stored: the
/// pages are PHP's signed under the option of the same value.
#[tokio::test(flavor = "multi_thread")]
async fn a_configured_secret_key_signs_for_plugins() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let mut salts = site.salts.clone();
    let key = hyscribe_config::Secret::new("A key the oracle stores.");
    salts.push(("SECRET_KEY", key));
    let site = std::sync::Arc::new(site.with_salts(salts));
    let hooks = async |value: &str| {
        let mut write = writer.begin().await.unwrap();
        let value = Value::String(value.as_bytes().to_vec());
        update_option(&mut write, "ext_hooks", &value, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
    };
    let option = async |name: &str| {
        let mut write = writer.begin().await.unwrap();
        write.option_value(name).await.unwrap()
    };
    // Its activation signs with its own scheme.
    hooks("hash").await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    assert_eq!(option("ext_active").await.as_deref(), Some(&b"1"[..]));
    assert_eq!(option("secret_key").await, None);
    hooks("context").await;
    for path in ["/", "/?p=1"] {
        let page = page_of(live(&site, path, "").await).await;
        assert_eq!(body_tag(&page), php_body("x16context", path), "{path}");
    }
    assert_eq!(option("secret_key").await, None);
}

/// `reference/plugins/content-golden.sh`'s rows of `kind`: path and text.
fn php_content(kind: &str) -> Vec<(String, String)> {
    let golden = include_str!("../../../../tests/golden/extension-content.tsv");
    let rows = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    let rows = rows.filter(|row| row[0] == kind);
    let unhex = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
    rows.map(|row| (row[1].to_string(), unhex(row[2])))
        .collect()
}

/// A post's content in `page`, as `content-golden.sh` cuts it: from inside
/// its `entry-content` element to the extension's `<!-- ext -->`.
fn entry_content(page: &str) -> String {
    let start = page.find("<div class=\"entry-content").unwrap();
    let inner = page.get(start..).unwrap();
    let inner = inner.get(inner.find('>').unwrap() + 1..).unwrap();
    let end = inner.find("<!-- ext -->").unwrap() + "<!-- ext -->".len();
    inner.get(..end).unwrap().to_string()
}

/// What `[ext ctx]` printed in `text`, a line each, as `content-golden.sh`
/// keeps it.
fn context_spans(text: &str) -> String {
    let spans = text.split("<i class=\"ext-ctx\">").skip(1);
    let spans = spans.map(|span| {
        format!(
            "<i class=\"ext-ctx\">{}</i>",
            span.split("</i>").next().unwrap()
        )
    });
    spans.collect::<Vec<_>>().join("\n")
}

/// The stylesheet links and style tags of `page` and its `</head>`, in
/// order, a line each, as `content-golden.sh` keeps them.
fn style_tags(page: &str) -> String {
    let mut found = Vec::new();
    let mut rest = page;
    loop {
        let starts = ["<link rel='stylesheet'", "<style ", "<style>", "</head>"];
        let next = starts.iter().filter_map(|start| rest.find(start)).min();
        let Some(at) = next else { break };
        let end = at + rest.get(at..).unwrap().find('>').unwrap() + 1;
        let tag = rest.get(at..end).unwrap();
        found.push(tag);
        rest = rest.get(end..).unwrap();
        if tag == "</head>" {
            break;
        }
    }
    found.join("\n")
}

/// The test extension's shortcode, `the_content` filter and stylesheets on
/// real page views, as PHP's with the plugin it stands in for: its `[ext]`
/// in classic text and in blocks, escaped and among tags of no one's, in
/// the REST API's rendered content, excerpt and attachment description,
/// and the stylesheets it enqueues on `wp_enqueue_scripts`, a block theme's
/// page among them.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_shortcode_and_styles_reach_page_views() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let content = include_str!("../../../../../../reference/plugins/content.sql");
    raw_sql(&config, content).await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let pages = php_content("content");
    assert_eq!(pages.len(), 3);
    for (path, php) in pages {
        let page = page_of(live(&site, &path, "").await).await;
        assert_eq!(entry_content(&page), php, "{path}");
    }
    let rendered = |json: &str, field: &str| {
        let value = hyscribe_phpser::json_decode(json.as_bytes());
        let value = value.unwrap_or_else(|| panic!("{json}"));
        let field = value
            .get_str(field)
            .and_then(|field| field.get_str("rendered"));
        let field = field.unwrap_or_else(|| panic!("{json}"));
        String::from_utf8(field.to_php_string()).unwrap()
    };
    let mut fields = 0;
    for (kind, field) in [
        ("rest-content", "content"),
        ("rest-excerpt", "excerpt"),
        ("rest-description", "description"),
    ] {
        for (route, php) in php_content(kind) {
            let request = axum::http::Request::builder()
                .uri(format!("/?rest_route={route}"))
                .header(axum::http::header::HOST, "127.0.0.1:8081")
                .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()))
                .body(axum::body::Body::empty())
                .unwrap();
            let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request).await;
            let response = response.unwrap();
            let status = response.status();
            let json = page_of(response).await;
            assert_eq!(status, 200, "{route} {json}");
            assert_eq!(rendered(&json, field), php, "{kind} {route}");
            fields += 1;
        }
    }
    assert_eq!(fields, 5);
    // Where `[ext ctx]` runs: a block template's loop, a feed's, the REST
    // API's content, each with its global post.
    let mut contexts = 0;
    for (path, php) in php_content("context") {
        let request = axum::http::Request::builder()
            .uri(&path)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()))
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request).await;
        let text = page_of(response.unwrap()).await;
        let text = match path.contains("rest_route") {
            true => rendered(&text, "content"),
            false => text,
        };
        assert_eq!(context_spans(&text), php, "{path}");
        contexts += 1;
    }
    assert_eq!(contexts, 6);
    // The stylesheets of `wp_enqueue_scripts`, then those enqueued as the
    // template renders, which are among the blocks'.
    for (state, kind, count) in [
        ("scripts", "styles", 2),
        ("renderstyles", "render-styles", 4),
    ] {
        let mut write = writer.begin().await.unwrap();
        let state = Value::String(state.as_bytes().to_vec());
        update_option(&mut write, "ext_hooks", &state, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let pages = php_content(kind);
        assert_eq!(pages.len(), count);
        for (path, php) in pages {
            let page = page_of(live(&site, &path, "").await).await;
            assert_eq!(style_tags(&page), php, "{kind} {path}");
        }
    }
}

/// `reference/plugins/global-golden.sh`'s rows of `kind`: path and marks.
fn php_global(kind: &str) -> Vec<(String, String)> {
    let golden = include_str!("../../../../tests/golden/extension-global.tsv");
    let rows = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    let rows = rows.filter(|row| row[0] == kind);
    let unhex = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
    rows.map(|row| (row[1].to_string(), unhex(row[2])))
        .collect()
}

/// The `[more:...]` marks in `text`, a line each, as `global-golden.sh`
/// keeps them: the slashes of JSON unescaped.
fn more_marks(text: &str) -> String {
    let text = text.replace("\\/", "/");
    let mut found = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("[more:") {
        let tail = rest.get(at..).unwrap();
        let end = tail.find(']').unwrap();
        found.push(tail.get(..=end).unwrap());
        rest = tail.get(end + 1..).unwrap();
    }
    found.join("\n")
}

/// An excerpt's hooks find the post it is made for, as PHP's global post
/// answers them: in the REST API's posts, pages and media and in every
/// feed, a collection's posts each with its own link, and a batch's
/// requests each in turn (PHP's rows of `extension-global.tsv`).
#[tokio::test(flavor = "multi_thread")]
async fn excerpt_hooks_find_the_post_the_excerpt_is_made_for() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let content = include_str!("../../../../../../reference/plugins/global.sql");
    raw_sql(&config, content).await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let on = Value::String(b"restglobal".to_vec());
    update_option(&mut write, "ext_hooks", &on, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let get = async |target: &str| {
        let request = axum::http::Request::builder()
            .uri(target)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()))
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request).await;
        let response = response.unwrap();
        let status = response.status();
        (status, page_of(response).await)
    };
    let mut rows = 0;
    for (kind, target) in [("rest-global", "/?rest_route="), ("feed-global", "")] {
        for (path, php) in php_global(kind) {
            let (status, text) = get(&format!("{target}{path}")).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(more_marks(&text), php, "{kind} {path}");
            rows += 1;
        }
    }
    assert_eq!(rows, 7);
    // The collection's two posts, each with its own link.
    let (_, posts) = get("/?rest_route=/wp/v2/posts&include=7411,7412&orderby=include").await;
    let marks = more_marks(&posts);
    assert_eq!(marks.lines().count(), 2, "{marks}");
    assert!(marks.contains("[more:7411|Alpha|http://127.0.0.1:8081/?p=7411]"));
    assert!(marks.contains("[more:7412|Beta|http://127.0.0.1:8081/?p=7412]"));
    // A batch prepares its requests one after the other, each as the
    // global post of its own.
    let rest_nonce = session_nonce(&site, &cookies, "wp_rest").await;
    let requests = r#"{"requests":[{"method":"PUT","path":"/wp/v2/posts/7412?_fields=id,excerpt","body":{"slug":"beta"}},{"method":"PUT","path":"/wp/v2/posts/7411?_fields=id,excerpt","body":{"slug":"alpha"}}]}"#;
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/?rest_route=/batch/v1")
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .header(axum::http::header::COOKIE, &cookies)
        .header("x-wp-nonce", &rest_nonce)
        .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()))
        .body(axum::body::Body::from(requests))
        .unwrap();
    let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request).await;
    let batch = page_of(response.unwrap()).await;
    assert_eq!(
        more_marks(&batch),
        "[more:7412|Beta|http://127.0.0.1:8081/?p=7412]\n[more:7411|Alpha|http://127.0.0.1:8081/?p=7411]",
        "{batch}"
    );
}

/// `reference/plugins/block-assets-golden.sh`'s rows of `kind`: the path
/// and what PHP printed there.
fn php_block_assets(kind: &str) -> Vec<(String, String)> {
    let golden = include_str!("../../../../tests/golden/extension-block-assets.tsv");
    let rows = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>());
    let unhex = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
    let rows = rows.filter(|row| row[0] == kind);
    rows.map(|row| (row[1].to_string(), unhex(row[2])))
        .collect()
}

/// The head's stylesheets, as `block-assets-golden.sh` keeps them: links
/// whole, style tags by their opening tag, those of the plugin with their
/// contents.
fn block_style_tags(page: &str) -> String {
    let mut found = Vec::new();
    let mut rest = page;
    loop {
        let starts = ["<link rel='stylesheet'", "<style", "</head>"];
        let next = starts.iter().filter_map(|start| rest.find(start)).min();
        let Some(at) = next else { break };
        let tail = rest.get(at..).unwrap();
        let tag = if tail.starts_with("<style") {
            let open = tail.get(..=tail.find('>').unwrap()).unwrap();
            let ours = open.contains("ext-ba") || open.contains("hyscribe-test");
            let whole = tail.get(..tail.find("</style>").unwrap() + 8).unwrap();
            if ours { whole } else { open }
        } else {
            tail.get(..=tail.find('>').unwrap()).unwrap()
        };
        found.push(tag);
        rest = tail.get(tag.len()..).unwrap();
        if tag == "</head>" {
            break;
        }
    }
    found.join("\n")
}

/// The plugin's script tags of `page`, in order, a line each.
fn block_script_tags(page: &str) -> String {
    let mut found = Vec::new();
    let mut rest = page;
    while let Some(at) = rest.find("<script") {
        let tail = rest.get(at..).unwrap();
        let tag = tail.get(..=tail.find('>').unwrap()).unwrap();
        if tag.contains("ext-ba") || tag.contains("hyscribe-test") {
            found.push(tag);
        }
        rest = tail.get(tag.len()..).unwrap();
    }
    found.join("\n")
}

/// The markup of the plugin's block and of what `pre_render_block` answered
/// in `page`, in order, a line each.
fn block_spans(page: &str) -> String {
    let mut found = Vec::new();
    let mut rest = page;
    loop {
        let starts = ["<div class=\"ext-ba\">", "<p class=\"ext-pre\">"];
        let next = starts.iter().filter_map(|start| rest.find(start)).min();
        let Some(at) = next else { break };
        let tail = rest.get(at..).unwrap();
        let close = if tail.starts_with("<div") {
            "</div>"
        } else {
            "</p>"
        };
        let end = tail.find(close).unwrap() + close.len();
        found.push(tail.get(..end).unwrap());
        rest = tail.get(end..).unwrap();
    }
    found.join("\n")
}

/// A block type's own stylesheets, script and module, and the callbacks on
/// `enqueue_block_assets` and `pre_render_block`, as PHP prints them with
/// the plugin it stands in for: only where the block is on the page, small
/// styles inlined, the block library's styles first.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_s_assets_and_the_block_hooks_reach_page_views() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let content = include_str!("../../../../../../reference/plugins/block-assets.sql");
    raw_sql(&config, content).await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let folder = plugins.path().join("hyscribe-test");
    let files = [
        (
            "blocks/assets/block.json",
            include_str!(
                "../../../../../../reference/plugins/hyscribe-test/blocks/assets/block.json"
            ),
        ),
        (
            "public/blocks/assets/style.css",
            include_str!(
                "../../../../../../reference/plugins/hyscribe-test/blocks/assets/style.css"
            ),
        ),
        (
            "public/blocks/assets/second.css",
            include_str!(
                "../../../../../../reference/plugins/hyscribe-test/blocks/assets/second.css"
            ),
        ),
        (
            "public/blocks/assets/view.js",
            include_str!("../../../../../../reference/plugins/hyscribe-test/blocks/assets/view.js"),
        ),
        (
            "public/blocks/assets/view.mjs",
            include_str!(
                "../../../../../../reference/plugins/hyscribe-test/blocks/assets/view.mjs"
            ),
        ),
        (
            "public/css/ba-common.css",
            include_str!("../../../../../../reference/plugins/hyscribe-test/css/ba-common.css"),
        ),
        (
            "public/css/ba-small.css",
            include_str!("../../../../../../reference/plugins/hyscribe-test/css/ba-small.css"),
        ),
        (
            "public/css/ba-late.css",
            include_str!("../../../../../../reference/plugins/hyscribe-test/css/ba-late.css"),
        ),
        (
            "public/js/ba.js",
            include_str!("../../../../../../reference/plugins/hyscribe-test/js/ba.js"),
        ),
    ];
    for (name, text) in files {
        let at = folder.join(name);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    // The block of asset files, each script's `.asset.php` beside its
    // `block.json` and not served.
    let data = "../../reference/plugins/hyscribe-test/blocks/data";
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join(data);
    std::fs::create_dir_all(folder.join("blocks/data")).unwrap();
    std::fs::create_dir_all(folder.join("public/blocks/data")).unwrap();
    for file in std::fs::read_dir(data).unwrap() {
        let file = file.unwrap();
        let name = file.file_name().into_string().unwrap();
        let own = name.ends_with(".php") || name.ends_with(".json");
        let to = if own {
            "blocks/data"
        } else {
            "public/blocks/data"
        };
        std::fs::copy(file.path(), folder.join(to).join(name)).unwrap();
    }
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let state = Value::String(b"blockassets".to_vec());
    update_option(&mut write, "ext_hooks", &state, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let mut pages = 0;
    for (path, php) in php_block_assets("styles") {
        let page = page_of(live(&site, &path, "").await).await;
        // The golden ends each tag with a newline.
        let ours = format!("{}\n", block_style_tags(&page));
        assert_eq!(ours, php, "styles of {path}");
        let scripts = php_block_assets("scripts");
        let php_scripts = scripts.iter().find(|(known, _)| *known == path).unwrap();
        assert_eq!(block_script_tags(&page), php_scripts.1, "scripts of {path}");
        let spans = php_block_assets("spans");
        let php_spans = spans.iter().find(|(known, _)| *known == path).unwrap();
        assert_eq!(block_spans(&page), php_spans.1, "spans of {path}");
        pages += 1;
    }
    assert_eq!(pages, 7);
    let (path, php) = php_block_assets("files").remove(0);
    let page = page_of(live(&site, &path, "").await).await;
    assert_eq!(file_tags(&page), php, "files of {path}");

    // The block editor's canvas, and the screen around it.
    let (path, php) = php_block_assets("canvas").remove(0);
    let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
    let page = page_of(live(&site, &asked, &cookies).await).await;
    let (_, settings) = page.split_once("\"__unstableResolvedAssets\":").unwrap();
    let canvas = hyscribe_phpser::json_decode(json_object(settings).as_bytes()).unwrap();
    let ours = ["styles", "scripts"].map(|part| {
        let part = canvas.get_str(part).unwrap().to_php_string();
        String::from_utf8(part).unwrap()
    });
    let php = hyscribe_testkit::hs_admin_page(&php);
    assert_eq!(ours.join("\n--\n"), php);
    let (_, php) = php_block_assets("editor").remove(0);
    let own = |line: &&str| {
        let ids = [
            "ext-ba-",
            "hyscribe-test-assets-style-css",
            "hyscribe-test-data-",
        ];
        if line.contains("ResolvedAssets") {
            return false;
        }
        ids.iter()
            .any(|id| line.contains(&format!("id='{id}")) || line.contains(&format!("id=\"{id}")))
    };
    let ours: String = page
        .lines()
        .filter(own)
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(ours, hyscribe_testkit::hs_admin_page(&php));
}

/// The JSON object `text` starts with.
fn json_object(text: &str) -> &str {
    let (mut depth, mut quoted, mut escaped) = (0, false, false);
    let ends = |(_, byte): &(usize, u8)| {
        match (quoted, byte) {
            _ if escaped => escaped = false,
            (true, b'\\') => escaped = true,
            (_, b'"') => quoted = !quoted,
            (false, b'{') => depth += 1,
            (false, b'}') => depth -= 1,
            _ => {}
        }
        depth == 0
    };
    let end = text.bytes().enumerate().find(ends).unwrap().0;
    text.get(..=end).unwrap()
}

/// The script tags, preloads and import map of a page that
/// `block-assets-golden.sh` keeps as `files`.
fn file_tags(page: &str) -> String {
    let mut found = Vec::new();
    let mut rest = page;
    while let Some(at) = ["<script", "<link rel=\"modulepreload\""]
        .iter()
        .filter_map(|start| rest.find(start))
        .min()
    {
        rest = rest.get(at..).unwrap();
        let tag = rest.get(..=rest.find('>').unwrap()).unwrap();
        let ids = ["ext-", "hyscribe-test", "wp-hooks"];
        if tag.contains("wp-importmap") {
            let end = rest.find("</script>").unwrap() + "</script>".len();
            found.push(rest.get(..end).unwrap());
        } else if tag.contains("modulepreload") || ids.iter().any(|id| tag.contains(id)) {
            found.push(tag);
        }
        rest = rest.get(tag.len()..).unwrap();
    }
    found.join("\n")
}

/// The delta golden's `SHOW CREATE TABLE` of the test extension's table, as
/// the plugin it stands in for makes it with PHP's `dbDelta()`, over the
/// fixture's engine.
fn php_log_table() -> String {
    let golden = [
        include_str!("../../../../../hyscribe-db/tests/golden/delta.tsv"),
        include_str!("../../../../../hyscribe-db/tests/golden/delta-mysql.tsv"),
    ][usize::from(hyscribe_testkit::mysql())];
    let row = golden.lines().find(|line| line.starts_with("ext-log\t1\t"));
    let hex = row.unwrap().rsplit('\t').next().unwrap();
    String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap()
}

/// `SHOW CREATE TABLE wp_ext_log` in the database `config` names.
async fn log_table(config: &hyscribe_config::Database) -> String {
    use sqlx::{Connection as _, Row as _};
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .database(&config.name)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let shown = sqlx::raw_sql("SHOW CREATE TABLE wp_ext_log");
    let row = shown.fetch_one(&mut conn).await.unwrap();
    String::from_utf8(row.try_get_unchecked::<Vec<u8>, _>(1).unwrap()).unwrap()
}

/// While `ext_hooks` is `table`, activation makes the extension's own table
/// as the plugin it stands in for makes it with PHP's `dbDelta()`, outside
/// the action; deactivating and activating again leave it as it is. A new
/// version upgrades before the next request it serves, once; an upgrade
/// that fails waits, its reason on the Plugins screen alone. A table that would be another
/// installation's refuses the activation (ADR 0025).
#[tokio::test(flavor = "multi_thread")]
async fn the_own_table_is_php_s_and_upgrades_once() {
    use crate::admin::tests::{SAVES, location, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        "DROP TABLE IF EXISTS wp_ext_log; DROP TABLE IF EXISTS wp_shop_options; \
         DROP TABLE IF EXISTS wp_shop_posts; \
         INSERT INTO wp_options (option_name, option_value) VALUES ('ext_hooks', 'table')",
    )
    .await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let folder = plugins.path().join("hyscribe-test");
    let act = async |action: &str| {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        );
        live(&site, &uri, &cookies).await
    };
    let done =
        |action| format!("{SITE}/hs-admin/plugins?{action}=true&plugin_status=all&paged=1&s=");
    let upgraded =
        || std::fs::read_to_string(folder.join(hyscribe_ext::installed::UPGRADED)).unwrap();
    let set_upgraded = |version: &str| {
        std::fs::write(folder.join(hyscribe_ext::installed::UPGRADED), version).unwrap();
    };
    let option = async |name: &str| {
        let writer = open().await.unwrap();
        let mut write = writer.begin().await.unwrap();
        write.option_value(name).await.unwrap()
    };
    assert_eq!(location(&act("activate").await), done("activate"));
    let php = php_log_table();
    assert_eq!(log_table(&config).await, php);
    assert_eq!(upgraded(), "0.1.0\n");
    assert_eq!(location(&act("deactivate").await), done("deactivate"));
    assert_eq!(location(&act("activate").await), done("activate"));
    assert_eq!(log_table(&config).await, php);
    // A new version: its upgrade runs before the page, then never again; it
    // empties the table as a plugin's cache.
    raw_sql(
        &config,
        "INSERT INTO wp_ext_log (message) VALUES ('kept until the upgrade')",
    )
    .await;
    set_upgraded("0.0.1\n");
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert_eq!(upgraded(), "0.1.0\n");
    assert!(!log_table(&config).await.contains("AUTO_INCREMENT=2"));
    assert_eq!(option("ext").await.as_deref(), Some(&b"0.0.1"[..]));
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'refuse' WHERE option_name = 'ext_hooks'",
    )
    .await;
    set_upgraded("0.0.2\n");
    let shown = page_of(live(&site, "/", "").await).await;
    assert!(!shown.contains("refused &lt;") && !shown.contains("refused <"));
    assert_eq!(upgraded(), "0.0.2\n");
    let failure = folder.join(hyscribe_ext::upgrades::FILE);
    let kept = || std::fs::read_to_string(&failure).unwrap();
    let first = kept();
    assert!(first.starts_with("failed 0.1.0 1 "), "{first}");
    let row = page_of(live(&site, "/hs-admin/plugins", &cookies).await).await;
    let said = "Its upgrade to version 0.1.0 failed once, ";
    assert!(row.contains(said), "{row}");
    assert!(row.contains(
        "Reason: it answered an error: refused &lt;b&gt;here&lt;/b&gt;. A request after"
    ));
    // It waits, and is tried again once its time has come.
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert_eq!(kept(), first);
    let ago = |at: u64| format!("failed 0.1.0 1 {at} no\n");
    std::fs::write(&failure, ago(7)).unwrap();
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert!(kept().starts_with("failed 0.1.0 2 "), "{}", kept());
    std::fs::write(&failure, ago(7)).unwrap();
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'table' WHERE option_name = 'ext_hooks'",
    )
    .await;
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert_eq!(upgraded(), "0.1.0\n");
    assert_eq!(option("ext").await.as_deref(), Some(&b"0.0.2"[..]));
    assert!(!failure.exists());
    // One whose mark cannot be written waits too, and the screen is told no
    // error of the server's.
    let blocked = folder.join(format!("{}.new", hyscribe_ext::installed::UPGRADED));
    std::fs::create_dir(&blocked).unwrap();
    set_upgraded("0.0.3\n");
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert_eq!(upgraded(), "0.0.3\n");
    let unkept = kept();
    assert!(
        unkept.ends_with(" the site could not keep it, as the server's log tells\n"),
        "{unkept}"
    );
    std::fs::remove_dir(&blocked).unwrap();
    std::fs::remove_file(&failure).unwrap();
    // A failure that cannot be written down is told on the log alone, and
    // the request is served.
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'refuse' WHERE option_name = 'ext_hooks'",
    )
    .await;
    set_upgraded("0.0.4\n");
    std::fs::create_dir(&failure).unwrap();
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert_eq!(upgraded(), "0.0.4\n");
    assert!(failure.is_dir());
    std::fs::remove_dir(&failure).unwrap();
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'table' WHERE option_name = 'ext_hooks'",
    )
    .await;
    // An upgrade that cannot begin, or whose extension does not load, waits.
    let version = |value: &str| {
        format!("UPDATE wp_options SET option_value = '{value}' WHERE option_name = 'db_version'")
    };
    raw_sql(&config, &version("1")).await;
    set_upgraded("0.0.3\n");
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert_eq!(upgraded(), "0.0.3\n");
    assert!(!failure.exists());
    raw_sql(&config, &version("64486")).await;
    let component = std::fs::read(folder.join("extension.wasm")).unwrap();
    std::fs::write(folder.join("extension.wasm"), b"not wasm").unwrap();
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert_eq!(upgraded(), "0.0.3\n");
    assert!(kept().ends_with(" it does not load\n"), "{}", kept());
    std::fs::write(folder.join("extension.wasm"), component).unwrap();
    set_upgraded("x y\n");
    assert_eq!(live(&site, "/", "").await.status(), 200);
    assert_eq!(upgraded(), "x y\n");
    assert_eq!(log_table(&config).await, php);
    // A statement the reader refuses fails the activation.
    assert_eq!(location(&act("deactivate").await), done("deactivate"));
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'invalid' WHERE option_name = 'ext_hooks'",
    )
    .await;
    assert!(location(&act("activate").await).contains("error=true"));
    // An own table whose name ends as another installation's core table's.
    let manifest = std::fs::read_to_string(folder.join("hyscribe.ext.toml")).unwrap();
    let shop = manifest.replace(
        "own = [\"ext_log\", \"ext_lookup\"]",
        "own = [\"shop_links\"]",
    );
    std::fs::write(folder.join("hyscribe.ext.toml"), shop).unwrap();
    crate::extensions::tests::approve_every(&installed::find(plugins.path(), FILE).unwrap());
    raw_sql(
        &config,
        "CREATE TABLE wp_shop_options (a int); CREATE TABLE wp_shop_posts (a int)",
    )
    .await;
    let page = page_of(act("activate").await).await;
    assert!(page.contains(ANOTHER_SITE), "{page}");
    raw_sql(
        &config,
        "DROP TABLE wp_ext_log; DROP TABLE wp_shop_options; DROP TABLE wp_shop_posts",
    )
    .await;
}

/// The rows of `sql` in the database `config` names, each value's text or
/// `NULL`, as the text protocol gives them.
async fn rows_of(config: &hyscribe_config::Database, sql: &str) -> Vec<Vec<Option<String>>> {
    use sqlx::{Connection as _, Row as _};
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .database(&config.name)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()));
    let rows = rows.fetch_all(&mut conn).await.unwrap();
    let value = |row: &sqlx::mysql::MySqlRow, i| {
        let bytes = row.try_get_unchecked::<Option<Vec<u8>>, _>(i).unwrap();
        bytes.map(|bytes| String::from_utf8(bytes).unwrap())
    };
    let row = |row: &sqlx::mysql::MySqlRow| (0..row.len()).map(|i| value(row, i)).collect();
    rows.iter().map(row).collect()
}

/// An index the manifest declares on `wp_comments` (ADR 0003's exception) is
/// listed before activation and added by it, kept by deactivation and by an
/// activation that finds it, and dropped by `uninstall`.
#[tokio::test(flavor = "multi_thread")]
async fn a_declared_index_is_added_at_activation() {
    use crate::admin::tests::{SAVES, location, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        "INSERT INTO wp_options (option_name, option_value) VALUES ('ext_hooks', 'index')",
    )
    .await;
    let mode = hyscribe_config::Mode::Primary;
    let writer = Writer::open(&config, mode).await.unwrap();
    let index = async || {
        let shown = "SELECT COLUMN_NAME, NON_UNIQUE FROM information_schema.STATISTICS \
                     WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'wp_comments' \
                     AND INDEX_NAME = 'ext_idx_type' ORDER BY SEQ_IN_INDEX";
        rows_of(&config, shown).await
    };
    let dir = tempfile::tempdir().unwrap();
    let manifest = format!("{MANIFEST}\n[limits]\ncall_ms = 500\nrequest_ms = 2000\n");
    let (site, cookies, plugins) = served_with(
        hyscribe_testkit::saves::name(),
        writer,
        dir.path(),
        &manifest,
    )
    .await;
    let asks = "/hs-admin/plugin-permissions?plugin=hyscribe-test%2Fhyscribe-test.php";
    let screen = page_of(live(&site, asks, &cookies).await).await;
    assert!(screen.contains("Indexes it adds to WordPress"), "{screen}");
    assert!(screen.contains("comments.ext_idx_type(comment_type,comment_post_ID)"));
    let act = async |action: &str| {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        );
        location(&live(&site, &uri, &cookies).await).to_string()
    };
    let columns = ["comment_type", "comment_post_ID"];
    let there = columns.map(|column| vec![Some(column.to_string()), Some("1".to_string())]);
    for (action, kept) in [("activate", "1"), ("deactivate", "1"), ("activate", "")] {
        let done = act(action).await;
        assert!(done.contains(&format!("{action}=true")), "{done}");
        assert_eq!(index().await, there, "{action}");
        let added = "SELECT option_value FROM wp_options WHERE option_name = 'ext'";
        assert_eq!(rows_of(&config, added).await, [[Some(kept.to_string())]]);
    }
    act("deactivate").await;
    let runtime = site.extensions.as_ref().unwrap();
    let find = hyscribe_ext::installed::find;
    let installed = find(plugins.path(), FILE).unwrap();
    let writer = site.writer.as_ref().unwrap();
    let constants = site.constants;
    // Another plugin declares it too: kept while that one is active.
    let other = plugins.path().join("other");
    std::fs::create_dir(&other).unwrap();
    let renamed = manifest
        .replace("id = \"hyscribe-test\"", "id = \"other\"")
        .replace("replaces = \"hyscribe-test/", "replaces = \"other/");
    std::fs::write(other.join("hyscribe.ext.toml"), renamed).unwrap();
    let other = find(plugins.path(), "other/hyscribe-test.php");
    assert_eq!(other.unwrap().manifest.id, "other");
    let other = vec!["other/hyscribe-test.php".to_string()];
    for (active, left) in [(other, there.to_vec()), (Vec::new(), Vec::new())] {
        let uninstalled =
            crate::extensions::uninstall(writer, runtime, &installed, &active, constants);
        assert_eq!(uninstalled.await, Ok(()));
        assert_eq!(index().await, left, "{active:?}");
    }
}

/// ADR 0025 end to end, through the test extension: activated in the `rows`
/// state it makes its table and writes the rows the plugin it stands in
/// for writes, with the helpers and a prepared statement, in the action; a
/// page view's statements read the whole core tables on the read session,
/// write the own table in a transaction of their own, are refused what the
/// grant does not give, and read the personal columns once it does.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_statements_run_end_to_end() {
    use crate::admin::tests::{SAVES, location, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        "DROP TABLE IF EXISTS wp_ext_log; \
         INSERT INTO wp_options (option_name, option_value) VALUES ('ext_hooks', 'rows')",
    )
    .await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    // The statements' time is the call's: a loaded database must not end the
    // activation at the default 50 ms.
    let manifest = format!("{MANIFEST}\n[limits]\ncall_ms = 500\nrequest_ms = 2000\n");
    let (site, cookies, plugins) = served_with(
        hyscribe_testkit::saves::name(),
        writer,
        dir.path(),
        &manifest,
    )
    .await;
    let act = async |action: &str| {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        );
        location(&live(&site, &uri, &cookies).await).to_string()
    };
    let done =
        |action| format!("{SITE}/hs-admin/plugins?{action}=true&plugin_status=all&paged=1&s=");
    assert_eq!(act("activate").await, done("activate"));
    let text = |text: &str| Some(text.to_string());
    let logged = "SELECT * FROM wp_ext_log ORDER BY id";
    assert_eq!(
        rows_of(&config, logged).await,
        [
            [
                text("1"),
                text("2026-12-01 10:00:00"),
                text("warn"),
                text("from insert")
            ],
            [
                text("2"),
                text("2026-12-01 10:00:01"),
                text("debug"),
                text("from query")
            ],
            [
                text("3"),
                text("2026-12-01 10:00:02"),
                text("info"),
                text("from replace")
            ],
        ]
    );
    let filter = async |hook: &'static str, query: &str, args: Vec<Value>| {
        let now = site.reloaded().await.unwrap();
        let running = crate::extensions::request(&now, "/").unwrap();
        let query = Value::String(query.as_bytes().to_vec());
        let answered =
            tokio::task::spawn_blocking(move || running.request.filter(hook, query, &args));
        String::from_utf8(answered.await.unwrap().to_php_string()).unwrap()
    };
    let sql = async |_: &std::sync::Arc<crate::Site>, query: &str, args: Vec<Value>| {
        filter("ext_sql", query, args).await
    };
    let one = vec![Value::Int(1)];
    assert_eq!(
        sql(
            &site,
            "SELECT ID, post_title FROM wp_posts WHERE ID = %d",
            one.clone()
        )
        .await,
        "() rows=[[Some(\"1\"), Some(\"Hello world!\")]] error=\"\" \
         query=\"SELECT `ID`, `post_title` FROM `wp_posts` \
         WHERE ((`ID` = 1) AND (NOT (`wp_posts`.`post_type` <=> ?)))\" id=0 affected=0 num=1"
    );
    let personal = "SELECT comment_author_email FROM wp_comments";
    assert!(
        sql(&site, personal, vec![])
            .await
            .contains("error=\"comment_author_email needs [database] personal\""),
    );
    let stacked = sql(
        &site,
        "SELECT 1 FROM wp_ext_log; DROP TABLE wp_ext_log",
        vec![],
    )
    .await;
    assert!(stacked.starts_with("() rows=[] error=\""), "{stacked}");
    assert!(
        stacked.ends_with("query=\"\" id=0 affected=0 num=0"),
        "{stacked}"
    );
    let deleted = sql(
        &site,
        "DELETE FROM wp_ext_log WHERE id = %d",
        vec![Value::Int(3)],
    )
    .await;
    assert!(deleted.contains("affected=1"), "{deleted}");
    assert_eq!(rows_of(&config, logged).await.len(), 2);
    // `[database] personal`, approved at the next activation, reads them.
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'none' WHERE option_name = 'ext_hooks'",
    )
    .await;
    assert_eq!(act("deactivate").await, done("deactivate"));
    let folder = plugins.path().join("hyscribe-test");
    let manifest = std::fs::read_to_string(folder.join("hyscribe.ext.toml")).unwrap();
    let granted = manifest.replace(
        "read = [\"posts\", \"comments\", \"options\", \"usermeta\", \"users\"]",
        "read = [\"posts\", \"comments\", \"options\", \"usermeta\", \"users\"]\npersonal = true",
    );
    std::fs::write(folder.join("hyscribe.ext.toml"), granted).unwrap();
    crate::extensions::tests::approve_every(&installed::find(plugins.path(), FILE).unwrap());
    assert_eq!(act("activate").await, done("activate"));
    assert_eq!(
        sql(&site, personal, vec![]).await,
        "() rows=[[Some(\"wapuu@wordpress.example\")]] error=\"\" \
         query=\"SELECT `comment_author_email` FROM `wp_comments`\" id=0 affected=0 num=1"
    );
    // The helpers answer and write what PHP's do over the column character
    // sets and lengths of `reference/db/fields.sql` (`fields-golden.sh`).
    let golden = [
        include_str!("../../../../tests/golden/db-fields.tsv"),
        include_str!("../../../../tests/golden/db-fields-mysql.tsv"),
    ][usize::from(hyscribe_testkit::mysql())];
    let cases = include_str!("../../../../../../reference/db/fields.list");
    let create = include_str!("../../../../../../reference/db/fields.sql");
    for case in cases.lines().filter(|line| !line.starts_with('#')) {
        let cells: Vec<&str> = case.split('\t').collect();
        let name = cells[0];
        if name != "missing" {
            raw_sql(
                &config,
                &format!("DROP TABLE IF EXISTS wp_ext_fields; {create}"),
            )
            .await;
        }
        let args = cells[2..8]
            .iter()
            .map(|cell| Value::String(cell.as_bytes().to_vec()));
        let answered = filter("ext_fields", cells[1], args.collect()).await;
        let (answer, error) = answered.split_once('\t').unwrap();
        let rows = match name {
            "missing" => Vec::new(),
            _ => rows_of(&config, "SELECT * FROM wp_ext_fields ORDER BY id").await,
        };
        let row = |row: &Vec<Option<String>>| {
            let values = row.iter().map(|value| value.as_deref().unwrap_or("\\N"));
            values.collect::<Vec<_>>().join("\t")
        };
        let rows = rows.iter().map(row).collect::<Vec<_>>().join("\n");
        let php = golden
            .lines()
            .find(|line| line.starts_with(&format!("{name}\t")));
        let php: Vec<&str> = php.unwrap().split('\t').collect();
        let php_rows = String::from_utf8(hyscribe_testkit::unhex(php[3])).unwrap();
        assert_eq!((answer, rows), (php[1], php_rows), "{name}");
        // A value only the server's conversion checks is refused with a reason of its own.
        if cells[8] != "refused" {
            assert_eq!(
                error.replace(
                    &format!("{}.", hyscribe_testkit::saves::name()),
                    "wordpress."
                ),
                php[2],
                "{name}"
            );
        }
    }
    // The shape of a table, as PHP's `SHOW TABLES LIKE`, `SHOW COLUMNS ...
    // LIKE` and `SHOW INDEX` answer it (`reference/db/shape-golden.sh`), asked
    // on a page view and by an activation.
    let shapes = include_str!("../../../../tests/golden/db-shape.tsv");
    let create = include_str!("../../../../../../reference/db/shape.sql");
    let cases = include_str!("../../../../../../reference/db/shape.list");
    let mut php = shapes.lines();
    for case in cases.lines().filter(|line| !line.starts_with('#')) {
        let cells: Vec<&str> = case.split('\t').collect();
        let sql = match cells[0] {
            "gone" => "DROP TABLE IF EXISTS wp_ext_fields".to_string(),
            _ => format!("DROP TABLE IF EXISTS wp_ext_fields; {create}"),
        };
        raw_sql(&config, &sql).await;
        let args = cells[1..3]
            .iter()
            .map(|cell| Value::String(cell.as_bytes().to_vec()))
            .collect();
        let answered = filter("ext_db", "shape", args).await;
        let scratch = format!("{}.", hyscribe_testkit::saves::name());
        let answered = answered.replace(&scratch, "wordpress.");
        let golden = php.next().unwrap();
        let (name, shown) = golden.split_once('\t').unwrap();
        assert_eq!((cells[0], answered.as_str()), (name, shown));
        if cells[0] == "there" {
            raw_sql(
                &config,
                "UPDATE wp_options SET option_value = 'shape' WHERE option_name = 'ext_hooks'",
            )
            .await;
            assert_eq!(act("deactivate").await, done("deactivate"));
            assert_eq!(act("activate").await, done("activate"));
            let kept = "SELECT option_value FROM wp_options WHERE option_name = 'ext_locale'";
            assert_eq!(
                rows_of(&config, kept).await,
                [[Some(shown.to_string())]],
                "{name}"
            );
        }
    }
    assert_eq!(php.next(), None);
    raw_sql(&config, "DROP TABLE wp_ext_log; DROP TABLE wp_ext_fields").await;
}

/// An activation, with the posts and options the extension writes in the
/// action, shows to the next read of them.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_shows_to_the_next_read() {
    let saves = super::super::tests::Scratch::load().await;
    let (dir, _folder) = plugins();
    let mut write = saves.writer.begin().await.unwrap();
    let hooks = Value::String(b"posts".to_vec());
    update_option(&mut write, "ext_hooks", &hooks, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let site = Unread(
        Default::default(),
        false,
        Some(Runtime::new(dir.path(), dir.path())),
        None,
    );
    let seen = async || {
        let items = saves.db.posts_of_type("ext_item").await.unwrap().len();
        let active = saves.db.option("ext_active").await.unwrap().is_some();
        (
            items,
            active,
            saves.db.option("active_plugins").await.unwrap(),
        )
    };
    let get = format!("action=activate&plugin={FILE}&plugin_status=all&paged=1&s=");
    let activate = handler("plugins", b"activate").unwrap();
    let activated = saves.run((activate, &site), (&get, ""));
    let (was, now) = hyscribe_testkit::cache::through(&saves.db, seen, activated).await;
    assert_eq!((was.0, was.1), (0, false));
    assert!(now.0 > 0 && now.1 && now.2 != was.2);
}

/// ADR 0025's database account per extension, end to end: made at
/// activation for the grants approved, a page view's statements run as it
/// (a grant taken from it by hand is the server's refusal), made again when
/// a changed grant is approved and at every start, dropped at deactivation
/// and by a start that finds the extension inactive; one that cannot be
/// made stops the activation, and the statements fail closed without it.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_account_holds_its_grants() {
    use crate::admin::tests::{SAVES, location, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let root = hyscribe_config::Database {
        user: "root".into(),
        password: hyscribe_config::Secret::new("reference-only"),
        ..config.clone()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        "DROP TABLE IF EXISTS wp_ext_log; \
         INSERT INTO wp_options (option_name, option_value) VALUES ('ext_hooks', 'rows')",
    )
    .await;
    let writer = Writer::open(&root, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let accounts = writer.as_ref().unwrap().accounts(&root).await.unwrap();
    let name = accounts.name("hyscribe-test");
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    // A loaded machine's DDL and connections may take more than 50 ms.
    let manifest = plugins.path().join("hyscribe-test/hyscribe.ext.toml");
    let roomy = std::fs::read_to_string(&manifest).unwrap()
        + "\n[limits]\ncall_ms = 500\nrequest_ms = 2000\n";
    std::fs::write(&manifest, roomy).unwrap();
    let found = installed::find(plugins.path(), FILE).unwrap();
    crate::extensions::tests::approve_every(&found);
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let (site, unmade) = site.with_accounts(Some(accounts)).await;
    assert_eq!(unmade, "");
    let mut site = std::sync::Arc::new(site);
    let act = async |site: &std::sync::Arc<crate::Site>, action: &str| {
        let nonce = session_nonce(site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        );
        live(site, &uri, &cookies).await
    };
    let done =
        |action| format!("{SITE}/hs-admin/plugins?{action}=true&plugin_status=all&paged=1&s=");
    let sql = async |site: &std::sync::Arc<crate::Site>, query: &str| {
        let now = site.reloaded().await.unwrap();
        let running = crate::extensions::request(&now, "/").unwrap();
        let query = Value::String(query.as_bytes().to_vec());
        let answered =
            tokio::task::spawn_blocking(move || running.request.filter("ext_sql", query, &[]));
        String::from_utf8(answered.await.unwrap().to_php_string()).unwrap()
    };
    let users = format!("SELECT COUNT(*) FROM mysql.user WHERE User = '{name}'");
    let exists = async || rows_of(&root, &users).await == [[Some("1".to_string())]];
    let grants = async || {
        let granted = format!(
            "SELECT TABLE_NAME, PRIVILEGE_TYPE FROM information_schema.TABLE_PRIVILEGES \
             WHERE GRANTEE = '''{name}''@''%''' UNION ALL SELECT TABLE_NAME, \
             CONCAT(PRIVILEGE_TYPE, ' of ', COUNT(*), ' columns') \
             FROM information_schema.COLUMN_PRIVILEGES WHERE GRANTEE = '''{name}''@''%''' \
             GROUP BY TABLE_NAME, PRIVILEGE_TYPE ORDER BY 1, 2"
        );
        let rows = rows_of(&root, &granted).await;
        let row = |row: &Vec<Option<String>>| row.iter().flatten().cloned().collect::<Vec<_>>();
        rows.iter()
            .map(row)
            .map(|row| row.join(" "))
            .collect::<Vec<_>>()
    };
    // `ext_fields`, written, is not there yet.
    let own = ["CREATE", "DELETE", "INSERT", "SELECT", "UPDATE"];
    // Without `[database] personal`, all but the personal columns; the row
    // scoped tables (`options`, `postmeta`, `usermeta`, `users`) not at all.
    let mut whole = vec!["wp_comments SELECT of 12 columns".to_string()];
    whole.extend(own.map(|privilege| format!("wp_ext_log {privilege}")));
    whole.extend(own.map(|privilege| format!("wp_ext_lookup {privilege}")));
    whole.push("wp_posts SELECT of 22 columns".to_string());

    assert_eq!(location(&act(&site, "activate").await), done("activate"));
    assert!(exists().await);
    assert_eq!(grants().await, whole);
    // A decision on the permissions screen makes the account again for
    // what is approved (ADR 0032).
    let decide = async |site: &std::sync::Arc<crate::Site>, refused: &str, password: &str| {
        let found = installed::find(plugins.path(), FILE).unwrap();
        let sha = found.sha256.clone();
        let all = hyscribe_ext::items::of(&found.manifest);
        let approve: String = all
            .iter()
            .filter(|item| *item != refused)
            .map(|item| format!("&approve%5B%5D={}", text(&urlencode(item.as_bytes()))))
            .collect();
        // The page a page permission was shown holding: none.
        let pages: String = all
            .iter()
            .filter(|item| *item != refused)
            .filter_map(|item| item.strip_prefix(hyscribe_ext::decisions::PAGES))
            .map(|option| format!("&page%5Btemplates.pages%3A{option}%5D=0"))
            .collect();
        let nonce = session_nonce(site, &cookies, &format!("plugin-permissions_{FILE}")).await;
        let body = format!("_wpnonce={nonce}&package={sha}&pwd={password}{approve}{pages}");
        let uri = "/hs-admin/plugin-permissions?plugin=hyscribe-test%2Fhyscribe-test.php";
        // Through the router that reloads the site, as `serve` serves it.
        let request = axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .header(axum::http::header::COOKIE, &cookies)
            .header(
                axum::http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(axum::body::Body::from(body))
            .unwrap();
        let response = tower::ServiceExt::oneshot(crate::live(site.clone()), request);
        assert_eq!(response.await.unwrap().status(), 302);
    };
    decide(&site, "database.read:comments", "").await;
    assert_eq!(grants().await, whole[1..]);
    decide(&site, "", "reference-only-password").await;
    assert_eq!(grants().await, whole);
    let post = "SELECT ID FROM wp_posts WHERE ID = 1";
    assert!(sql(&site, post).await.contains("rows=[[Some(\"1\")]]"));
    let deleted = sql(&site, "DELETE FROM wp_ext_log WHERE id = 3").await;
    assert!(deleted.contains("affected=1"), "{deleted}");
    // DDL, the main account's.
    let emptied = sql(&site, "TRUNCATE wp_ext_log").await;
    assert!(emptied.contains("error=\"\""), "{emptied}");
    let left = async || rows_of(&config, "SELECT message FROM wp_ext_log").await;
    assert_eq!(left().await, Vec::<Vec<_>>::new());
    // Its transactions: kept when committed, undone by an error, a trap, a
    // timeout and a return that leaves one open.
    for how in ["keep", "error", "trap", "loop", "left"] {
        let now = site.reloaded().await.unwrap();
        let running = crate::extensions::request(&now, "/").unwrap();
        let ended = tokio::task::spawn_blocking(move || {
            let how = [Value::String(how.into())];
            let query = Value::String("transaction".into());
            running.request.filter("ext_sql", query, &how);
        });
        ended.await.unwrap();
        assert_eq!(left().await, [[Some("keep".to_string())]], "{how}");
    }
    raw_sql(
        &root,
        &format!("REVOKE SELECT (ID) ON wp_posts FROM '{name}'@'%'"),
    )
    .await;
    let refused = sql(&site, post).await;
    let denied = format!("SELECT command denied to user '{name}'@");
    assert!(refused.contains(&denied), "{refused}");
    // A row scoped table's statement runs as the main account, checked.
    let blogname = "SELECT option_value FROM wp_options WHERE option_name = 'blogname'";
    let scoped = sql(&site, blogname).await;
    assert!(scoped.contains("HyScribe Default Install"), "{scoped}");
    // A start makes it again, with its grants.
    let writer = site.writer().unwrap();
    let restarted = site.reloaded().await.unwrap();
    let (restarted, unmade) = restarted.with_accounts(writer.accounts(&root).await).await;
    assert_eq!(unmade, "");
    site = std::sync::Arc::new(restarted);
    assert!(sql(&site, post).await.contains("rows=[[Some(\"1\")]]"));
    // A changed grant, approved at the next activation.
    let folder = plugins.path().join("hyscribe-test");
    let manifest = std::fs::read_to_string(folder.join("hyscribe.ext.toml")).unwrap();
    let narrowed = manifest.replace("\"posts\", \"comments\", ", "\"posts\", ");
    std::fs::write(folder.join("hyscribe.ext.toml"), narrowed).unwrap();
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'none' WHERE option_name = 'ext_hooks'",
    )
    .await;
    assert_eq!(location(&act(&site, "activate").await), done("activate"));
    whole.remove(0);
    assert_eq!(grants().await, whole);
    assert_eq!(
        location(&act(&site, "deactivate").await),
        done("deactivate")
    );
    assert!(!exists().await);
    // An inactive one's decision makes none.
    decide(&site, "database.read:posts", "").await;
    assert!(!exists().await);
    decide(&site, "", "reference-only-password").await;
    // A start drops the account of an extension it finds inactive.
    raw_sql(
        &root,
        &format!("CREATE USER '{name}'@'%' IDENTIFIED BY 'x'"),
    )
    .await;
    let reloaded = site.reloaded().await.unwrap();
    let (reloaded, unmade) = reloaded.with_accounts(writer.accounts(&root).await).await;
    assert_eq!(unmade, "");
    site = std::sync::Arc::new(reloaded);
    assert!(!exists().await);
    // An activation that fails after making the account drops it.
    let upgraded = folder.join(installed::UPGRADED);
    let _ = std::fs::remove_file(&upgraded);
    std::fs::create_dir(&upgraded).unwrap();
    let failed = act(&site, "activate").await;
    assert_ne!(failed.status(), 302);
    assert!(!exists().await);
    std::fs::remove_dir(&upgraded).unwrap();
    // Accounts that cannot log in: the activation stops, and a start leaves
    // the extension's statements failing.
    let unreachable = hyscribe_config::Database {
        port: 1,
        ..root.clone()
    };
    let failing = site.reloaded().await.unwrap();
    let (failing, _) = failing
        .with_accounts(writer.accounts(&unreachable).await)
        .await;
    let failing = std::sync::Arc::new(failing);
    let stopped = page_of(act(&failing, "activate").await).await;
    assert!(stopped.contains(NO_ACCOUNT), "{stopped}");
    raw_sql(
        &config,
        "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
         WHERE option_name = 'active_plugins'",
    )
    .await;
    crate::extensions::tests::approve_every(&installed::list(plugins.path()).remove(0));
    let failing = site.reloaded().await.unwrap();
    let (failing, unmade) = failing
        .with_accounts(writer.accounts(&unreachable).await)
        .await;
    assert!(
        unmade.starts_with("extension hyscribe-test: no database account: "),
        "{unmade}"
    );
    let failing = std::sync::Arc::new(failing);
    // A decision whose account cannot be made is kept, and logged.
    decide(&failing, "database.read:comments", "").await;
    let closed = sql(&failing, post).await;
    assert!(
        closed.contains("the extension has no database account"),
        "{closed}"
    );
    assert!(!exists().await);
    // A site without them, as shadow mode and `off` start.
    let (plain, unmade) = site.reloaded().await.unwrap().with_accounts(None).await;
    assert_eq!((plain.accounts.is_none(), unmade.as_str()), (true, ""));
    raw_sql(&config, "DROP TABLE wp_ext_log").await;
}

/// The Connectors screen counts an installed extension as the plugin it
/// stands in for: one standing in for Akismet is shown installed, as PHP's
/// screen shows Akismet from the oracle's plugins folder.
#[tokio::test(flavor = "multi_thread")]
async fn connectors_see_the_plugin_an_extension_stands_in_for() {
    use crate::admin::tests::{page_of, send};
    let dir = tempfile::tempdir().unwrap();
    let manifest = MANIFEST.replace(
        "replaces = \"hyscribe-test/hyscribe-test.php\"",
        "replaces = \"akismet/akismet.php\"",
    );
    assert_ne!(manifest, MANIFEST);
    let (site, cookies, _plugins) = served_with("wordpress", None, dir.path(), &manifest).await;
    let response = send(&site, "GET", "/hs-admin/options-connectors", &cookies, None).await;
    assert_eq!(response.status(), 200);
    let page = page_of(response).await;
    assert!(page.contains("akismet.php\",\"isInstalled\":true"));
}

mod accounts;
mod addon;
mod admin_scripts;
mod ajax;
mod boxes;
pub(crate) mod classic;
/// API clients with WooCommerce's REST API keys, against PHP's.
mod clients;
/// The cookies and headers extensions send and read, against PHP's, and
/// what the page cache keeps of them.
mod default_terms;
mod downloads;
mod duplicates;
mod form_checks;
mod frame;
mod headers;
mod lists;
mod own_caps;
mod own_tables;
mod row_actions;
mod save_reads;
mod staff;
mod switched;
mod terms;
mod titles;
mod unrun;

/// The Users screen's hooks and the `illegal_user_logins` filter of the test
/// extension, against PHP's (`reference/plugins/users-golden.sh`).
mod users;

mod keeps;
mod user_hooks;
mod user_lists;
/// The test extension's post types and taxonomies are served as PHP serves
/// the plugin's, under three permalink structures (`reference/catalog/golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_post_types_are_served_as_php_s() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    use sha2::{Digest, Sha256};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let content = include_str!("../../../../../../reference/catalog/content.sql");
    crate::tests::private_views::execute(&config, content).await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let golden = include_str!("../../../../tests/golden/catalog.tsv");
    let mut failures = Vec::new();
    for (state, structure) in [
        ("plain", ""),
        ("pretty", "/%postname%/"),
        ("front", "/blog/%postname%/"),
    ] {
        let mut write = writer.begin().await.unwrap();
        let structure = Value::String(structure.into());
        update_option(&mut write, "permalink_structure", &structure, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let rows = golden
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>());
        let mut hashed = 0;
        for row in rows.filter(|row| row[0] == state) {
            let response = live(&site, row[1], "").await;
            let header = |name: &str| {
                let value = response.headers().get(name);
                value
                    .map_or("", |value| value.to_str().unwrap())
                    .to_string()
            };
            let mut ours = vec![
                response.status().as_str().to_string(),
                header("content-type"),
                header("location"),
                header("x-redirect-by"),
            ];
            // Core's canonical redirects lack the type `WP::send_headers()` sends.
            if row[5] == "WordPress" {
                ours[1] = row[3].to_string();
            }
            let what = format!("{state} {}", row[1]);
            if ours != row[2..6] {
                failures.push(format!("{what}: {ours:?}"));
            }
            let page = page_of(response).await;
            if let Some(hash) = row[6].strip_prefix("sha256:") {
                hashed += 1;
                let ours = crate::tests::as_wordpress(page);
                let digest: String = Sha256::digest(ours.as_bytes())
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                if digest != hash {
                    // PHP's page, when recorded here, shows where ours differs.
                    let kept = format!("../../target/pages/catalog/{state}-{hashed}.html");
                    let php = std::fs::read_to_string(kept).unwrap_or_default();
                    let at = crate::tests::first_difference(&php, &ours);
                    failures.push(format!("{what}: {at}"));
                }
            } else {
                let php = String::from_utf8(hyscribe_testkit::unhex(row[6])).unwrap();
                if page != php {
                    let at = crate::tests::first_difference(&php, &page);
                    failures.push(format!("{what}: {at}"));
                }
            }
        }
    }
    // A draft of an extension's type: a visitor finds none, the user who
    // may edit it previews it, by its query var or by `p`, and a
    // hierarchical type's by its path.
    for (structure, uri, title) in [
        ("", "/?ext_product=draft-mug", "Draft Mug"),
        ("", "/?post_type=ext_product&p=953", "Draft Mug"),
        ("/%postname%/", "/ext-product/draft-mug/", "Draft Mug"),
        ("/%postname%/", "/ext-docs/guide/wip/", "Wip"),
    ] {
        let mut write = writer.begin().await.unwrap();
        let structure = Value::String(structure.into());
        update_option(&mut write, "permalink_structure", &structure, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let visitor = live(&site, uri, "").await;
        assert_eq!(visitor.status(), 404, "{uri}");
        assert!(!page_of(visitor).await.contains(title), "{uri}");
        let author = live(&site, uri, &cookies).await;
        assert_eq!(author.status(), 200, "{uri}");
        assert!(page_of(author).await.contains(title), "{uri}");
    }
    // Without the table a page reads, the page is the error page, not a
    // partial one; a taxonomy asked for with no term is the front page.
    let mut write = writer.begin().await.unwrap();
    let plain = Value::String(Vec::new());
    update_option(&mut write, "permalink_structure", &plain, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let query_less = live(&site, "/?taxonomy=ext_product_cat", "").await;
    assert_eq!(query_less.status(), 200);
    let execute = |sql: &'static str| {
        let config = &config;
        async move { crate::tests::private_views::execute(config, sql).await }
    };
    for (table, uris) in [
        (
            "posts",
            [
                "/?ext_doc=guide/intro",
                "/?ext_product=blue-shirt",
                "/?post_type=ext_product",
                "/?ext_product_cat=clothing",
            ]
            .as_slice(),
        ),
        ("terms", ["/?ext_product_cat=clothing"].as_slice()),
        (
            "comments",
            [
                "/?ext_product=blue-shirt&feed=rss2",
                "/?ext_product=nothing-here&feed=rss2",
            ]
            .as_slice(),
        ),
    ] {
        execute(match table {
            "posts" => "RENAME TABLE wp_posts TO wp_posts_away",
            "terms" => "RENAME TABLE wp_terms TO wp_terms_away",
            _ => "RENAME TABLE wp_comments TO wp_comments_away",
        })
        .await;
        hyscribe_db::cache::flush(&config);
        for uri in uris {
            assert_eq!(live(&site, uri, "").await.status(), 500, "{table} {uri}");
        }
        execute(match table {
            "posts" => "RENAME TABLE wp_posts_away TO wp_posts",
            "terms" => "RENAME TABLE wp_terms_away TO wp_terms",
            _ => "RENAME TABLE wp_comments_away TO wp_comments",
        })
        .await;
        hyscribe_db::cache::flush(&config);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The test extension's endpoints and tags (SDK 0.9): each request of
/// `reference/endpoints/requests.list` is answered with PHP's status, type
/// and body, the endpoints' query vars as it sets them
/// (`reference/endpoints/golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_endpoints_give_their_query_vars() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let mut write = writer.begin().await.unwrap();
    let on = Value::String(b"1".to_vec());
    update_option(&mut write, "ext_endpoints", &on, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let golden = include_str!("../../../../tests/golden/extension-endpoint-pages.tsv");
    let mut failures = Vec::new();
    let mut seen = 0;
    for (state, structure) in [("plain", ""), ("pretty", "/%postname%/")] {
        let mut write = writer.begin().await.unwrap();
        let structure = Value::String(structure.into());
        update_option(&mut write, "permalink_structure", &structure, None)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let rows = golden
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>());
        for row in rows.filter(|row| row[0] == state) {
            let response = live(&site, row[1], "").await;
            let status = response.status().as_str().to_string();
            let kind = response.headers().get("content-type");
            let kind = kind.map_or("", |value| value.to_str().unwrap()).to_string();
            let page = page_of(response).await;
            let php = String::from_utf8(hyscribe_testkit::unhex(row[4])).unwrap();
            if (status.as_str(), kind.as_str(), page.as_str()) != (row[2], row[3], php.as_str()) {
                failures.push(format!("{state} {}: {status} {kind} {page:.200}", row[1]));
            }
            seen += 1;
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(seen, golden.lines().count());
}

/// An answer with no status of its own (SDK 0.9's `PAGE_STATUS`) keeps the
/// status `handle_404()` set before `template_redirect`, the 404 of a page
/// found missing, as PHP's `exit` leaves it; a `status_header( 200 )` of
/// its own stays 200 on the same page. Worked out from `WP::main()`
/// (`handle_404()` before `template_redirect`), `status_header()` (the last
/// header of the name wins) and the test plugin's `core` and `keep` maps; the
/// PHP recordings of `extension-front.tsv` hold only pages that exist.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_without_a_status_keeps_the_pages_own() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut got = Vec::new();
    for uri in [
        "/?ext_map=core",
        "/?ext_map=core&name=missing-post",
        "/?ext_map=keep",
        "/?ext_map=keep&name=missing-post",
    ] {
        let response = live(&site, uri, "").await;
        got.push((response.status().as_u16(), page_of(response).await));
    }
    let expected = [(200, "core"), (404, "core"), (200, "keep"), (200, "keep")];
    let expected: Vec<(u16, String)> = expected.iter().map(|(n, s)| (*n, (*s).into())).collect();
    assert_eq!(got, expected);
}

/// The `<i class="ext-bc">` spans of a page, or of the rendered content a
/// REST answer holds, one a line, as `reference/plugins/blocks-golden.sh`
/// keeps them.
fn card_spans(page: &str) -> String {
    let text = match page.contains("\"content\":{") {
        true => {
            let json = hyscribe_phpser::json_decode(page.as_bytes()).unwrap();
            let rendered = json.get_path(&["content", "rendered"]).unwrap();
            String::from_utf8(rendered.to_php_string()).unwrap()
        }
        false => page.to_string(),
    };
    let mut found = Vec::new();
    for piece in text.split("<i class=\"ext-bc\">").skip(1) {
        let inside = piece.split("</i>").next().unwrap_or_default();
        found.push(format!("<i class=\"ext-bc\">{inside}</i>"));
    }
    found.join("\n")
}

/// What `reference/plugins/compose-golden.sh` keeps of a page or of a REST
/// answer's content.
fn composed_blocks(page: &str) -> String {
    let json = hyscribe_phpser::json_decode(page.as_bytes());
    let rendered = json.and_then(|json| {
        let rendered = json.get_path(&["content", "rendered"])?;
        String::from_utf8(rendered.to_php_string()).ok()
    });
    let text = rendered.as_deref().unwrap_or(page);
    let end = "<!--/each-->";
    let (from, to) = (text.find("<!--each-->"), text.rfind(end));
    let (from, to) = (from.unwrap_or_default(), to.map_or(0, |at| at + end.len()));
    text.get(from..to).unwrap_or_default().to_string()
}

/// A page's blocks and block supports' style against a row of
/// `extension-compose.tsv` or `extension-loops.tsv`: where they part.
async fn composed_differs(site: &std::sync::Arc<crate::Site>, row: &str) -> Option<String> {
    let mut fields = row.split('\t');
    let path = fields.next().unwrap();
    let mut php = || {
        let hex = fields.next().unwrap();
        crate::tests::as_hyscribe(String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap())
    };
    let (blocks, style) = (php(), php());
    let page = crate::admin::tests::page_of(live(site, path, "").await).await;
    let ours = composed_blocks(&page);
    let end = "</style>";
    let start = "<style id=\"core-block-supports-inline-css\">";
    let printed = page.find(start).map_or("", |at| {
        let rest = page.get(at..).unwrap();
        rest.get(..rest.find(end).unwrap() + end.len()).unwrap()
    });
    [(blocks.as_str(), ours.as_str()), (&style, printed)]
        .iter()
        .find(|(php, ours)| php != ours)
        .map(|(php, ours)| format!("{path}: {}", crate::tests::first_difference(php, ours)))
}

/// The default install in the scratch database with the test extension
/// active and `state` in, its folders kept by what comes with it.
async fn plugin_site(
    state: &str,
) -> (
    hyscribe_config::Database,
    [tempfile::TempDir; 2],
    std::sync::Arc<crate::Site>,
) {
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(&config, state).await;
    let active = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'";
    raw_sql(&config, active).await;
    hyscribe_db::cache::flush(&config);
    let dir = tempfile::tempdir().unwrap();
    let opened = Writer::open(&config, hyscribe_config::Mode::Primary).await;
    let (site, _, plugins) = served_full(
        hyscribe_testkit::saves::name(),
        Some(opened.unwrap().unwrap()),
        dir.path(),
        (MANIFEST, true),
    )
    .await;
    let found = hyscribe_ext::installed::find(plugins.path(), FILE).unwrap();
    hyscribe_ext::installed::approve(&found).unwrap();
    let site = std::sync::Arc::new(site.reloaded().await.unwrap());
    (config, [dir, plugins], site)
}

/// A block that gives its inner blocks a query gives core's blocks of the
/// query loop theirs, `query_loop_block_query_vars` is handed PHP's
/// arguments and its answers find what PHP finds, and the block supports
/// style the block (`reference/plugins/loops-golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_block_gives_a_query() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let state = concat!(
        include_str!("../../../../../../reference/plugins/loops.sql"),
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'loops', 'auto');",
    );
    let (config, _dirs, mut site) = plugin_site(state).await;
    let golden = include_str!("../../../../tests/golden/extension-loops.tsv");
    let (mut seen, mut differ) = (0, Vec::new());
    for row in golden.lines() {
        if row.starts_with("/?page_id=7736\t") {
            // The shop's types, products and terms.
            raw_sql(
                &config,
                include_str!("../../../../../../reference/catalog/content.sql"),
            )
            .await;
            hyscribe_db::cache::flush(&config);
            site = std::sync::Arc::new(site.reloaded().await.unwrap());
        }
        differ.extend(composed_differs(&site, row).await);
        seen += 1;
    }
    assert!(differ.is_empty(), "{}", differ.join("\n\n"));
    assert_eq!(seen, 12);
}

/// An answer to `query_loop_block_query_vars` finds a visitor no draft and no
/// private post, whatever statuses or types it names; one that reads a meta
/// key the manifest does not name is left out.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_query_keeps_to_what_the_visitor_may_see() {
    use crate::admin::tests::page_of;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let cases = ["none", "secret", "hidden", "any", "kinds", "odd", "ids"];
    let blocks = cases.iter().map(|ext| {
        format!(
            r#"<!-- wp:hyscribe-test/loop {{"queryId":1,"query":{{"perPage":9,"offset":0,"postType":"post","order":"desc","orderBy":"date","sticky":"ignore","inherit":false,"ext":"{ext}"}}}} --><!-- wp:post-template --><!-- wp:post-title /--><!-- /wp:post-template --><!-- wp:query-total /--><!-- /wp:hyscribe-test/loop -->"#
        )
    });
    let state = format!(
        "{}INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'loops', 'auto');
        UPDATE wp_posts SET post_content = '{}' WHERE ID = 7731;",
        include_str!("../../../../../../reference/plugins/loops.sql"),
        blocks.collect::<String>()
    );
    let (_, _dirs, site) = plugin_site(&state).await;
    let page = page_of(live(&site, "/?page_id=7731", "").await).await;
    // Past the page's own title.
    let (_, content) = page.split_once("entry-content").unwrap();
    let loops: Vec<&str> = content.split("wp-block-query-total\">").collect();
    assert_eq!(loops.len(), cases.len() + 1);
    let titles = |at: usize| -> Vec<&str> {
        let titled = loops[at].split("wp-block-post-title\">").skip(1);
        titled.map(|rest| rest.split('<').next().unwrap()).collect()
    };
    let total = |at: usize| loops[at + 1].split('<').next().unwrap();
    let public = ["Protected: Locked", "Three", "Two", "One", "Hello world!"];
    for (at, ext) in cases.iter().enumerate() {
        let shown: &[&str] = match *ext {
            "none" | "secret" | "any" => &public,
            "ids" => &["Three", "Hello world!", "Two"],
            _ => &[],
        };
        assert_eq!(titles(at), shown, "{ext}");
        let count = format!("{} results found", shown.len());
        assert_eq!(total(at), count, "{ext}");
    }
}

/// A derived state is none without an extension running, at a path that has
/// no callback and where its extension is gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_derived_state_needs_its_extension() {
    use hyscribe_render::site::{Request, Site as _};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (_, _dirs, site) = plugin_site("DO 0;").await;
    let running = crate::extensions::request(&site, "/").unwrap();
    let theme = running.theme.clone();
    theme.begin_blocks((&site, &Request::default()));
    theme.derive(("nobody", 1), "ext", "open").unwrap();
    let served = crate::Site {
        running: Some(running),
        ..(*site).clone()
    };
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let derived = |site: &crate::Site, path: &str| {
            let empty = Value::Array(Vec::new());
            let reads = crate::reads::Reads::new(site, handle.clone());
            reads.extension_derived(&hyscribe_render::Derived {
                namespace: b"ext",
                path: path.as_bytes(),
                contexts: &empty,
                element: &empty,
            })
        };
        assert_eq!(derived(&site, "open"), None);
        assert_eq!(derived(&served, "closed"), None);
        assert_eq!(derived(&served, "open"), None);
    })
    .await
    .unwrap();
}

/// The test extension's blocks are handed the context, the attributes and
/// the parsed inner blocks PHP hands the plugin's, inside a query loop, in
/// post content and in the REST API; its hooked block is put after each post
/// title, last in post content and before the site title as the Block Hooks
/// algorithm puts it, and each filter of the algorithm answers
/// (`reference/plugins/blocks-golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_blocks_get_php_s_context_and_hooked_blocks() {
    use crate::admin::tests::{SAVES, page_of};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        include_str!("../../../../../../reference/plugins/blocks.sql"),
    )
    .await;
    let active = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'";
    raw_sql(&config, active).await;
    hyscribe_db::cache::flush(&config);
    let dir = tempfile::tempdir().unwrap();
    // The extension reads its options through the writer's database, here
    // the test's own, which no other test writes.
    let open = async || {
        let opened = Writer::open(&config, hyscribe_config::Mode::Primary).await;
        opened.unwrap().unwrap()
    };
    let ours = open().await;
    // A deadlock with the site's own statements is tried again.
    let hooks = async |value: Option<&str>| {
        for attempt in 0..5 {
            let tried = async {
                let fail = |error: &dyn std::fmt::Debug| format!("{error:?}");
                let mut write = ours.begin().await.map_err(|e| fail(&e))?;
                match value {
                    Some(value) => {
                        let value = Value::String(value.as_bytes().to_vec());
                        update_option(&mut write, "ext_hooks", &value, None)
                            .await
                            .map_err(|e| fail(&e))?;
                    }
                    None => {
                        delete_option(&mut write, "ext_hooks")
                            .await
                            .map_err(|e| fail(&e))?;
                    }
                }
                write.commit().await.map_err(|e| fail(&e))
            };
            match tried.await {
                Ok(()) => return,
                Err(error) if attempt == 4 => panic!("{error}"),
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(500)).await,
            }
        }
    };
    hooks(Some("blocks")).await;
    let (site, _, plugins) = served_full(
        hyscribe_testkit::saves::name(),
        Some(open().await),
        dir.path(),
        (MANIFEST, true),
    )
    .await;
    let found = hyscribe_ext::installed::find(plugins.path(), FILE).unwrap();
    hyscribe_ext::installed::approve(&found).unwrap();
    let site = std::sync::Arc::new(site.reloaded().await.unwrap());
    let golden = include_str!("../../../../tests/golden/extension-blocks.tsv");
    let mut seen = 0;
    for row in golden.lines().filter_map(|row| row.strip_prefix("cards\t")) {
        let (path, hex) = row.split_once('\t').unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
        let page = page_of(live(&site, path, "").await).await;
        assert_eq!(card_spans(&page), php, "{path}");
        seen += 1;
    }
    // A block rendered for each post it lists, the blocks of a text and the
    // filters of a block's data (`reference/plugins/compose-golden.sh`).
    raw_sql(
        &config,
        include_str!("../../../../../../reference/plugins/compose.sql"),
    )
    .await;
    hyscribe_db::cache::flush(&config);
    hooks(Some("compose")).await;
    let site = std::sync::Arc::new(site.reloaded().await.unwrap());
    let golden = include_str!("../../../../tests/golden/extension-compose.tsv");
    let mut composed = 0;
    for row in golden.lines() {
        assert_eq!(composed_differs(&site, row).await, None);
        composed += 1;
    }
    hooks(None).await;
    assert_eq!((seen, composed), (9, 5));
}

/// Every fault is put in words for the Plugins screen, a long detail cut.
#[test]
fn faults_are_described_for_the_screen() {
    let described = |fault: Fault| crate::extensions::described(&fault);
    let text = |why: &str| why.to_string();
    for (fault, said) in [
        (Fault::Refused(text("bad")), "it was not loaded: bad"),
        (Fault::Trap(text("boom")), "it trapped: boom"),
        (Fault::Timeout, "it ran past its time limit"),
        (
            Fault::Stalled,
            "it was kept waiting past its wall time limit",
        ),
        (Fault::Memory, "it asked for more memory than its limit"),
        (Fault::Guest(text("no")), "it answered an error: no"),
        (
            Fault::Value(text("big")),
            "a value of its could not cross to the host: big",
        ),
        (Fault::Disabled, "it was disabled after too many faults"),
        (Fault::Revoked(text("old")), "it was revoked: old"),
        (
            Fault::Unrecorded(text("disk")),
            "its fault record could not be written: disk",
        ),
    ] {
        assert_eq!(described(fault), said);
    }
    let long = described(Fault::Trap("x".repeat(REASON_LIMIT + 50)));
    assert_eq!(long.len(), "it trapped: ".len() + REASON_LIMIT);
}

/// The taxonomies an extension registers in `init` from a transient and its
/// own table, and which of them exist after each change, are PHP's
/// (`reference/plugins/init-golden.sh`): a change of the transient shows at
/// the next request, one of the table once the host has heard of a write
/// (here another process's, through the stamp file of the object cache).
#[tokio::test(flavor = "multi_thread")]
async fn init_taxonomies_follow_what_the_extension_stored_as_php_s() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let execute = async |sql: &str| crate::tests::private_views::execute(&config, sql).await;
    execute(include_str!("../../../../../../reference/plugins/init.sql")).await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let taxonomies = Value::String(b"taxonomies".to_vec());
    update_option(&mut write, "ext_init", &taxonomies, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    // Another process's write is told by the stamp file, which the object
    // cache keeps whether it is on or not.
    let stamp = dir.path().join("object-cache.stamp");
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    db.configure_cache(Some(hyscribe_db::cache::Settings {
        on: false,
        bytes: 1 << 20,
        ttl: std::time::Duration::from_secs(60),
        stamp: Some(stamp.clone()),
        clock: std::time::Instant::now,
        wall: std::time::SystemTime::now,
        track_commits: false,
    }));
    let touch = |state: &str| {
        let made = dir.path().join("stamp.new");
        std::fs::write(&made, state).unwrap();
        std::fs::rename(&made, &stamp).unwrap();
    };
    let golden = include_str!("../../../../tests/golden/extension-init.tsv");
    let states = include_str!("../../../../../../reference/plugins/init-states.list");
    let mut failures = Vec::new();
    let mut seen = 0;
    for (state, sql) in states
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
    {
        execute(sql).await;
        let rows: Vec<_> = golden
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .filter(|row| row[0] == state)
            .collect();
        let observed = async |row: &Vec<&str>| {
            let response = live(&site, row[1], "").await;
            let status = response.status().as_str().to_string();
            let page = page_of(response).await;
            if row[1].starts_with("/?rest_route=") {
                let names: Vec<&str> = page
                    .split("\"slug\":\"")
                    .skip(1)
                    .filter_map(|part| part.split('"').next())
                    .collect();
                return (status, names.join(","), String::new());
            }
            let title = page.find("<title>").unwrap();
            let title = page.get(title..page.find("</title>").unwrap() + 8).unwrap();
            (status, title.to_string(), body_tag(&page))
        };
        let expected = |row: &Vec<&str>| {
            let hex = |text: &str| String::from_utf8(hyscribe_testkit::unhex(text)).unwrap();
            (row[2].to_string(), hex(row[3]), hex(row[4]))
        };
        touch(state);
        for row in rows {
            seen += 1;
            let ours = observed(&row).await;
            if ours != expected(&row) {
                failures.push(format!("{state} {}: {ours:?}", row[1]));
            }
        }
    }
    // A post type registered without `show_in_rest` reaches the API too,
    // refused as PHP refuses an unexposed type rather than an unknown one.
    let hidden = live(&site, "/?rest_route=/wp/v2/types/ext_item", "").await;
    assert_eq!(hidden.status(), 401);
    assert!(page_of(hidden).await.contains("rest_cannot_read_type"));
    db.configure_cache(None);
    assert_eq!(seen, golden.lines().count());
    assert_eq!(failures, Vec::<String>::new());
}

/// The test extension's store routes (SDK 0.9), each role logged in as its
/// own user of `reference/rest/users.sql`, as PHP answers
/// `reference/rest/own-nonce.list`: its own nonce, sent as `Nonce`, keeps the
/// logged in user on its `[rest] own_nonce` namespace as core's does, a
/// request with neither is a visitor's, a bad one of its own changes
/// nothing core's keeps, and its namespace index is core's. A visitor's
/// nonces of its `guest_nonces` actions follow the session it names, its
/// others and a logged in user's stay theirs, and a token's HMAC is 32 bytes.
#[tokio::test(flavor = "multi_thread")]
async fn the_store_s_own_nonce_is_php_s() {
    use crate::admin::tests::{SAVES, logged_in, nonce_of, session_nonce};
    use crate::tests::private_views;
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let users = include_str!("../../../../../../reference/rest/users.sql");
    let mut conn = crate::admin::media::tests::connect(&config).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(users.to_string()))
        .execute(&mut conn)
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &admin, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &admin).await.status(), 302);
    let (site, _) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let site = std::sync::Arc::try_unwrap(site).ok().unwrap();
    let site = site
        .with_extensions(plugins.path(), plugins.path())
        .with_writer(open().await);
    let site = std::sync::Arc::new(site);
    let mut who = std::collections::BTreeMap::new();
    let own = rest_body(&site, "/?rest_route=/ext/store/nonce", ("", "")).await;
    who.insert("visitor", (0, String::new(), String::new(), own));
    let roles = [
        ("administrator", "admin", 1),
        ("editor", "editor", 701),
        ("author", "author", 702),
        ("contributor", "contributor", 703),
        ("subscriber", "subscriber", 704),
    ];
    for (role, login, user) in roles {
        let cookies = match user {
            1 => admin.clone(),
            _ => private_views::logged_in(&site, login).await,
        };
        let nonce = nonce_of(&site, &cookies, user, "wp_rest").await;
        let target = "/?rest_route=/ext/store/nonce";
        let own = rest_body(&site, target, (&cookies, &nonce)).await;
        assert_eq!(
            own,
            format!("\"{}\"", nonce_of(&site, &cookies, user, "ext_store").await)
        );
        who.insert(role, (user, cookies, nonce, own));
    }
    let golden = include_str!("../../../../../hyscribe-rest/tests/golden/own-nonce.tsv");
    let mut seen = 0;
    for case in hyscribe_testkit::rest_cases(golden) {
        let (user, cookies, nonce, own) = &who[case.who.as_str()];
        let mut request = axum::http::Request::builder()
            .method(case.method.as_str())
            .uri(&case.target)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
        if !cookies.is_empty() {
            request = request.header(axum::http::header::COOKIE, cookies);
            if !case.flag("nononce") {
                request = request.header("x-wp-nonce", nonce);
            }
        }
        if case.flag("ownnonce") {
            request = request.header("nonce", own.trim_matches('"'));
        }
        if case.flag("badnonce") {
            request = request.header("nonce", "0000000000");
        }
        let response = tower::ServiceExt::oneshot(
            crate::live(site.clone()),
            request.body(axum::body::Body::empty()).unwrap(),
        );
        let response = response.await.unwrap();
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        assert_eq!(response.status().as_u16(), case.status, "{what}");
        let masks = match nonce.is_empty() {
            true => Vec::new(),
            false => crate::rest::tests::sent_nonces(&site, *user, cookies, nonce).await,
        };
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(name, value)| {
                let value = crate::rest::tests::unnonced(value.to_str().unwrap(), &masks);
                (name.to_string(), value)
            })
            .collect();
        assert_eq!(
            hyscribe_testkit::rest_headers(&headers),
            own_headers(&case),
            "{what}"
        );
        let ours = crate::admin::tests::page_of(response).await;
        let php = String::from_utf8(case.body.clone()).unwrap();
        if !crate::rest::tests::listed_like(&php, &ours) {
            assert_eq!(ours, php, "{what}");
        }
        seen += 1;
    }
    assert_eq!(seen, 6 * 11);
}

/// Batches of the test extension's routes (SDK 0.9, `reference/rest/batch-extension.list`)
/// answer as PHP answers them for each role: the routes that allow batching,
/// the one that does not, permissions each request's own, a write each
/// request sees the one before it made, a request's own headers, and
/// core's writes between them. The site is put back after each batch.
#[tokio::test(flavor = "multi_thread")]
async fn batches_of_the_extension_s_routes_are_php_s() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let state = include_str!("../../../../../../reference/rest/batch-extension.sql");
    hyscribe_testkit::writes::run_sql(&config, state.to_string())
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let manifest = crate::extensions::tests::wide_manifest();
    let name = hyscribe_testkit::saves::name();
    let (site, cookies, _plugins) = served_with(name, open().await, dir.path(), &manifest).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let rest_nonce = session_nonce(&site, &cookies, "wp_rest").await;
    let masks = crate::rest::tests::sent_nonces(&site, 1, &cookies, &rest_nonce).await;
    let golden = include_str!("../../../../../hyscribe-rest/tests/golden/batch-extension.tsv");
    let mut seen = 0;
    for case in hyscribe_testkit::rest_cases(golden) {
        let visitor = case.who == "visitor";
        crate::admin::media::tests::as_role(&config, &case.who).await;
        let kind = match case.flags.contains("jsonld") {
            true => "application/ld+json; charset=UTF-8",
            false => "application/json",
        };
        let mut request = axum::http::Request::builder()
            .method(case.method.as_str())
            .uri(&case.target)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .header(axum::http::header::CONTENT_TYPE, kind)
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()));
        if !visitor {
            request = request
                .header(axum::http::header::COOKIE, &cookies)
                .header("x-wp-nonce", &rest_nonce);
        }
        let body = axum::body::Body::from(case.sent.clone());
        let response =
            tower::ServiceExt::oneshot(crate::live(site.clone()), request.body(body).unwrap());
        let response = response.await.unwrap();
        let what = format!("{} {} {}", case.who, case.method, case.target);
        let sent = String::from_utf8_lossy(&case.sent).into_owned();
        let what = format!("{what} {sent}");
        assert_eq!(response.status().as_u16(), case.status, "{what}");
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(name, value)| {
                let value = crate::rest::tests::unnonced(value.to_str().unwrap(), &masks);
                (name.to_string(), value)
            })
            .collect();
        assert_eq!(
            hyscribe_testkit::rest_headers(&headers),
            own_headers(&case),
            "{what}"
        );
        let ours = page_of(response).await;
        let php = String::from_utf8(case.body.clone()).unwrap();
        if sent.contains("/wp/v2/posts") {
            // Core's writes carry dates and links of their own: the
            // extension's answers and every status must be PHP's.
            let list = |text: &str| {
                let batch = hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
                batch
                    .get_str("responses")
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .to_vec()
            };
            let (ours, php) = (list(&ours), list(&php));
            assert_eq!(ours.len(), php.len(), "{what}");
            for ((_, ours), (_, php)) in ours.iter().zip(&php) {
                assert_eq!(ours.get_str("status"), php.get_str("status"), "{what}");
                // A core post has an ID; the extension's answers are PHP's.
                if php
                    .get_str("body")
                    .and_then(|body| body.get_str("id"))
                    .is_none()
                {
                    assert_eq!(ours, php, "{what}");
                }
            }
        } else {
            assert_eq!(ours, php, "{what}");
        }
        // The batch's own writes undone, as `restore` puts the site back.
        let undo = "DELETE FROM wp_options WHERE option_name = 'ext'; \
            DELETE FROM wp_posts WHERE ID > 3; DELETE FROM wp_postmeta WHERE post_id > 3; \
            ALTER TABLE wp_posts AUTO_INCREMENT = 4";
        hyscribe_testkit::writes::run_sql(&config, undo.to_string())
            .await
            .unwrap();
        hyscribe_db::cache::flush(&config);
        seen += 1;
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, 6 * 20);
}

/// The tags of the script data core prints for `wp-api-fetch`,
/// `wp-api-request` and `wp-data` in `page`, in order, a line each, as
/// `reference/script-data/golden.sh` keeps them.
fn api_script_tags(page: &str) -> String {
    let ids = [
        "wp-api-fetch-js",
        "wp-api-fetch-js-after",
        "wp-api-request-js-extra",
        "wp-api-request-js",
        "wp-data-js",
        "wp-data-js-after",
    ];
    let mut found = Vec::new();
    let mut rest = page;
    while let Some(at) = rest.find("<script id=\"") {
        let tag = rest.get(at..).unwrap();
        let end = tag.find("</script>").unwrap() + "</script>".len();
        let id = tag.get(12..).unwrap().split('"').next().unwrap();
        if ids.contains(&id) {
            found.push(tag.get(..end).unwrap());
        }
        rest = tag.get(end..).unwrap();
    }
    found.join("\n")
}

/// `text` with the nonces of `wp-api-fetch`'s middleware and of
/// `wpApiSettings` read as `%nonce%`, and the nonce they share.
fn masked_nonce(text: &str) -> (String, String) {
    let mut nonces = Vec::new();
    let mut out = text.to_string();
    for lead in ["createNonceMiddleware( \"", "\"nonce\":\""] {
        let at = out.find(lead).unwrap() + lead.len();
        nonces.push(out.get(at..at + 10).unwrap().to_string());
        out.replace_range(at..at + 10, "%nonce%");
    }
    assert_eq!(nonces[0], nonces[1]);
    (out, nonces.remove(0))
}

/// The nonce, root and user core prints for the viewer in the script data
/// of `wp-api-fetch`, `wp-api-request` and `wp-data` (SDK 0.9): PHP's
/// (`reference/script-data/golden.sh`) for a visitor and for the user
/// logged in as the administrator and as a subscriber, whose nonce is their
/// own `wp_rest` nonce and never the visitor's.
#[tokio::test(flavor = "multi_thread")]
async fn core_script_data_carries_the_viewer_s_nonce() {
    use crate::admin::tests::{SAVES, page_of, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'apifetch', 'auto')",
    )
    .await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let own = session_nonce(&site, &cookies, "wp_rest").await;
    let golden = include_str!("../../../../tests/golden/extension-script-data.tsv");
    let mut visitors = Vec::new();
    let mut seen = 0;
    for row in golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
    {
        let unhex = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
        let (who, path, php) = (row[0], unhex(row[1]), unhex(row[2]));
        let role = if who == "visitor" {
            "administrator"
        } else {
            who
        };
        crate::admin::media::tests::as_role(&config, role).await;
        let sent = if who == "visitor" {
            ""
        } else {
            cookies.as_str()
        };
        let page = page_of(live(&site, &path, sent).await).await;
        let (ours, printed) = masked_nonce(&api_script_tags(&page));
        // The root and the admin's Ajax file as PHP prints them; the one
        // user these roles log in as, whom PHP's subscriber is 704.
        let ours = ours.replace("/hs-admin/admin-ajax?", "/wp-admin/admin-ajax.php?");
        let php = php.replace("var userId = 704;", "var userId = 1;");
        assert_eq!(ours, php, "{who} {path}");
        if who == "visitor" {
            visitors.push(printed);
        } else {
            assert_eq!(printed, own, "{who} {path}");
            assert!(visitors.iter().all(|visitor| *visitor != printed));
        }
        seen += 1;
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, 6);
}

/// The interactive parts of a page as `reference/plugins/interactivity-golden.sh`
/// keeps them: the extension's sections, then the import map, the script
/// module data and the module tags, one a line.
fn interactive_parts(page: &str) -> String {
    let mut found: Vec<&str> = Vec::new();
    let mut rest = page;
    while let Some(at) = rest.find("<section class=\"ext-live\"") {
        let tail = rest.get(at..).unwrap();
        let end = tail.find("</section>").unwrap() + "</section>".len();
        found.push(tail.get(..end).unwrap());
        rest = tail.get(end..).unwrap();
    }
    let tags = module_tags(page);
    let kept = |line: &&str| !line.starts_with("<link") && *line != "</head>";
    found.extend(tags.lines().filter(kept));
    found.join("\n")
}

/// The extension's state and configuration of the Interactivity API, merged
/// as PHP merges them, are in the page's script module data and answer the
/// directives of its block as PHP's server-side processing answers them, on
/// a page with two of the block and on one with one
/// (`reference/plugins/interactivity-golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_interactivity_prints_as_php_s() {
    use crate::admin::tests::{SAVES, page_of};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        include_str!("../../../../../../reference/plugins/interactivity.sql"),
    )
    .await;
    let active = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'";
    raw_sql(&config, active).await;
    raw_sql(
        &config,
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'interactivity', 'auto')",
    )
    .await;
    hyscribe_db::cache::flush(&config);
    let dir = tempfile::tempdir().unwrap();
    let open = async || {
        let opened = Writer::open(&config, hyscribe_config::Mode::Primary).await;
        opened.unwrap().unwrap()
    };
    let (site, _, plugins) = served_full(
        hyscribe_testkit::saves::name(),
        Some(open().await),
        dir.path(),
        (MANIFEST, true),
    )
    .await;
    let found = hyscribe_ext::installed::find(plugins.path(), FILE).unwrap();
    hyscribe_ext::installed::approve(&found).unwrap();
    let site = std::sync::Arc::new(site.reloaded().await.unwrap());
    let golden = include_str!("../../../../tests/golden/extension-interactivity.tsv");
    let mut seen = 0;
    for row in golden.lines() {
        let (path, hex) = row.split_once('\t').unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
        let page = page_of(live(&site, path, "").await).await;
        assert_eq!(interactive_parts(&page), php, "{path}");
        seen += 1;
    }
    raw_sql(
        &config,
        "DELETE FROM wp_posts WHERE ID BETWEEN 7711 AND 7714",
    )
    .await;
    assert_eq!(seen, 5);
}

/// An activation waits for its lock, and answers an error where there is
/// none to take; no other action needs it.
#[tokio::test(flavor = "multi_thread")]
async fn only_an_activation_takes_its_lock() {
    use crate::admin::tests::{SAVES, send, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    // A folder in the lock's place cannot be opened as a file.
    std::fs::create_dir(plugins.path().join(".activation.lock")).unwrap();
    for (action, status) in [("deactivate", 302), ("activate", 500)] {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&_wpnonce={nonce}"
        );
        let response = send(&site, "GET", &uri, &cookies, None).await;
        assert_eq!(response.status(), status, "{action}");
    }
}
