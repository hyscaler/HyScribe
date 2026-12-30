// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a change of a customer's account refuses, over the scratch
//! database: PHP's side is `admin::saves::plugins::tests::staff`'s golden.

use hyscribe_ext::Site as _;

use super::super::tests::{Shop, code, fields, shop};
use super::super::{NO_ANSWER, UNSETTLED, lock};
use super::*;
use crate::admin::tests::SAVES;
use crate::extensions::READ_ONLY;
use crate::extensions::tests::{asked, failing, saves};

const MOVED: &[(&str, &str)] = &[("user_email", "new@shop.test")];

/// What a person who may not is told, whoever they asked about.
const OTHERS: &str = "a customer's account is changed by another person, signed in";

fn denied<T>(why: &str) -> Result<T, NotDone> {
    Err(NotDone::Denied(why.into()))
}

fn not_one(id: u64) -> String {
    format!("user {id} does not hold just one role that is a customer's")
}

impl Shop {
    async fn change(
        &self,
        id: u64,
        given: &'static [(&'static str, &'static str)],
    ) -> Result<Result<u64, String>, NotDone> {
        asked(&self.live, move |live| {
            let roles = BTreeSet::from(["customer".to_string()]);
            live.update_customer(id, &fields(given), &roles)
        })
        .await
    }

    async fn delete(&self, id: u64, heir: Option<u64>) -> Result<bool, NotDone> {
        asked(&self.live, move |live| {
            let roles = BTreeSet::from(["customer".to_string()]);
            live.delete_customer(id, heir, &roles)
        })
        .await
    }

    async fn sql(&self, sql: String) {
        let ran = hyscribe_testkit::writes::run_sql(&saves(), sql).await;
        ran.unwrap();
        hyscribe_db::cache::flush(&saves());
    }

    /// The capabilities `stored` for user `id`, serialized.
    async fn caps(&self, id: u64, stored: &str) {
        self.sql(format!(
            "UPDATE wp_usermeta SET meta_value = '{stored}' \
             WHERE user_id = {id} AND meta_key = 'wp_capabilities'"
        ))
        .await;
    }
}

/// The shop with the customer `ann`, the administrator acting.
async fn staffed() -> (Shop, u64) {
    staffed_with(|site| site).await
}

/// [`staffed`] over the site as `change` leaves it.
async fn staffed_with(change: impl FnOnce(crate::Site) -> crate::Site) -> (Shop, u64) {
    let shop = shop(change).await;
    shop.role(&[("read", true), ("level_0", true), ("edit_posts", false)])
        .await;
    let ann = shop.create("ann").await.unwrap().unwrap();
    shop.viewer.log_in(1, true);
    (shop, ann)
}

/// The customer signs in with the new password alone, their sessions end,
/// and the address they had is told of each change.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_gets_a_new_address_and_password() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    assert_eq!(shop.sign("ann", "ann").await, Ok(ann));
    assert_eq!(shop.change(ann, MOVED).await, Ok(Ok(ann)));
    assert_eq!(shop.sessions(ann), 1);
    let mails = shop.mails.taken();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, b"ann@shop.test");
    let both = &[
        ("user_email", "third@shop.test"),
        ("user_pass", "it's \\new"),
    ];
    assert_eq!(shop.change(ann, both).await, Ok(Ok(ann)));
    assert_eq!(shop.sessions(ann), 0);
    let mails = shop.mails.taken();
    assert_eq!(mails.len(), 2);
    for mail in &mails {
        assert_eq!(mail.to, b"new@shop.test");
        assert!(!String::from_utf8_lossy(&mail.message).contains("it's"));
    }
    let wrong = Err("incorrect_password".into());
    assert_eq!(shop.sign("ann", "ann").await, wrong);
    assert_eq!(shop.sign("ann", "it's \\new").await, Ok(ann));
    // A password not given stays, and so does the session.
    let blank = &[("user_pass", "")];
    assert_eq!(shop.change(ann, blank).await, Ok(Ok(ann)));
    assert_eq!(shop.sessions(ann), 1);
    assert!(shop.mails.taken().is_empty());
    let taken = &[("user_email", "admin@default-install.test")];
    assert_eq!(shop.change(ann, taken).await, code("existing_user_email"));
    assert!(shop.mails.taken().is_empty());
    assert_eq!(shop.change(999, MOVED).await, code("invalid_user_id"));
}

