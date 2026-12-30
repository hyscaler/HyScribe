// SPDX-License-Identifier: AGPL-3.0-or-later

//! The actions of a user's write reach the extensions from every request
//! that makes, changes or deletes a user: hs-admin's screens, the REST API
//! and the registration form, over `wordpress_saves`.

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use hyscribe_model::hooks::{Dispatch, within};
use hyscribe_phpser::{Value, json_encode};

use crate::Site;
use crate::admin::tests::{SAVES, logged_in, send, session_nonce};

const FORM: &str = "application/x-www-form-urlencoded";
const JSON: &str = "application/json";

/// Keeps each action of a user's write, its arguments as JSON.
#[derive(Default)]
struct Heard(Mutex<Vec<(String, String)>>);

impl Dispatch for Heard {
    fn attached(&self, hook: &str) -> bool {
        let hooks = [
            "user_register",
            "profile_update",
            "delete_user",
            "deleted_user",
        ];
        hooks.contains(&hook)
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, hook: &str, args: &[Value]) {
        let args = args.iter().map(|arg| json_encode(arg).unwrap());
        let args: Vec<_> = args.map(|arg| String::from_utf8(arg).unwrap()).collect();
        self.0.lock().unwrap().push((hook.into(), args.join(" ")));
    }
}

/// The rows of a picture `ann.jpg` user `author` uploaded.
pub(crate) fn picture(author: u64) -> String {
    format!(
        "INSERT INTO wp_posts (ID, post_author, post_content, post_title, post_excerpt, \
         post_status, to_ping, pinged, post_content_filtered, post_type, post_mime_type) \
         VALUES (9301, {author}, '', 'Ann', '', 'inherit', '', '', '', 'attachment', 'image/jpeg'); \
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
         VALUES (9301, '_wp_attached_file', 'ann.jpg')"
    )
}

/// The user actions the request `method` `uri` with `form` fires, each by
/// its name and the ID it is of; the request answers `status`.
async fn heard(
    (site, cookies): (&Arc<Site>, &str),
    (method, uri): (&str, &str),
    form: (&str, &str),
    status: StatusCode,
) -> Vec<(String, u64)> {
    let heard = Arc::new(Heard::default());
    let reply = within(
        Some(heard.clone()),
        send(site, method, uri, cookies, Some(form)),
    );
    let reply = reply.await;
    assert_eq!(reply.status(), status, "{method} {uri}");
    let fired = heard.0.lock().unwrap();
    let each = fired.iter().map(|(hook, args)| {
        // No password, hash, key, address or role is among what they are told.
        for secret in [
            "user_pass",
            "$wp$",
            "$P$",
            "activation_key",
            "@",
            "role",
            "caps",
        ] {
            assert!(!args.contains(secret), "{hook} {secret}: {args}");
        }
        let id = args.split(' ').next().unwrap();
        (hook.clone(), id.parse().unwrap())
    });
    each.collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_request_that_writes_a_user_fires_its_actions() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(&db.name, dir.path()).await;
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let site = Arc::into_inner(site).unwrap().with_writer(writer.unwrap());
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = dir.path().join("uploads");
    std::fs::create_dir(&uploads).unwrap();
    let store = crate::Uploads::new(uploads.clone(), 2 << 20, limits);
    let mut site = site.with_uploads(store);
    Arc::make_mut(&mut site.options).insert("users_can_register".into(), b"1".to_vec());
    let site = Arc::new(site);
    let on = (&site, cookies.as_str());
    let (ok, made, found) = (StatusCode::OK, StatusCode::CREATED, StatusCode::FOUND);
    let one = |hook: &str, id: u64| vec![(hook.to_string(), id)];
    let gone = |id: u64| [one("delete_user", id), one("deleted_user", id)].concat();

    // Add User, the REST API's create and the registration form.
    let nonce = session_nonce(&site, &cookies, "create-user").await;
    let form = format!(
        "action=createuser&_wpnonce_create-user={nonce}&user_login=by-screen\
         &email=by-screen%40example.test&pass1=Secret-1&pass2=Secret-1&role=editor"
    );
    let fired = heard(on, ("POST", "/hs-admin/user-new"), (FORM, &form), found).await;
    let screen = fired[0].1;
    assert_eq!(fired, one("user_register", screen));
    let rest = session_nonce(&site, &cookies, "wp_rest").await;
    let route = |path: &str| format!("/?rest_route=/wp/v2/users{path}&_wpnonce={rest}");
    let body = r#"{"username":"by-rest","email":"by-rest@example.test","password":"Secret-2","roles":["author"]}"#;
    let fired = heard(on, ("POST", &route("")), (JSON, body), made).await;
    let by_rest = fired[0].1;
    assert_eq!(fired, one("user_register", by_rest));
    let form = "user_login=by-form&user_email=by-form%40example.test";
    let fired = heard(
        (&site, ""),
        ("POST", "/hs-login?action=register"),
        (FORM, form),
        found,
    );
    let fired = fired.await;
    // The mail's reset key is kept with `wp_update_user()`.
    let id = fired[0].1;
    let keyed = [one("user_register", id), one("profile_update", id)].concat();
    assert_eq!(fired, keyed);

    // Edit User, one's own profile and the REST API's updates.
    for (page, id) in [("user-edit", screen), ("profile", 1)] {
        let nonce = session_nonce(&site, &cookies, &format!("update-user_{id}")).await;
        let email = match id {
            1 => "admin%40default-install.test",
            _ => "by-screen%40example.test",
        };
        let form = format!(
            "action=update&user_id={id}&_wpnonce={nonce}&email={email}&nickname=Nick&pass1=&pass2="
        );
        let uri = format!("/hs-admin/{page}");
        let fired = heard(on, ("POST", &uri), (FORM, &form), found).await;
        assert_eq!(fired, one("profile_update", id), "{page}");
    }
    for (path, id) in [(format!("/{by_rest}"), by_rest), ("/me".into(), 1)] {
        let body = r#"{"first_name":"Ann","password":"Secret-3"}"#;
        let body = if id == 1 {
            r#"{"first_name":"Ann"}"#
        } else {
            body
        };
        let fired = heard(on, ("PUT", &route(&path)), (JSON, body), ok).await;
        assert_eq!(fired, one("profile_update", id), "{path}");
    }

    // The deletion the users list confirms, with the picture the user
    // uploaded and its file, and the REST API's.
    hyscribe_testkit::writes::run_sql(&db, picture(screen))
        .await
        .unwrap();
    let file = uploads.join("ann.jpg");
    std::fs::write(&file, "ann").unwrap();
    let nonce = session_nonce(&site, &cookies, "delete-users").await;
    let form =
        format!("action=dodelete&_wpnonce={nonce}&users[]={screen}&delete_option[{screen}]=delete");
    let fired = heard(on, ("POST", "/hs-admin/users"), (FORM, &form), found).await;
    assert_eq!(fired, gone(screen));
    assert!(!file.exists());
    let uri = route(&format!("/{by_rest}"));
    let body = r#"{"force":true,"reassign":1}"#;
    let fired = heard(on, ("DELETE", &uri), (JSON, body), ok).await;
    assert_eq!(fired, gone(by_rest));
}
