// SPDX-License-Identifier: Apache-2.0 OR MIT

use hyscribe_sdk::query::Post;
use hyscribe_sdk::test::{Answer as Sent, Host};

use super::*;

fn host() -> Host<Events> {
    let host = Host::<Events>::new();
    host.init().expect("init");
    host
}

#[test]
fn an_event_ends_with_the_note_escaped() {
    let host = host();
    let page = || host.filter("the_content", "<p>x</p>".into(), &[]);
    assert_eq!(page(), "<p>x</p>".into());
    host.state(|s| {
        s.conditionals.insert("is_singular".into());
        s.options.insert(NOTE.into(), "Free & open".into());
    });
    assert_eq!(
        page(),
        "<p>x</p><p class=\"hs-events-note\">Free &amp; open</p>".into()
    );
}

#[test]
fn mail_carries_the_sites_name() {
    let host = host();
    host.state(|s| s.options.insert("blogname".into(), "Club".into()));
    let name = |given: &str| host.filter("wp_mail_from_name", given.into(), &[]);
    assert_eq!(name("WordPress"), "Club".into());
    assert_eq!(name("Shop"), "Shop".into());
}

#[test]
fn clearing_needs_the_nonce_and_the_capability() {
    let host = host();
    let nonce = format!("check_admin_referer[Text(\"{CLEAR}\"), Text(\"_wpnonce\")]");
    let load = || host.action("load-toplevel_page_hs-events-signups", &[]);
    load();
    assert_eq!(host.state(|s| s.answer.clone()), None);

    host.state(|s| {
        s.post = r#"{"event":"7"}"#.into();
        s.caps.insert("manage_options".into());
        s.values.insert(nonce.clone(), Value::Bool(false));
    });
    load();
    assert!(matches!(
        host.state(|s| s.answer.clone()),
        Some(Sent::Died(_, _, 403))
    ));
    assert!(host.state(|s| s.statements.is_empty()));

    host.state(|s| s.values.insert(nonce, Value::Int(1)));
    load();
    let deleted = host.state(|s| format!("{:?}", s.statements));
    assert!(deleted.contains("DELETE FROM"), "{deleted}");
    assert!(matches!(
        host.state(|s| s.answer.clone()),
        Some(Sent::Redirect(..))
    ));
}

#[test]
fn a_sign_up_is_for_a_published_event() {
    let host = host();
    let ask = || {
        Events::invoke(
            Callback::SignUp.into(),
            [Value::Json(r#"{"params":{"event":7}}"#.into())].into(),
        )
    };
    let refused = format!("{:?}", ask());
    assert!(refused.contains("hs_events_none"), "{refused}");
    host.state(|s| {
        s.posts.push(Post {
            id: 7,
            post_type: POST_TYPE.into(),
            status: "publish".into(),
            ..Post::default()
        });
    });
    let made = format!("{:?}", ask());
    assert!(made.contains("signed_up"), "{made}");
}

#[test]
fn activation_makes_the_table_and_the_daily_event_once() {
    let host = host();
    host.activate().expect("activate");
    host.activate().expect("activate again");
    assert_eq!(host.state(|s| (s.deltas.len(), s.events.len())), (2, 1));
    host.deactivate().expect("deactivate");
    assert!(host.state(|s| s.events.is_empty()));
}

#[test]
fn the_daily_mail_counts() {
    let host = host();
    host.state(|s| {
        s.options
            .insert("admin_email".into(), "owner@example.com".into())
    });
    host.action(DAILY, &[]);
    assert_eq!(host.state(|s| s.mails[0].to.clone()), ["owner@example.com"]);
}