/// Without a folder of sessions the password still changes.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_s_password_changes_without_sessions() {
    let _saves = SAVES.lock().await;
    let (mut shop, ann) = staffed().await;
    Arc::get_mut(&mut shop.live).unwrap().10 = None;
    let pass = &[("user_pass", "new")];
    assert_eq!(shop.change(ann, pass).await, Ok(Ok(ann)));
}

/// No one but a person signed in who may edit users changes a customer, and
/// never themselves.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_is_changed_by_who_may_edit_users() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    let bob = shop.create("bob").await.unwrap().unwrap();
    let needs = "the person acting needs edit_users";
    shop.viewer.log_in(0, false);
    assert_eq!(shop.change(ann, MOVED).await, denied(OTHERS));
    shop.viewer.log_in(ann, false);
    assert_eq!(shop.change(ann, MOVED).await, denied(OTHERS));
    assert_eq!(shop.change(bob, MOVED).await, denied(needs));
    // Nor is a stranger told who is there.
    assert_eq!(shop.change(999, MOVED).await, denied(needs));
    let deletes = "the person acting needs delete_users";
    assert_eq!(shop.delete(bob, None).await, denied(deletes));
    assert_eq!(shop.delete(ann, None).await, denied(OTHERS));
    shop.viewer.log_in(1, true);
    assert_eq!(shop.change(1, MOVED).await, denied(OTHERS));
    assert_eq!(shop.change(u64::MAX, MOVED).await, denied(needs));
    assert!(shop.mails.taken().is_empty());
    // One the site itself lets edit users, who is no administrator.
    let staff = r#"a:2:{s:8:"customer";b:1;s:10:"edit_users";b:1;}"#;
    shop.caps(bob, staff).await;
    shop.viewer.log_in(bob, true);
    assert_eq!(shop.change(ann, MOVED).await, Ok(Ok(ann)));
    assert_eq!(shop.change(1, MOVED).await, denied(&not_one(1)));
    // Editing users is not deleting them.
    assert_eq!(shop.delete(ann, None).await, denied(deletes));
    // The capability of a role that turns it off is not held.
    let off = r#"a:2:{s:8:"customer";b:1;s:10:"edit_users";b:0;}"#;
    shop.caps(bob, off).await;
    assert_eq!(shop.change(ann, MOVED).await, denied(needs));
}

/// A plugin's filter of `map_meta_cap` that lets everyone do everything
/// gives no one a customer's account.
#[tokio::test(flavor = "multi_thread")]
async fn a_filter_lets_no_one_change_a_customer() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    let bob = shop.create("bob").await.unwrap().unwrap();
    shop.viewer.log_in(bob, true);
    let (changed, deleted) = asked(&shop.live, move |live| {
        let exist = Value::String(b"exist".to_vec());
        let exist = Value::Array(vec![(hyscribe_phpser::Key::Int(0), exist)]);
        let roles = BTreeSet::from(["customer".to_string()]);
        let (said, fired) = hyscribe_testkit::hooks::recorded(&[("map_meta_cap", exist)], || {
            let changed = live.update_customer(ann, &fields(MOVED), &roles);
            (changed, live.delete_customer(ann, None, &roles))
        });
        assert!(fired.iter().any(|(hook, ..)| hook == "map_meta_cap"));
        said
    })
    .await;
    assert_eq!(changed, denied("the person acting needs edit_users"));
    assert_eq!(deleted, denied("the person acting needs delete_users"));
}

