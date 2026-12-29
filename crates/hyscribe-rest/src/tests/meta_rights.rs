// SPDX-License-Identifier: AGPL-3.0-or-later

//! Who may write a post's meta, as `current_user_can( 'edit_post_meta' )`
//! asks it of the post once saved, and the status a refusal carries.

use hyscribe_phpser::{Key, Value};

use super::{posts, site};
use crate::posts::Kind;
use crate::posts::meta::{may_write, unauthorized};
use crate::posts::write::Save;
use crate::{Context, RegisteredMeta};

fn context<'a>(oracle: &'a posts::Oracle, user: u64) -> Context<'a> {
    Context {
        catalog: Default::default(),
        site: oracle,
        user,
        head: false,
        uri: b"/",
        parameters: false,
        remote_addr: b"",
        postpass: None,
        postpass_checks: Default::default(),
        user_agent: None,
        host: b"",
        now: 0,
        given: (None, None),
        endpoint_nonce: None,
    }
}

fn oracle(role: &'static str) -> posts::Oracle {
    posts::Oracle {
        role,
        fixture: site::Fixture {
            ttd: false,
            pretty: false,
            extra: false,
            state: None,
        },
        deny: &[],
    }
}

/// The meta `key`, asking `auth` before a write.
fn meta(key: &str, auth: Option<&str>) -> RegisteredMeta {
    let auth = auth.map(|auth| {
        let name = Key::String(b"auth_callback".to_vec());
        (name, Value::String(auth.into()))
    });
    RegisteredMeta {
        subtype: "post".into(),
        key: key.into(),
        args: Value::Array(auth.into_iter().collect()),
    }
}

#[test]
fn a_refusal_is_401_for_a_visitor_and_403_for_a_user() {
    let site = oracle("");
    assert_eq!(unauthorized(&context(&site, 0)), Value::Int(401));
    assert_eq!(unauthorized(&context(&site, 5)), Value::Int(403));
}

/// A published post asks for `edit_published_posts` as well, a private one
/// of another author for `edit_private_posts`, and a protected key is never
/// written.
#[test]
fn meta_is_written_by_those_who_may_edit_the_post_it_is_saved_in() {
    let saved = |author: u64, status: &str| Save {
        author: Some(author),
        status: Some(status.into()),
        ..Save::default()
    };
    let may = |role: &'static str, user: u64, save: &Save, key: &str| {
        let site = oracle(role);
        let context = context(&site, user);
        may_write(&context, (Kind::Post, None, save), &meta(key, None))
    };
    // The contributor writes a draft of their own, not a published post.
    assert!(may("contributor", 703, &saved(703, "draft"), "k"));
    assert!(!may("contributor", 703, &saved(703, "publish"), "k"));
    assert!(!may("contributor", 703, &saved(703, "future"), "k"));
    // The author writes where they publish, not in another's post.
    assert!(may("author", 702, &saved(702, "publish"), "k"));
    assert!(!may("author", 702, &saved(1, "draft"), "k"));
    // The editor writes in another's private post; the author cannot.
    assert!(may("editor", 701, &saved(1, "private"), "k"));
    assert!(!may("author", 702, &saved(1, "private"), "k"));
    assert!(may("author", 702, &saved(702, "private"), "k"));
    // An `auth_callback` the host cannot call refuses the key, one that
    // answers yes does not.
    let asked = |auth: &str| {
        let site = oracle("administrator");
        let context = context(&site, 1);
        let save = saved(1, "draft");
        may_write(&context, (Kind::Post, None, &save), &meta("k", Some(auth)))
    };
    assert!(asked("__return_true"));
    assert!(!asked("ext_may_write"));
    // A protected key is nobody's, the administrator's too.
    assert!(!may("administrator", 1, &saved(1, "draft"), "_edit_lock"));
    // Where a type maps no meta capabilities its own `edit_post` is asked
    // alone, whatever the status.
    let fields = hyscribe_phpser::json_decode(
        br#"{"map_meta_cap":false,"capabilities":{"edit_post":"edit_posts"}}"#,
    )
    .unwrap();
    let own = crate::posts::Own::of("ext_plain", &fields, Vec::new()).unwrap();
    let site = oracle("contributor");
    let context = context(&site, 703);
    let save = saved(1, "publish");
    assert!(may_write(
        &context,
        (Kind::Own(own), None, &save),
        &meta("k", None)
    ));
    let site = oracle("subscriber");
    let context = self::context(&site, 704);
    assert!(!may_write(
        &context,
        (Kind::Own(own), None, &save),
        &meta("k", None)
    ));
}