/// An account with a second role, a capability of its own, a role that is
/// off or unnamed, or a role that gives more than reading is no customer.
#[tokio::test(flavor = "multi_thread")]
async fn staff_are_never_changed_as_customers() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    for stored in [
        r#"a:2:{s:8:"customer";b:1;s:6:"editor";b:1;}"#,
        r#"a:2:{s:8:"customer";b:1;s:10:"edit_posts";b:1;}"#,
        r#"a:2:{s:8:"customer";b:1;s:10:"edit_posts";b:0;}"#,
        r#"a:1:{s:8:"customer";b:0;}"#,
        r#"a:1:{s:13:"administrator";b:1;}"#,
        r#"a:1:{s:10:"subscriber";b:1;}"#,
        r#"a:1:{i:0;s:8:"customer";}"#,
        "a:0:{}",
        "customer",
        "",
    ] {
        shop.caps(ann, stored).await;
        let refused = shop.change(ann, MOVED).await;
        assert_eq!(refused, denied(&not_one(ann)), "{stored}");
        let refused = shop.delete(ann, None).await;
        assert_eq!(refused, denied(&not_one(ann)), "{stored}");
    }
    assert!(shop.mails.taken().is_empty());
}

/// Nor is one whose only role is a customer's by name but gives more, or is
/// gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_s_role_gives_nothing_but_reading() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    for caps in [
        &[("read", true), ("edit_posts", true)][..],
        &[("read", true), ("shop_buy", true)],
        &[("level_1", true)],
    ] {
        shop.role(caps).await;
        assert_eq!(shop.change(ann, MOVED).await, denied(&not_one(ann)));
        assert_eq!(shop.delete(ann, None).await, denied(&not_one(ann)));
    }
    asked(&shop.live, |live| live.remove_role("customer").unwrap()).await;
    assert_eq!(shop.change(ann, MOVED).await, denied(&not_one(ann)));
    assert!(shop.mails.taken().is_empty());
    shop.role(&[("read", true)]).await;
    assert_eq!(shop.change(ann, MOVED).await, Ok(Ok(ann)));
    shop.sql(format!("DELETE FROM wp_usermeta WHERE user_id = {ann}"))
        .await;
    assert_eq!(shop.change(ann, MOVED).await, denied(&not_one(ann)));
}

/// A request makes so many changes of users and no more, none is made in a
/// transaction or where no one waits for the answer, and one that cannot be
/// read fails.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_s_change_is_bounded_and_fails_whole() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    let changed = asked(&shop.live, move |live| {
        let begun = live.begin("shop").unwrap();
        let roles = BTreeSet::from(["customer".to_string()]);
        let settled = hyscribe_ext::Site::settled(live);
        let changed = live.update_customer(ann, &fields(MOVED), &roles);
        let deleted = live.delete_customer(ann, None, &roles);
        live.rollback(begun);
        assert!(!settled && hyscribe_ext::Site::settled(live));
        (changed, deleted)
    });
    assert_eq!(changed.await, (denied(UNSETTLED), denied(UNSETTLED)));
    for table in ["wp_users", "wp_usermeta", "wp_options"] {
        let away = format!("RENAME TABLE {table} TO {table}_away");
        shop.sql(away).await;
        let changed = shop.change(ann, MOVED).await;
        let back = format!("RENAME TABLE {table}_away TO {table}");
        shop.sql(back).await;
        let Err(NotDone::Failed(why)) = changed else {
            panic!("{table}: {changed:?}");
        };
        assert!(why.contains(table), "{why}");
    }
    for _ in 0..17 {
        assert_eq!(shop.change(999, MOVED).await, code("invalid_user_id"));
    }
    let full = "a request makes at most 20 user writes";
    let past = shop.change(ann, MOVED).await;
    assert_eq!(past, Err(NotDone::Failed(full.into())));
    *lock(&shop.viewer.visit) = None;
    assert_eq!(shop.change(ann, MOVED).await, denied(NO_ANSWER));
}

/// A change or a deletion that fails at any of its statements is an error
/// and leaves the account as it was, its sessions open.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_is_changed_or_deleted_whole() {
    let _saves = SAVES.lock().await;
    let (mut shop, ann) = staffed().await;
    let bob = shop.create("bob").await.unwrap().unwrap();
    assert_eq!(shop.sign("ann", "ann").await, Ok(ann));
    let writer = shop.site.writer.clone().unwrap();
    let roles = || BTreeSet::from(["customer".to_string()]);
    let email = async |write: &mut Write<'_>| {
        let user = write.user(ann).await.unwrap();
        user.map(|(_, user)| String::from_utf8(user.email).unwrap())
    };
    shop.viewer.log_in(1, true);
    let change = move |live: &Live| live.change_customer(ann, &fields(MOVED), &roles());
    let (failed, changed, now) = failing(&writer, &mut shop.live, change, &email).await;
    assert_eq!(changed, Ok(ann));
    assert_eq!(now.as_deref(), Some("new@shop.test"));
    assert!(failed.len() > 8, "{failed:?}");
    assert_eq!(shop.mails.taken().len(), 1);
    assert_eq!(shop.sessions(ann), 1);
    let delete = move |live: &Live| live.remove_customer(ann, Some(bob), &roles());
    let (failed, deleted, now) = failing(&writer, &mut shop.live, delete, &email).await;
    assert_eq!((deleted, now), (true, None));
    assert!(failed.len() > 8, "{failed:?}");
    assert!(failed.iter().all(|err| matches!(err, NotDone::Failed(_))));
    assert_eq!(shop.sessions(ann), 0);
}

/// A site that writes nothing keeps its customers as they are.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_site_changes_no_customer() {
    let _saves = SAVES.lock().await;
    let (_, ann) = staffed().await;
    let shop = shop(|site| crate::Site {
        writer: None,
        sessions: None,
        ..site
    })
    .await;
    shop.viewer.log_in(1, true);
    let failed = NotDone::Failed(READ_ONLY.into());
    assert_eq!(shop.change(ann, MOVED).await, Err(failed.clone()));
    assert_eq!(shop.delete(ann, None).await, Err(failed));
}

/// A deleted customer's sessions end, and what they wrote goes to no one who
/// is not there; a customer who is not is no refusal.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_is_deleted_with_their_sessions() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    assert_eq!(shop.sign("ann", "ann").await, Ok(ann));
    for heir in [ann, 999, 0] {
        let why = format!("what user {ann} wrote cannot go to user {heir}");
        assert_eq!(shop.delete(ann, Some(heir)).await, denied(&why));
    }
    assert_eq!(shop.sessions(ann), 1);
    assert_eq!(shop.delete(ann, Some(1)).await, Ok(true));
    assert_eq!(shop.sessions(ann), 0);
    assert_eq!(shop.delete(ann, None).await, Ok(false));
    assert!(shop.mails.taken().is_empty());
}

/// A customer deleted without an heir takes their pictures' files along.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_customer_s_files_go_with_them() {
    let _saves = SAVES.lock().await;
    let uploads = tempfile::tempdir().unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let store = crate::Uploads::new(uploads.path().into(), 2 << 20, limits);
    let (shop, ann) = staffed_with(|site| site.with_uploads(store)).await;
    shop.sql(crate::tests::user_actions::picture(ann)).await;
    let file = uploads.path().join("ann.jpg");
    std::fs::write(&file, "ann").unwrap();
    assert_eq!(shop.delete(ann, None).await, Ok(true));
    assert!(!file.exists());
}

/// A deletion that cannot be stored whole leaves the customer.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_s_failed_deletion_keeps_them() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    assert_eq!(shop.sign("ann", "ann").await, Ok(ann));
    shop.sql("RENAME TABLE wp_links TO wp_links_away".into())
        .await;
    let deleted = shop.delete(ann, None).await;
    shop.sql("RENAME TABLE wp_links_away TO wp_links".into())
        .await;
    assert!(matches!(deleted, Err(NotDone::Failed(_))), "{deleted:?}");
    assert_eq!(shop.sessions(ann), 1);
    assert_eq!(shop.sign("ann", "ann").await, Ok(ann));
}

/// A REST request is its user's own only for the user its nonce or key let
/// in: not before a route runs, nor for one signed in during it.
#[tokio::test(flavor = "multi_thread")]
async fn a_rest_request_speaks_for_the_user_it_let_in() {
    let _saves = SAVES.lock().await;
    let (shop, ann) = staffed().await;
    let sent = async || asked(&shop.live, |live| live.vouched()).await;
    assert!(!sent().await);
    shop.viewer.vouch(1);
    assert!(sent().await);
    shop.viewer.vouch(ann);
    assert!(!sent().await);
    shop.viewer.vouch(0);
    assert!(!sent().await);
}
