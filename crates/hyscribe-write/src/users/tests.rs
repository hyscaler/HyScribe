// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_auth::check_password;
use hyscribe_phpser::{Key, lookup};

use super::*;
use crate::options::delete_option;
use crate::tests::{
    admin, check, connection, fails_at_each_step, nothing, rolled_back, text, writer,
};

const NOOP: fn() -> std::io::Result<()> = || Ok(());

fn some(text: &str) -> Option<Vec<u8>> {
    Some(text.as_bytes().to_vec())
}

/// The oracle's `$new_user`: a login, a pass phrase and an email.
fn new_user(login: &str) -> UserData {
    UserData {
        user_login: some(login),
        user_pass: some("A pass phrase"),
        user_email: some(&format!("{login}@example.test")),
        ..UserData::default()
    }
}

async fn insert_ok(write: &mut Write<'_>, data: UserData) -> u64 {
    wp_insert_user(write, &data).await.unwrap()
}

fn refused<T>(result: Result<T, Error>, code: &str) -> bool {
    matches!(result, Err(Error::Refused(refused)) if refused == code)
}

#[tokio::test]
async fn inserts_users_of_each_role() {
    check(
        "user-insert-roles",
        async |_| (),
        async |write, ()| {
            insert_ok(write, new_user("oracle-subscriber")).await;
            let editor = UserData {
                role: some("editor"),
                first_name: some("Ada"),
                last_name: some("Lovelace"),
                ..new_user("oracle-editor")
            };
            insert_ok(write, editor).await;
            let author = UserData {
                role: some("author"),
                first_name: some("Only First"),
                ..new_user("oracle-author")
            };
            insert_ok(write, author).await;
            let contributor = UserData {
                role: some("contributor"),
                last_name: some("Only Last"),
                ..new_user("oracle-contributor")
            };
            insert_ok(write, contributor).await;
            let admin = UserData {
                role: some("administrator"),
                nickname: some("Boss"),
                display_name: some("The Boss"),
                ..new_user("oracle-admin")
            };
            insert_ok(write, admin).await;
            let jane = UserData {
                user_email: some("jane@example.test"),
                ..new_user("Jane Doe")
            };
            insert_ok(write, jane).await;
            let jane = UserData {
                user_email: some("jane.doe@example.test"),
                role: some(""),
                ..new_user("jane.doe")
            };
            insert_ok(write, jane).await;
            insert_ok(write, new_user("jane-doe")).await;
            let taken = UserData {
                user_email: some("other@example.test"),
                ..new_user("oracle-editor")
            };
            let taken = wp_insert_user(write, &taken).await;
            assert!(refused(taken, "existing_user_login"));
            let taken = UserData {
                user_email: some("oracle-editor@example.test"),
                ..new_user("oracle-other")
            };
            let taken = wp_insert_user(write, &taken).await;
            assert!(refused(taken, "existing_user_email"));
            let empty = wp_insert_user(write, &new_user("<b></b>")).await;
            assert!(refused(empty, "empty_user_login"));
        },
    )
    .await;
}

#[tokio::test]
async fn inserts_a_user_with_every_field() {
    check(
        "user-insert-every-field",
        async |_| (),
        async |write, ()| {
            let full = UserData {
                user_email: some(" full@example.test "),
                user_nicename: some("Full Name"),
                user_url: some("https://example.test/<b>me</b>?a=1&b=2"),
                user_registered: some("2020-01-02 03:04:05"),
                user_activation_key: some("123:abc"),
                display_name: some("Full <em>Display</em>"),
                nickname: some("O'Neil & <b>co</b>"),
                first_name: some("Back\\slash"),
                last_name: some("Tab\tand  space"),
                description: some(
                    "<a href=\"https://example.test\" rel=\"me\" target=\"_blank\" \
                 onclick=\"x()\">Me</a> & <b>bold</b> <script>x</script>",
                ),
                rich_editing: some("false"),
                syntax_highlighting: some("false"),
                infinite_scrolling: some("false"),
                comment_shortcuts: some("yes"),
                admin_color: some("fresh!<x>"),
                use_ssl: some("1"),
                show_admin_bar_front: some("false"),
                locale: some("fr_FR"),
                role: some("author"),
                meta_input: vec![
                    ("oracle_custom".into(), text("one")),
                    (
                        "oracle_list".into(),
                        Value::Array(vec![
                            (Key::Int(0), Value::Int(1)),
                            (Key::Int(1), text("two")),
                        ]),
                    ),
                ],
                ..new_user("  Oracle\\Full!  ")
            };
            insert_ok(write, full).await;
        },
    )
    .await;
}

async fn setup_user(write: &mut Write<'_>, data: UserData) -> u64 {
    insert_ok(write, data).await
}

#[tokio::test]
async fn updates_a_user() {
    let old = UserData {
        first_name: some("Old"),
        description: some("Old \\ bio"),
        user_activation_key: some("1:key"),
        ..new_user("oracle-update")
    };
    check(
        "user-update",
        async |write| setup_user(write, old).await,
        async |write, id| {
            let new = UserData {
                id,
                first_name: some("New"),
                user_email: some("new@example.test"),
                admin_color: some("light"),
                role: some("editor"),
                ..UserData::default()
            };
            // The new address is told to the old one; no password was given.
            let updated = Updated {
                id,
                login: b"oracle-update".to_vec(),
                email: b"oracle-update@example.test".to_vec(),
                password_changed: false,
                new_email: some("new@example.test"),
            };
            assert_eq!(wp_update_user(write, &new).await.unwrap(), updated);
        },
    )
    .await;
}

#[tokio::test]
async fn updates_a_password() {
    let old = UserData {
        user_activation_key: some("1:key"),
        ..new_user("oracle-password")
    };
    let setup = async |write: &mut Write<'_>| setup_user(write, old).await;
    check("user-update-password", setup, async |write, id| {
        let new = UserData {
            id,
            user_pass: some("Another pass phrase"),
            ..UserData::default()
        };
        let updated = wp_update_user(write, &new).await.unwrap();
        assert!(updated.password_changed);
        assert_eq!(updated.new_email, None);
        let hash = write.user(id).await.unwrap().unwrap().1.pass;
        assert!(check_password(b"Another pass phrase", hash.as_bytes()));
    })
    .await;
}

#[tokio::test]
async fn an_update_through_insert_stores_the_password_as_given() {
    let old = UserData {
        user_activation_key: some("1:key"),
        ..new_user("oracle-raw")
    };
    check(
        "user-insert-with-id",
        async |write| setup_user(write, old).await,
        async |write, id| {
            let raw = UserData {
                id,
                user_pass: some("stored-as-given"),
                ..new_user("oracle-raw")
            };
            assert_eq!(wp_insert_user(write, &raw).await.unwrap(), id);
        },
    )
    .await;
}

#[tokio::test]
async fn sets_a_role() {
    let setup = async |write: &mut Write<'_>| setup_user(write, new_user("oracle-role")).await;
    check("user-set-role", setup, async |write, id| {
        set_role(write, id, b"subscriber").await.unwrap();
        set_role(write, id, b"author").await.unwrap();
    })
    .await;
}

/// The REST API's create: no role, then each role added, the second time
/// as one the user has.
#[tokio::test]
async fn adds_roles() {
    check("rest-users-create", nothing, async |write, ()| {
        let data = UserData {
            display_name: some("New Bie"),
            first_name: some("New"),
            description: some("<b>Hi</b><script>x()</script>"),
            user_nicename: some("New Bie"),
            user_pass: some("secret-pass"),
            role: some(""),
            ..new_user("newbie")
        };
        let id = insert_ok(write, data).await;
        for role in ["editor", "author", "editor", ""] {
            add_role(write, id, role.as_bytes()).await.unwrap();
        }
    })
    .await;
}

#[tokio::test]
async fn keeps_an_unknown_role_as_a_capability() {
    let setup = async |write: &mut Write<'_>| setup_user(write, new_user("oracle-ghost")).await;
    check("user-unknown-role", setup, async |write, id| {
        set_role(write, id, b"ghost").await.unwrap();
        set_role(write, id, b"ghost").await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn deletes_a_user() {
    let setup = async |write: &mut Write<'_>| setup_user(write, new_user("oracle-delete")).await;
    check("user-delete", setup, async |write, id| {
        assert!(
            wp_delete_user(write, id, None, &admin())
                .await
                .unwrap()
                .is_some()
        );
    })
    .await;
}

#[tokio::test]
async fn deletes_a_user_passing_its_posts_on() {
    let setup = async |write: &mut Write<'_>| setup_user(write, new_user("oracle-heir")).await;
    check("user-delete-reassign", setup, async |write, heir| {
        assert!(
            wp_delete_user(write, 1, Some(heir), &admin())
                .await
                .unwrap()
                .is_some()
        );
    })
    .await;
}

#[tokio::test]
async fn refuses_what_php_refuses() {
    rolled_back(async |write| {
        let unknown = UserData {
            id: 999_999,
            ..new_user("oracle-unknown")
        };
        assert!(refused(
            wp_insert_user(write, &unknown).await,
            "invalid_user_id"
        ));
        assert!(refused(
            wp_update_user(write, &unknown).await,
            "invalid_user_id"
        ));
        let long = new_user(&"a".repeat(61));
        assert!(refused(
            wp_insert_user(write, &long).await,
            "user_login_too_long"
        ));
        let nicename = UserData {
            user_nicename: some("%%"),
            ..new_user("oracle-nicename")
        };
        let empty = wp_insert_user(write, &nicename).await;
        assert!(refused(empty, "empty_user_nicename"));
        let nicename = UserData {
            user_nicename: some(&"n".repeat(51)),
            ..new_user("oracle-nicename")
        };
        let long = wp_insert_user(write, &nicename).await;
        assert!(refused(long, "user_nicename_too_long"));
        let url = UserData {
            user_url: some(&format!("https://example.test/{}", "u".repeat(80))),
            ..new_user("oracle-url")
        };
        assert!(refused(
            wp_insert_user(write, &url).await,
            "user_url_too_long"
        ));
        assert!(
            wp_delete_user(write, 999_999, None, &admin())
                .await
                .unwrap()
                .is_none()
        );
    })
    .await;
}

/// `wpdb` writes no row with a text its column would cut: a new user is not
/// made, and an update leaves the row and goes on.
#[tokio::test]
async fn a_user_whose_texts_do_not_fit_is_not_written() {
    rolled_back(async |write| {
        let address = |length: usize| format!("{}@example.test", "a".repeat(length - 13));
        let mail = |length| some(&address(length));
        let longer = UserData {
            user_email: mail(101),
            ..new_user("oracle-address")
        };
        let made = wp_insert_user(write, &longer).await;
        assert!(refused(made, "user_not_stored"));
        assert_eq!(
            write.user_id_by_login(b"oracle-address").await.unwrap(),
            None
        );
        let named = UserData {
            display_name: some(&"n".repeat(251)),
            ..new_user("oracle-named")
        };
        let made = wp_insert_user(write, &named).await;
        assert!(refused(made, "user_not_stored"));
        // Characters are counted, not bytes.
        let whole = UserData {
            user_email: mail(100),
            display_name: some(&"\u{e9}".repeat(250)),
            ..new_user("oracle-whole")
        };
        let id = insert_ok(write, whole).await;
        let (_, before) = write.user(id).await.unwrap().unwrap();
        assert_eq!(before.email, address(100).into_bytes());
        let change = UserData {
            id,
            user_email: mail(101),
            display_name: some("Short"),
            first_name: some("Given"),
            ..UserData::default()
        };
        assert_eq!(wp_update_user(write, &change).await.unwrap().id, id);
        let (_, after) = write.user(id).await.unwrap().unwrap();
        assert_eq!(after.email, before.email);
        assert_eq!(after.display_name, before.display_name);
        let first = get_metadata(write, Meta::User, id, "first_name").await;
        assert_eq!(first.unwrap(), [Value::String(b"Given".to_vec())]);
    })
    .await;
}

/// A registration with an address its column would cut makes no account.
#[tokio::test]
async fn a_registration_whose_address_does_not_fit_fails() {
    rolled_back(async |write| {
        let address = format!("{}@example.test", "a".repeat(88));
        let given = (&b"oracle-long"[..], address.as_bytes());
        let answer = register_new_user(write, given, "").await.unwrap();
        let codes = answer.map(|_| ()).unwrap_err();
        let codes: Vec<&str> = codes.iter().map(|error| error.code).collect();
        assert_eq!(codes, ["registerfail"]);
        let made = write.user_id_by_login(b"oracle-long").await.unwrap();
        assert_eq!(made, None);
    })
    .await;
}

#[tokio::test]
async fn an_update_through_insert_keeps_the_given_hash() {
    rolled_back(async |write| {
        // `empty()` fields take their defaults.
        let zero = UserData {
            rich_editing: some("0"),
            display_name: some(""),
            user_nicename: some(""),
            user_pass: None,
            user_registered: some(""),
            user_url: some(&format!("https://example.test/{}", "u".repeat(79))),
            ..new_user("oracle-insert-update")
        };
        let id = insert_ok(write, zero).await;
        let rich = get_metadata(write, Meta::User, id, "rich_editing").await;
        assert_eq!(rich.unwrap(), [text("true")]);
        let (_, user) = write.user(id).await.unwrap().unwrap();
        assert_eq!(user.display_name, b"oracle-insert-update");
        assert_eq!(user.nicename, b"oracle-insert-update");
        assert_ne!(user.registered, "0000-00-00 00:00:00");
        // No password is the empty one, hashed.
        assert!(check_password(b"", user.pass.as_bytes()));
        let sixty = new_user(&"b".repeat(60));
        assert!(wp_insert_user(write, &sixty).await.is_ok());
        // Fifty characters fit; a second one is cut to make room for `-2`.
        for login in ["oracle-n1", "oracle-n2"] {
            let long = UserData {
                user_nicename: some(&"n".repeat(50)),
                ..new_user(login)
            };
            insert_ok(write, long).await;
        }
        let second = write.user_id_by_login(b"oracle-n2").await.unwrap().unwrap();
        let (_, second) = write.user(second).await.unwrap().unwrap();
        assert_eq!(second.nicename, format!("{}-2", "n".repeat(48)).as_bytes());
        let update = UserData {
            id,
            user_pass: some("$wp$given"),
            first_name: some("Ada"),
            ..new_user("oracle-insert-update")
        };
        assert_eq!(insert_ok(write, update).await, id);
        let (_, user) = write.user(id).await.unwrap().unwrap();
        assert_eq!(user.pass, "$wp$given");
        // Updated, not inserted: the display name falls back to the login.
        assert_eq!(user.display_name, b"oracle-insert-update");
        let kept = UserData {
            id,
            user_pass: None,
            ..new_user("oracle-insert-update")
        };
        insert_ok(write, kept).await;
        assert_eq!(write.user(id).await.unwrap().unwrap().1.pass, user.pass);
    })
    .await;
}

const TYPES_FILTER: &str = "post_types_to_delete_with_user";

struct Deletion(std::sync::Arc<hyscribe_testkit::hooks::Recorder>);

impl hyscribe_model::hooks::Dispatch for Deletion {
    fn attached(&self, hook: &str) -> bool {
        matches!(
            hook,
            TYPES_FILTER
                | "delete_user"
                | "before_delete_post"
                | "delete_post"
                | "deleted_post"
                | "deleted_user"
        )
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        self.0.filter(hook, value, args)
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.0.action(hook, args);
    }

    fn post_types(&self) -> Vec<(String, Value)> {
        [
            ("story", r#"{"supports":["author"],"query_var":"stories"}"#),
            (
                "note",
                r#"{"supports":{"author":[]},"delete_with_user":null}"#,
            ),
            ("log", r#"{"supports":false,"delete_with_user":true}"#),
            (
                "kept",
                r#"{"supports":["author"],"delete_with_user":false}"#,
            ),
            ("product", "{}"),
        ]
        .map(|(name, args)| {
            let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
            (name.into(), args)
        })
        .into()
    }
}

async fn authored(write: &mut Write<'_>, author: u64, kind: &str, status: &str) -> u64 {
    let mut post = write.post(1).await.unwrap().unwrap();
    post.author = author;
    post.post_type = kind.into();
    post.status = status.into();
    write.insert_post(&post).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_users_registered_posts_follow_their_types_or_pass_to_the_heir() {
    use hyscribe_model::hooks::within;
    use hyscribe_testkit::hooks::Recorder;

    for heir in [None, Some(1)] {
        rolled_back(async |write| {
            let id = insert_ok(write, new_user("oracle-author")).await;
            let other = authored(write, 1, "story", "publish").await;
            let mut posts = Vec::new();
            for (kind, status, deleted) in [
                ("story", "publish", true),
                ("story", "draft", true),
                ("story", "trash", true),
                ("note", "private", true),
                ("log", "held", true),
                ("kept", "publish", false),
                ("product", "draft", false),
                ("unregistered", "pending", false),
            ] {
                posts.push((authored(write, id, kind, status).await, kind, status, deleted));
            }
            let heard = Recorder::new(&[], &[]);
            let hooks = std::sync::Arc::new(Deletion(heard.clone()));
            let ctx = admin();
            let deleting = wp_delete_user(write, id, heir, &ctx);
            assert!(within(Some(hooks), deleting).await.unwrap().is_some());
            assert_eq!(write.post_author(other).await.unwrap(), Some(1));
            let events = heard.fired();
            assert_eq!(events.first().unwrap().0, "delete_user");
            assert_eq!(events.last().unwrap().0, "deleted_user");
            let mut events = events[1..events.len() - 1].iter();
            if heir.is_none() {
                let types = br#"["post","page","attachment","revision","wp_template","wp_template_part","story","note","log"]"#;
                let types = hyscribe_phpser::json_decode(types).unwrap();
                let args = vec![Value::Int(id.cast_signed())];
                assert_eq!(events.next().unwrap(), &(TYPES_FILTER.into(), types, args));
            }
            for (post, kind, status, deleted) in posts {
                let row = write.post(post).await.unwrap();
                if deleted && heir.is_none() {
                    assert!(row.is_none(), "{kind} {status}");
                    for hook in ["before_delete_post", "delete_post", "deleted_post"] {
                        let (name, _, args) = events.next().unwrap();
                        assert_eq!(name, hook);
                        assert_eq!(args[0], Value::Int(post.cast_signed()));
                        let Value::Object { properties, .. } = &args[1] else {
                            panic!("{args:?}");
                        };
                        assert_eq!(lookup(properties, "post_type"), Some(&text(kind)));
                        assert_eq!(lookup(properties, "post_status"), Some(&text(status)));
                    }
                } else {
                    let row = row.unwrap();
                    assert_eq!(row.author, heir.unwrap_or(id));
                    assert_eq!(row.status, status);
                }
            }
            assert_eq!(events.next(), None);
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_deletion_filter_can_replace_or_empty_the_list() {
    use hyscribe_model::hooks::within;
    use hyscribe_testkit::hooks::Recorder;

    for (answer, deleted) in [(r#"["product"]"#, true), ("[]", false)] {
        rolled_back(async |write| {
            let id = insert_ok(write, new_user("oracle-author")).await;
            let story = authored(write, id, "story", "publish").await;
            let product = authored(write, id, "product", "draft").await;
            let post = authored(write, id, "post", "publish").await;
            let answer = hyscribe_phpser::json_decode(answer.as_bytes()).unwrap();
            let heard = Recorder::new(&[(TYPES_FILTER, answer)], &[]);
            let hooks = std::sync::Arc::new(Deletion(heard));
            let ctx = admin();
            let deleting = wp_delete_user(write, id, None, &ctx);
            assert!(within(Some(hooks), deleting).await.unwrap().is_some());
            assert!(write.user(id).await.unwrap().is_none());
            assert_eq!(write.post_author(story).await.unwrap(), Some(id));
            assert_eq!(write.post(post).await.unwrap().unwrap().status, "publish");
            assert_eq!(write.post(product).await.unwrap().is_none(), deleted);
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_filter_stops_deletion() {
    use hyscribe_model::hooks::within;
    use hyscribe_testkit::hooks::{Recorder, unrun};

    rolled_back(async |write| {
        let id = insert_ok(write, new_user("oracle-author")).await;
        let post = authored(write, id, "post", "publish").await;
        let malformed = Recorder::new(&[(TYPES_FILTER, Value::Bool(false))], &[]);
        for hooks in [unrun(&[TYPES_FILTER], None), malformed] {
            let ctx = admin();
            let deleting = wp_delete_user(write, id, None, &ctx);
            let result = within(Some(hooks), deleting).await;
            assert!(matches!(result, Err(Error::Unported(_))));
            assert!(write.user(id).await.unwrap().is_some());
            assert_eq!(write.post(post).await.unwrap().unwrap().status, "publish");
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn links_and_their_categories_go_with_the_user() {
    let _one = crate::tests::ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut conn = connection().await;
    let mut outer = sqlx::Connection::begin(&mut conn).await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    let author = insert_ok(&mut write, new_user("oracle-author")).await;
    write.commit().await.unwrap();
    sqlx::query("INSERT INTO wp_links (link_url, link_name, link_owner, link_notes) VALUES ('u', 'n', ?, '')")
        .bind(author)
        .execute(&mut *outer)
        .await
        .unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    let link = write.owner_link_ids(author).await.unwrap()[0];
    let taxonomy = crate::terms::Registered::core("link_category").unwrap();
    let terms = &[crate::terms::TermRef::Text(b"Friends")];
    crate::terms::wp_set_object_terms(&mut write, link, terms, &taxonomy, false)
        .await
        .unwrap();
    let categories = async |w: &mut Write<'_>| w.object_terms(link, "link_category").await.unwrap();
    write.commit().await.unwrap();
    for budget in 0.. {
        let mut write = writer.begin_on(&mut outer).await.unwrap();
        write.fail_after(budget);
        match wp_delete_user(&mut write, author, None, &admin()).await {
            Ok(_) => break,
            Err(err) => assert!(
                matches!(&err, Error::Db(db) if db.to_string().contains("budget is spent")),
                "{err:?}"
            ),
        }
    }
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    assert_eq!(categories(&mut write).await.len(), 1);
    let heard = hyscribe_testkit::hooks::Recorder::new(&[], &[]);
    let ctx = admin();
    let deleting = wp_delete_user(&mut write, author, None, &ctx);
    let deleted = hyscribe_model::hooks::within(Some(heard.clone()), deleting).await;
    assert!(deleted.unwrap().is_some());
    assert!(write.user(author).await.unwrap().is_none());
    assert!(write.owner_link_ids(author).await.unwrap().is_empty());
    assert!(categories(&mut write).await.is_empty());
    let actions = heard.fired().into_iter().filter(|e| e.0.ends_with("_link"));
    let args = vec![Value::Int(link.cast_signed())];
    assert_eq!(
        actions.collect::<Vec<_>>(),
        [
            ("delete_link".into(), Value::Null, args.clone()),
            ("deleted_link".into(), Value::Null, args),
        ]
    );
}

#[tokio::test]
async fn the_user_count_stops_at_ten_thousand() {
    rolled_back(async |write| {
        for (known, expected) in [("10000", "2"), ("10001", "10001")] {
            write
                .update_option("user_count", known.as_bytes())
                .await
                .unwrap();
            let id = insert_ok(write, new_user(&format!("oracle-count-{known}"))).await;
            let count = write.option_value("user_count").await.unwrap().unwrap();
            assert_eq!(count, expected.as_bytes(), "{known}");
            assert!(
                wp_delete_user(write, id, None, &admin())
                    .await
                    .unwrap()
                    .is_some()
            );
        }
        delete_option(write, "user_count").await.unwrap();
        insert_ok(write, new_user("oracle-uncounted")).await;
        let count = write.option_value("user_count").await.unwrap().unwrap();
        assert_eq!(count, b"2");
    })
    .await;
}

#[tokio::test]
async fn levels_come_from_level_keys() {
    let key = |name: &[u8]| Key::String(name.to_vec());
    assert_eq!(roles::level(&key(b"level_10")), Some(10));
    assert_eq!(roles::level(&key(b"LEVEL_7\n")), Some(7));
    assert_eq!(roles::level(&key(b"level_11")), None);
    assert_eq!(roles::level(&key(b"level_")), None);
    assert_eq!(roles::level(&key(b"level_x")), None);
    assert_eq!(roles::level(&key(b"levels_1")), None);
    assert_eq!(roles::level(&Key::Int(5)), None);
}

#[tokio::test]
async fn new_users_return_each_database_error() {
    let setup = async |write: &mut Write<'_>| insert_ok(write, new_user("Jane Doe")).await;
    fails_at_each_step(setup, async |write, _| {
        let jane = UserData {
            role: some("editor"),
            // A core key takes the new value in its place, as `array_merge()` gives it.
            meta_input: vec![("nickname".into(), text("Janey"))],
            ..new_user("jane.doe")
        };
        wp_insert_user(write, &jane).await?;
        let id = wp_insert_user(write, &new_user("oracle-default")).await?;
        add_role(write, id, b"author").await?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn changes_to_users_return_each_database_error() {
    let setup = async |write: &mut Write<'_>| insert_ok(write, new_user("oracle-change")).await;
    fails_at_each_step(setup, async |write, id| {
        let new = UserData {
            id,
            first_name: some("New"),
            ..UserData::default()
        };
        wp_update_user(write, &new).await?;
        wp_delete_user(write, id, None, &admin()).await?;
        wp_delete_user(write, 1, Some(999_999), &admin()).await?;
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn an_update_keeps_the_reset_key_and_the_hash() {
    rolled_back(async |write| {
        let old = UserData {
            user_activation_key: some("1:key"),
            role: some("editor"),
            ..new_user("oracle-keep")
        };
        let id = insert_ok(write, old).await;
        let (_, user) = write.user(id).await.unwrap().unwrap();
        // The stored hash given as the password is kept, not hashed again.
        let same = UserData {
            id,
            first_name: some("New"),
            user_pass: Some(user.pass.clone().into_bytes()),
            user_email: some("oracle-keep@example.test"),
            ..UserData::default()
        };
        let updated = wp_update_user(write, &same).await.unwrap();
        assert!(!updated.password_changed);
        assert_eq!(updated.new_email, None);
        let (_, updated) = write.user(id).await.unwrap().unwrap();
        assert_eq!(updated.pass, user.pass);
        assert_eq!(updated.activation_key, "1:key");
        // No role given: the user keeps its own.
        let caps = get_metadata(write, Meta::User, id, "wp_capabilities").await;
        let editor = Value::Array(vec![(Key::String(b"editor".to_vec()), Value::Bool(true))]);
        assert_eq!(caps.unwrap(), [editor]);
        // A quote in the old address is slashed before the two are compared.
        let quoted = UserData {
            id,
            user_email: some("o'keep@example.test"),
            ..UserData::default()
        };
        wp_update_user(write, &quoted).await.unwrap();
        let updated = wp_update_user(write, &quoted).await.unwrap();
        assert_eq!(updated.new_email, quoted.user_email);
        let slashed = UserData {
            user_email: some("o\\'keep@example.test"),
            ..quoted
        };
        assert_eq!(
            wp_update_user(write, &slashed).await.unwrap().new_email,
            None
        );
    })
    .await;
}

/// A password reset key is kept as PHP keeps it, for the action of Edit
/// User's link (the oracle's `admin-send-password-reset`).
#[tokio::test]
async fn keeps_a_password_reset_key() {
    let setup = async |write: &mut Write<'_>| {
        let user = UserData {
            role: some("author"),
            ..new_user("oracle-link")
        };
        setup_user(write, user).await
    };
    check("admin-send-password-reset", setup, async |write, id| {
        let key = get_password_reset_key(write, id).await.unwrap().unwrap();
        assert!(key.key.len() == 20 && key.key.bytes().all(|b| b.is_ascii_alphanumeric()));
    })
    .await;
}

/// A reset key set where nothing else of the user changes is written alone,
/// a change that names nothing a page shows; another change of the row is
/// the whole row's update.
#[tokio::test]
async fn a_reset_key_alone_names_nothing_a_page_shows() {
    use hyscribe_db::cache::{Changes, Table, Tables};
    let _saves = crate::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&heard);
    let reads = hyscribe_db::Db::connect(&db).await.unwrap();
    reads.on_change(Box::new(move |changes: &Changes| {
        if changes.tables.contains(Table::Users) {
            kept.lock().unwrap().push(changes.unnamed);
        }
    }));
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    get_password_reset_key(&mut write, 1)
        .await
        .unwrap()
        .unwrap();
    write.commit().await.unwrap();
    let mut write = writer.begin().await.unwrap();
    let moved = UserData {
        id: 1,
        user_url: some("http://elsewhere.test"),
        ..UserData::default()
    };
    wp_update_user(&mut write, &moved).await.unwrap();
    write.commit().await.unwrap();
    let heard = heard.lock().unwrap().clone();
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert_eq!(heard[0], Tables::NONE);
    assert!(heard[1].contains(Table::Users), "{heard:?}");
    drop(reads);
}

/// The lost password form keeps a key as PHP keeps it, whose hash the
/// stored key holds, for a user found by their login and one found by
/// their email with spaces around it, and none for a login no user has
/// (the oracle's `login-lostpassword`).
#[tokio::test]
async fn keeps_the_lost_password_form_s_keys() {
    let setup = async |write: &mut Write<'_>| {
        let lost = setup_user(write, new_user("oracle-lost")).await;
        (lost, setup_user(write, new_user("oracle-mail")).await)
    };
    check("login-lostpassword", setup, async |write, (lost, mail)| {
        let found = retrieve_password(write, b"oracle-lost")
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let (login, email) = (
            b"oracle-lost".to_vec(),
            b"oracle-lost@example.test".to_vec(),
        );
        assert_eq!((found.id, found.login, found.email), (lost, login, email));
        let (_, user) = write.user(lost).await.unwrap().unwrap();
        let hash = user.activation_key.split_once(':').unwrap().1;
        assert!(hyscribe_auth::wp_verify_fast_hash(
            found.key.as_bytes(),
            hash.as_bytes()
        ));
        let found = retrieve_password(write, b" oracle-mail@example.test ").await;
        assert_eq!(found.unwrap().unwrap().unwrap().id, mail);
        let refused = retrieve_password(write, b"nobody").await.unwrap();
        assert_eq!(refused.unwrap_err().code, "invalidcombo");
    })
    .await;
}

/// The lost password form's errors: an empty login, an address no user
/// has, and a login starting with `@`, which is looked up as a login.
#[tokio::test]
async fn refuses_what_the_lost_password_form_refuses() {
    rolled_back(async |write| {
        let at = UserData {
            user_email: some("at@example.test"),
            ..new_user("@at")
        };
        let at = insert_ok(write, at).await;
        let mail = UserData {
            user_email: some("other@example.test"),
            ..new_user("mail@login.test")
        };
        let mail = insert_ok(write, mail).await;
        for (login, code) in [
            (&b""[..], "empty_username"),
            (b" 0 ", "empty_username"),
            (b"nobody@example.test", "invalid_email"),
            (b"@at@example.test", "invalidcombo"),
        ] {
            let refused = retrieve_password(write, login).await.unwrap();
            assert_eq!(refused.unwrap_err().code, code, "{login:?}");
        }
        // A login that is an address no user has as their email.
        let found = retrieve_password(write, b"mail@login.test").await.unwrap();
        assert_eq!(found.unwrap().unwrap().id, mail);
        let found = retrieve_password(write, b"@at").await.unwrap();
        assert_eq!(found.unwrap().unwrap().id, at);
    })
    .await;
}

/// A reset stores the slashed password's hash, clears the reset key and
/// empties the default password nag, added where the user had none (the
/// oracle's `login-resetpass`).
#[tokio::test]
async fn resets_a_password() {
    let setup = async |write: &mut Write<'_>| {
        let nagged = UserData {
            user_activation_key: some("1:key"),
            ..new_user("oracle-nagged")
        };
        let nagged = setup_user(write, nagged).await;
        let nag = (Value::Bool(true), Value::Null);
        let meta = update_metadata(
            write,
            Meta::User,
            nagged,
            "default_password_nag",
            &nag.0,
            &nag.1,
        );
        meta.await.unwrap();
        (nagged, setup_user(write, new_user("oracle-plain")).await)
    };
    check("login-resetpass", setup, async |write, (nagged, plain)| {
        for (id, login) in [(nagged, "oracle-nagged"), (plain, "oracle-plain")] {
            let user = reset_password(write, id, b" It\\'s new ").await.unwrap();
            let email = format!("{login}@example.test").into_bytes();
            assert_eq!(user, (login.as_bytes().to_vec(), email));
            let (_, user) = write.user(id).await.unwrap().unwrap();
            assert!(check_password(b"It\\'s new", user.pass.as_bytes()));
        }
    })
    .await;
}

#[tokio::test]
async fn lost_passwords_return_each_database_error() {
    let setup = async |write: &mut Write<'_>| insert_ok(write, new_user("oracle-lost")).await;
    fails_at_each_step(setup, async |write, id| {
        retrieve_password(write, b"oracle-lost@example.test")
            .await?
            .unwrap()
            .unwrap();
        retrieve_password(write, b"oracle-lost@other.test")
            .await?
            .unwrap_err();
        retrieve_password(write, b"oracle-lost")
            .await?
            .unwrap()
            .unwrap();
        reset_password(write, id, b"new").await?;
        Ok(())
    })
    .await;
}

/// An email change waits under a random hash, and none waits when another
/// user has the address; every failed statement fails the action.
#[tokio::test]
async fn an_email_change_waits_for_its_confirmation() {
    rolled_back(async |write| {
        let new = b"new\\'s@example.test";
        let hash = request_email_change(write, 1, new).await.unwrap();
        let waiting = get_metadata(write, Meta::User, 1, "_new_email").await;
        let waiting = waiting.unwrap();
        let [Value::Array(change)] = &waiting[..] else {
            panic!("{waiting:?}");
        };
        assert_eq!(change[0].1.as_bytes(), hash.as_deref());
        let hash = change[0].1.as_bytes().unwrap();
        assert!(hash.len() == 32 && hash.iter().all(u8::is_ascii_hexdigit));
        assert_eq!(change[1].1.as_bytes(), Some(&b"new's@example.test"[..]));
        let own = b" admin@default-install.test";
        assert_eq!(request_email_change(write, 1, own).await.unwrap(), None);
        let gone = get_metadata(write, Meta::User, 1, "_new_email").await;
        assert_eq!(gone.unwrap(), [] as [hyscribe_phpser::Value; 0]);
    })
    .await;
    let setup = async |_: &mut Write<'_>| {};
    fails_at_each_step(setup, async |write, ()| {
        request_email_change(write, 1, b"new@example.test")
            .await
            .map(|_| ())
    })
    .await;
}

/// `wp_set_password()` stores the password's hash, which it answers, and
/// clears the reset key.
#[tokio::test]
async fn a_set_password_stores_its_hash() {
    rolled_back(async |write| {
        let hash = wp_set_password(write, b"new", 1).await.unwrap();
        let (_, user) = write.user(1).await.unwrap().unwrap();
        assert_eq!(user.pass, hash);
        assert!(check_password(b"new", hash.as_bytes()));
        assert_eq!(user.activation_key, "");
    })
    .await;
}

const LOGIN_URL: &str = "http://127.0.0.1:8081/wp-login.php";

fn codes(refused: &[Rejected]) -> Vec<&str> {
    refused.iter().map(|error| error.code).collect()
}

/// The registration form's users and refusals (the oracle's
/// `login-register`): a new user with the default role, a reset key and the
/// password nag, and nothing written for a login with a space before it, a
/// taken login or address, a login too long or an empty form.
#[tokio::test]
async fn registers_users_as_php_does() {
    let setup = async |write: &mut Write<'_>| {
        insert_ok(write, new_user("oracle-taken")).await;
    };
    check("login-register", setup, async |write, ()| {
        let cases: [(&[u8], &[u8], Option<&str>); 6] = [
            (b"oracle-new", b"oracle-new@example.test", None),
            (b" 10", b"ten@example.test", Some("invalid_username")),
            (
                b"oracle-taken",
                b"free@example.test",
                Some("username_exists"),
            ),
            (
                b"oracle-fresh",
                b"oracle-taken@example.test",
                Some("email_exists"),
            ),
            (&[b'a'; 61], b"long@example.test", Some("registerfail")),
            (b"", b"", Some("empty_username")),
        ];
        for (login, email, code) in cases {
            let registered = register_new_user(write, (login, email), LOGIN_URL).await;
            match (registered.unwrap(), code) {
                (Ok(key), None) => {
                    assert_eq!((&key.login[..], &key.email[..]), (login, email));
                    assert!(key.key.len() == 20 && key.id > 1);
                    // A random password, which nobody knows: not the empty one.
                    let pass = write.user(key.id).await.unwrap().unwrap().1.pass;
                    assert!(pass.starts_with("$wp$") && !check_password(b"", pass.as_bytes()));
                }
                (Err(refused), Some(code)) => assert_eq!(refused[0].code, code),
                (other, code) => panic!("{other:?} {code:?}"),
            }
        }
    })
    .await;
}

fn rejected_as(code: &'static str, message: &str) -> Rejected {
    Rejected {
        code,
        message: message.into(),
    }
}

/// Each error with its message, in the order the form adds them: the
/// username's, then the address's.
#[tokio::test]
async fn registration_errors_read_as_php_s() {
    rolled_back(async |write| {
        insert_ok(write, new_user("taken")).await;
        let admin = write.user(1).await.unwrap().unwrap().1.email;
        let cases: [(&[u8], &[u8], &[&str]); 9] = [
            (b"", b"", &["empty_username", "empty_email"]),
            (b"0", b"x", &["invalid_username", "invalid_email"]),
            (b"<b>", b"a@b", &["empty_username", "invalid_email"]),
            (b"a/b", b"a@b.test", &["invalid_username"]),
            (b" taken", b"a@b.test", &["invalid_username"]),
            (b"taken", b"a@b.test", &["username_exists"]),
            (b"Taken", b"a@b.test", &["username_exists"]),
            (b"fine", b"taken@example.test", &["email_exists"]),
            (b"fine", b"a@b.test", &[]),
        ];
        for (login, email, expected) in cases {
            let registered = register_new_user(write, (login, email), LOGIN_URL).await;
            match registered.unwrap() {
                Ok(_) => assert!(expected.is_empty(), "{login:?}"),
                Err(refused) => assert_eq!(codes(&refused), expected, "{login:?}"),
            }
        }
        let refused = register_new_user(write, (b"taken", b""), LOGIN_URL).await;
        let used = "<strong>Error:</strong> This username is already registered. Please choose another one.";
        let empty = "<strong>Error:</strong> Please type your email address.";
        assert_eq!(
            refused.unwrap().unwrap_err(),
            [
                rejected_as("username_exists", used),
                rejected_as("empty_email", empty)
            ]
        );
        let refused = register_new_user(write, (b"fine2", b"taken@example.test"), LOGIN_URL)
            .await
            .unwrap()
            .unwrap_err();
        let link = "<strong>Error:</strong> This email address is already registered. <a href=\"http://127.0.0.1:8081/wp-login.php\">Log in</a> with this address or choose another one.";
        assert_eq!(refused, [rejected_as("email_exists", link)]);
        let refused = register_new_user(write, (&[b'a'; 61], b"long@example.test"), LOGIN_URL)
            .await
            .unwrap()
            .unwrap_err();
        let admin = String::from_utf8(admin).unwrap();
        let fail = format!(
            "<strong>Error:</strong> Could not register you&hellip; please contact the <a href=\"mailto:{admin}\">site admin</a>!"
        );
        assert_eq!(refused, [rejected_as("registerfail", &fail)]);
        let invalid = register_new_user(write, (b"a/b", b"new@example.test"), LOGIN_URL).await;
        let message = "<strong>Error:</strong> This username is invalid because it uses illegal characters. Please enter a valid username.";
        assert_eq!(
            invalid.unwrap().unwrap_err(),
            [rejected_as("invalid_username", message)]
        );
        let wrong = register_new_user(write, (b"fine3", b"a@b"), LOGIN_URL).await;
        let message = "<strong>Error:</strong> The email address is not correct.";
        assert_eq!(
            wrong.unwrap().unwrap_err(),
            [rejected_as("invalid_email", message)]
        );
    })
    .await;
}

/// Every failed statement of a registration, passing or refused, fails it.
#[tokio::test]
async fn registrations_return_each_database_error() {
    let setup = async |write: &mut Write<'_>| insert_ok(write, new_user("taken")).await;
    fails_at_each_step(setup, async |write, _| {
        register_new_user(write, (b"fresh", b"fresh@example.test"), LOGIN_URL)
            .await?
            .unwrap();
        register_new_user(write, (b"taken", b"other@example.test"), LOGIN_URL)
            .await?
            .unwrap_err();
        register_new_user(write, (b"other", b"taken@example.test"), LOGIN_URL)
            .await?
            .unwrap_err();
        register_new_user(write, (&[b'a'; 61], b"long@example.test"), LOGIN_URL)
            .await?
            .unwrap_err();
        Ok(())
    })
    .await;
}

/// `illegal_user_logins` answering its value: a list, or one name.
struct Illegal(Value);

impl hyscribe_model::hooks::Dispatch for Illegal {
    fn attached(&self, hook: &str) -> bool {
        hook == "illegal_user_logins"
    }
    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        self.0.clone()
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

/// A login changes as the Change Username plugin changes it: refused for
/// each of its checks, the nicename and display name following only where
/// they were the old login.
#[tokio::test(flavor = "multi_thread")]
async fn changes_a_login_as_php_does() {
    rolled_back(async |write| {
        let refusals = [
            (999_999, "nobody", "invalid_user_id"),
            (1, "ab", "user_login_too_short"),
            (1, &"a".repeat(61), "user_login_too_long"),
            (1, "Ann Admin!", "invalid_username"),
            (1, "ADMIN", "existing_user_login"),
        ];
        for (id, login, code) in refusals {
            let changed = update_login(write, id, login.as_bytes(), NOOP).await;
            assert!(refused(changed, code), "{login}");
        }
        // Three characters and sixty, counted as characters.
        let caf = "caf\u{e9}".repeat(15);
        assert!(refused(
            update_login(write, 1, caf.as_bytes(), NOOP).await,
            "invalid_username"
        ));
        assert!(!update_login(write, 1, b"admin", NOOP).await.unwrap());
        let author = UserData {
            user_nicename: some("kept"),
            display_name: some("Kept Name"),
            ..new_user("oracle-old")
        };
        let author = insert_ok(write, author).await;
        assert!(update_login(write, author, b"abc", NOOP).await.unwrap());
        assert!(
            update_login(write, 1, "a".repeat(60).as_bytes(), NOOP)
                .await
                .unwrap()
        );
        let (login, admin) = write.user(1).await.unwrap().unwrap();
        assert_eq!(login, "a".repeat(60).as_bytes());
        assert_eq!(admin.nicename, "a".repeat(50).as_bytes());
        assert_eq!(admin.display_name, "a".repeat(60).as_bytes());
        let (login, kept) = write.user(author).await.unwrap().unwrap();
        assert_eq!(login, b"abc");
        assert_eq!(
            (kept.nicename, kept.display_name),
            (b"kept".to_vec(), b"Kept Name".to_vec())
        );
    })
    .await;
}

/// The hooks of `answers`, attached around `run`: what `illegal_user_logins`
/// answers, and the hooks fired.
async fn listing<T>(
    answer: Value,
    run: impl std::future::Future<Output = T>,
) -> (T, Vec<(String, Value, Vec<Value>)>) {
    let recorder = hyscribe_testkit::hooks::Recorder::new(&[("illegal_user_logins", answer)], &[]);
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
    let ran = hyscribe_model::hooks::within(Some(dispatch), run).await;
    (ran, recorder.fired())
}

fn names(names: &[&str]) -> Value {
    let list = names.iter().zip(0..);
    let text = |name: &str| Value::String(name.as_bytes().to_vec());
    Value::Array(list.map(|(name, n)| (Key::Int(n), text(name))).collect())
}

/// `wp_insert_user()` refuses a login `illegal_user_logins` lists, in any
/// case, with `invalid_username`, for a new user and for an update that
/// keeps the login; the filter is asked with an empty list, after the check
/// for a taken login.
#[tokio::test(flavor = "multi_thread")]
async fn a_listed_login_is_refused_by_the_insert() {
    rolled_back(async |write| {
        let later = insert_ok(write, new_user("later")).await;
        let data = new_user("Blocked");
        let blocked = wp_insert_user(write, &data);
        let (blocked, fired) = listing(names(&["blocked", "other"]), blocked).await;
        assert!(refused(blocked, "invalid_username"));
        let asked = fired
            .iter()
            .find(|(hook, ..)| hook == "illegal_user_logins");
        assert_eq!(
            asked,
            Some(&("illegal_user_logins".into(), Value::Array(vec![]), vec![]))
        );
        // The list holds the other login in capitals; a number reads as its digits.
        let upper = listing(names(&["OTHER"]), wp_insert_user(write, &new_user("other"))).await;
        assert!(refused(upper.0, "invalid_username"));
        let number = Value::Array(vec![(Key::Int(0), Value::Int(123))]);
        let digits = listing(number, wp_insert_user(write, &new_user("123"))).await;
        assert!(refused(digits.0, "invalid_username"));
        // A string answer reads as a list of one; nothing and null list none.
        let single = Value::String(b"single".to_vec());
        let one = listing(single, wp_insert_user(write, &new_user("single"))).await;
        assert!(refused(one.0, "invalid_username"));
        let nothing = [Value::Null, names(&["unlisted"]), Value::Array(vec![])];
        for (none, login) in nothing.into_iter().zip(["fine-a", "fine-b", "fine-c"]) {
            let fine = listing(none, wp_insert_user(write, &new_user(login)))
                .await
                .0;
            assert!(fine.is_ok(), "{login}");
        }
        // A taken login is refused as taken before the list is read.
        let data = new_user("later");
        let taken = wp_insert_user(write, &data);
        let (taken, fired) = listing(names(&["later"]), taken).await;
        assert!(refused(taken, "existing_user_login"));
        assert!(fired.iter().all(|(hook, ..)| hook != "illegal_user_logins"));
        // An update of a user whose login is listed is refused too.
        let change = UserData {
            id: later,
            display_name: some("Later"),
            ..UserData::default()
        };
        let updated = listing(names(&["LATER"]), wp_update_user(write, &change))
            .await
            .0;
        assert!(refused(updated, "invalid_username"));
        assert!(wp_update_user(write, &change).await.is_ok());
    })
    .await;
}

/// `illegal_user_logins` refuses a login it lists, its case ignored, or
/// names alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_the_filter_lists_is_refused() {
    let listed = Value::Array(vec![
        (Key::Int(0), text("Root")),
        (Key::Int(1), Value::Int(7)),
    ]);
    for (answer, login, code) in [
        (listed.clone(), "root", Some("invalid_username")),
        (listed, "rooted", None),
        (text("boss"), "BOSS", Some("invalid_username")),
    ] {
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(Illegal(answer));
        rolled_back(async |write| {
            let changed = hyscribe_model::hooks::within(Some(dispatch), async {
                update_login(write, 1, login.as_bytes(), NOOP).await
            })
            .await;
            match code {
                Some(code) => assert!(refused(changed, code), "{login}"),
                None => assert!(changed.unwrap(), "{login}"),
            }
        })
        .await;
    }
}

/// A new login the filter lists is refused as `wp_insert_user()` refuses it.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_login_the_filter_lists_is_refused() {
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Illegal(text("Root")));
    rolled_back(async |write| {
        let (listed, other) = hyscribe_model::hooks::within(Some(dispatch), async {
            let listed = wp_insert_user(write, &new_user("root")).await;
            (listed, wp_insert_user(write, &new_user("rooted")).await)
        })
        .await;
        assert!(refused(listed, "invalid_username"));
        assert!(other.is_ok());
    })
    .await;
}

/// An account is created with the password given, or with one nobody is
/// told, which the admin asks its user to change.
#[tokio::test]
async fn an_account_is_created_with_or_without_a_password() {
    rolled_back(async |write| {
        let given = create_account(write, new_user("oracle-given"), false)
            .await
            .unwrap();
        let mut others = Vec::new();
        for (login, pass) in [("oracle-none", None), ("oracle-blank", some("0"))] {
            let data = UserData {
                user_pass: pass,
                ..new_user(login)
            };
            others.push(create_account(write, data, true).await.unwrap());
        }
        let (_, row) = write.user(given).await.unwrap().unwrap();
        assert!(check_password(b"A pass phrase", row.pass.as_bytes()));
        let key = "default_password_nag";
        let nag = get_metadata(write, Meta::User, given, key).await.unwrap();
        assert!(nag.is_empty());
        let pointers = "dismissed_wp_pointers";
        let seen = get_metadata(write, Meta::User, given, pointers).await;
        assert!(seen.unwrap().is_empty());
        for id in others {
            let (_, row) = write.user(id).await.unwrap().unwrap();
            assert!(row.pass.starts_with("$wp$"));
            assert!(!check_password(b"", row.pass.as_bytes()));
            assert!(!check_password(b"0", row.pass.as_bytes()));
            let nag = get_metadata(write, Meta::User, id, key).await.unwrap();
            assert_eq!(nag, [text("1")]);
            let seen = get_metadata(write, Meta::User, id, pointers).await;
            assert_eq!(seen.unwrap(), [text("")]);
        }
        let taken = create_account(write, new_user("oracle-given"), false).await;
        assert!(refused(taken, "existing_user_login"));
    })
    .await;
}

#[tokio::test]
async fn new_accounts_return_each_database_error() {
    fails_at_each_step(nothing, async |write, ()| {
        let data = UserData {
            user_pass: None,
            ..new_user("oracle-account")
        };
        create_account(write, data, true).await.map(drop)
    })
    .await;
}

#[tokio::test]
async fn only_a_changed_login_ends_its_users_sessions_in_the_write() {
    rolled_back(async |write| {
        let key = "session_tokens";
        let other = insert_ok(write, new_user("oracle-other")).await;
        for id in [1, 1, other] {
            write
                .add_meta(Meta::User, id, key, Some(b"a:0:{}"))
                .await
                .unwrap();
        }
        assert!(!update_login(write, 1, b"admin", NOOP).await.unwrap());
        assert!(refused(
            update_login(write, 1, b"ab", NOOP).await,
            "user_login_too_short"
        ));
        assert_eq!(write.meta_ids(Meta::User, 1, key).await.unwrap().len(), 2);
        assert!(update_login(write, 1, b"oracle-new", NOOP).await.unwrap());
        assert!(write.meta_ids(Meta::User, 1, key).await.unwrap().is_empty());
        assert_eq!(
            write.meta_ids(Meta::User, other, key).await.unwrap().len(),
            1
        );
    })
    .await;
}

/// What `profile_update` and the ending of the caller's sessions did, in
/// the order they ran.
struct Ran(std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>);

impl hyscribe_model::hooks::Dispatch for Ran {
    fn attached(&self, hook: &str) -> bool {
        hook == "profile_update"
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, _: &str, _: &[Value]) {
        self.0.lock().unwrap().push("profile_update");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn profile_update_fires_only_once_the_sessions_ended() {
    for (ends, ran) in [(true, vec!["end", "profile_update"]), (false, vec!["end"])] {
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(Ran(log.clone()));
        rolled_back(async |write| {
            let end = || {
                log.lock().unwrap().push("end");
                if ends {
                    Ok(())
                } else {
                    Err(std::io::ErrorKind::Other.into())
                }
            };
            let done = hyscribe_model::hooks::within(Some(dispatch), async {
                update_login(write, 1, b"oracle-new", end).await
            })
            .await;
            assert_eq!(done.is_ok(), ends);
            assert!(ends || matches!(done, Err(Error::Sessions(_))));
        })
        .await;
        assert_eq!(*log.lock().unwrap(), ran);
    }
}

#[tokio::test]
async fn login_changes_return_each_database_error() {
    let setup = async |write: &mut Write<'_>| {
        let id = insert_ok(write, new_user("oracle-change")).await;
        write
            .add_meta(Meta::User, id, "session_tokens", Some(b"a:0:{}"))
            .await
            .unwrap();
        id
    };
    fails_at_each_step(setup, async |write, id| {
        update_login(write, id, b"oracle-changed", NOOP).await?;
        Ok(())
    })
    .await;
}

/// A nicename that follows its login is made as `wp_insert_user()` makes
/// one: sanitized, at most 50 characters and no other user's.
#[tokio::test]
async fn a_following_nicename_is_made_as_a_new_user_s() {
    rolled_back(async |write| {
        let taken = UserData {
            user_nicename: some("taken"),
            ..new_user("oracle-other")
        };
        insert_ok(write, taken).await;
        let id = insert_ok(write, new_user("oracle-old")).await;
        for (login, nicename) in [
            ("Bob Smith@x.com", "bob-smithx-com"),
            ("Oracle-Plain", "bob-smithx-com"),
        ] {
            assert!(
                update_login(write, id, login.as_bytes(), NOOP)
                    .await
                    .unwrap()
            );
            let (_, row) = write.user(id).await.unwrap().unwrap();
            assert_eq!(row.nicename, nicename.as_bytes(), "{login}");
        }
        for (from, login, nicename) in [
            ("oracle-a", "taken", "taken-2"),
            ("oracle-b", "Oracle-B2", "oracle-b2"),
        ] {
            let id = insert_ok(write, new_user(from)).await;
            assert!(
                update_login(write, id, login.as_bytes(), NOOP)
                    .await
                    .unwrap()
            );
            let (_, row) = write.user(id).await.unwrap().unwrap();
            assert_eq!(row.nicename, nicename.as_bytes(), "{login}");
        }
        // Nothing is left of it: refused, unless the nicename stays.
        let id = insert_ok(write, new_user("oracle-c")).await;
        let empty = update_login(write, id, b"@@@", NOOP).await;
        assert!(refused(empty, "empty_user_nicename"));
        assert_eq!(write.user(id).await.unwrap().unwrap().0, b"oracle-c");
        let kept = UserData {
            user_nicename: some("kept"),
            ..new_user("oracle-d")
        };
        let id = insert_ok(write, kept).await;
        assert!(update_login(write, id, b"@@@", NOOP).await.unwrap());
        assert_eq!(write.user(id).await.unwrap().unwrap().1.nicename, b"kept");
    })
    .await;
}

/// The registration form adds `invalid_username` for a listed login, as it
/// does for none that is empty, invalid or taken; the address is still
/// checked.
#[tokio::test(flavor = "multi_thread")]
async fn a_listed_login_is_refused_by_the_registration() {
    rolled_back(async |write| {
        insert_ok(write, new_user("taken")).await;
        let blocked = register_new_user(write, (b"Blocked", b"fine@example.test"), LOGIN_URL);
        let (blocked, _) = listing(names(&["blocked"]), blocked).await;
        let message = "<strong>Error:</strong> Sorry, that username is not allowed.";
        assert_eq!(
            blocked.unwrap().unwrap_err(),
            [rejected_as("invalid_username", message)]
        );
        let both = register_new_user(write, (b"blocked", b"bad"), LOGIN_URL);
        let both = listing(names(&["blocked"]), both)
            .await
            .0
            .unwrap()
            .unwrap_err();
        assert_eq!(codes(&both), ["invalid_username", "invalid_email"]);
        // The list is read only for a login that passes the other checks.
        for login in [&b""[..], b"a/b", b"taken"] {
            let run = register_new_user(write, (login, b"fine@example.test"), LOGIN_URL);
            let (_, fired) = listing(names(&["taken", "a/b"]), run).await;
            assert!(
                fired.iter().all(|(hook, ..)| hook != "illegal_user_logins"),
                "{login:?}"
            );
        }
        let run = register_new_user(write, (b"allowed", b"allowed@example.test"), LOGIN_URL);
        assert!(listing(names(&["blocked"]), run).await.0.unwrap().is_ok());
    })
    .await;
}

/// The `illegal_user_logins` answers one after another, the last for each
/// later ask, counting the asks.
struct Asked {
    answers: Vec<Value>,
    asked: std::sync::atomic::AtomicUsize,
}

impl hyscribe_model::hooks::Dispatch for Asked {
    fn attached(&self, hook: &str) -> bool {
        hook == "illegal_user_logins"
    }
    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        let at = self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let last = self.answers.len().saturating_sub(1);
        self.answers.get(at.min(last)).cloned().unwrap_or_default()
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

/// `run` with `illegal_user_logins` answering `answers` in turn.
async fn answering<T>(answers: Vec<Value>, run: impl std::future::Future<Output = T>) -> T {
    let asked = Asked {
        answers,
        asked: 0.into(),
    };
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(asked);
    hyscribe_model::hooks::within(Some(dispatch), run).await
}

/// A reset key for a user whose login the filter lists later is PHP's
/// `WP_Error` from `wp_update_user()`, not a failure: the key is not kept,
/// the lost password form and the registration answer it, and the login's
/// clearing of a reset key never asks the filter.
#[tokio::test(flavor = "multi_thread")]
async fn a_reset_key_of_a_listed_login_is_a_refusal() {
    rolled_back(async |write| {
        let id = insert_ok(write, new_user("later-banned")).await;
        let banned = names(&["Later-Banned"]);
        let refusal = answering(vec![banned.clone()], get_password_reset_key(write, id))
            .await
            .unwrap()
            .unwrap_err();
        let message = "Sorry, that username is not allowed.";
        assert_eq!(
            (refusal.code, refusal.message.as_str()),
            ("invalid_username", message)
        );
        let (_, row) = write.user(id).await.unwrap().unwrap();
        assert_eq!(row.activation_key, "");
        // The lost password form returns the same refusal.
        let lost = retrieve_password(write, b"later-banned");
        let lost = answering(vec![banned.clone()], lost).await.unwrap();
        assert_eq!(lost.unwrap_err().code, "invalid_username");
        // The registration lists the login only once its user is made.
        let made = register_new_user(write, (b"fresh-one", b"fresh@example.test"), LOGIN_URL);
        let listed = vec![
            Value::Array(vec![]),
            Value::Array(vec![]),
            names(&["fresh-one"]),
        ];
        let made = answering(listed, made).await.unwrap().unwrap_err();
        assert_eq!(codes(&made), ["invalid_username"]);
        // Clearing the key is a plain update of the column.
        let kept = UserData {
            id,
            user_activation_key: some("1:key"),
            ..UserData::default()
        };
        wp_update_user(write, &kept).await.unwrap();
        answering(vec![banned], clear_activation_key(write, id))
            .await
            .unwrap();
        let (_, row) = write.user(id).await.unwrap().unwrap();
        assert_eq!(row.activation_key, "");
    })
    .await;
}

#[derive(Default)]
struct CountHooks {
    seen: std::sync::Mutex<Vec<String>>,
    only_options: bool,
}

impl hyscribe_model::hooks::Dispatch for CountHooks {
    fn attached(&self, hook: &str) -> bool {
        hook == "update_option_user_count"
            || !self.only_options && matches!(hook, "user_register" | "deleted_user")
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, hook: &str, args: &[Value]) {
        assert_eq!(hook, "update_option_user_count");
        assert_eq!(args[2], text("user_count"));
        self.seen.lock().unwrap().push(hook.into());
    }

    fn action_between(&self, hook: &str, args: &[Value], range: (i32, i32)) {
        use crate::actions::{Job, run_in_firing_write};

        assert!(matches!(hook, "user_register" | "deleted_user"));
        if self.only_options {
            assert!(args.is_empty());
        } else {
            assert!(args[0].to_int() > 1);
            if hook == "user_register" {
                assert_eq!(args[1].get_str("user_login"), Some(&text("oracle-count")));
                assert!(args[1].get_str("user_pass").is_none());
            }
        }
        let (send, recv) = std::sync::mpsc::channel();
        let job: Job = Box::new(move |w| {
            Box::pin(async move {
                let count = get_option(w, "user_count").await.unwrap();
                send.send(count.to_int()).unwrap();
            })
        });
        assert!(run_in_firing_write(job).is_ok());
        let count = recv.recv().unwrap();
        let mut seen = self.seen.lock().unwrap();
        seen.push(format!("{hook} {range:?} {count}"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn user_counts_run_at_ten_before_plugins_of_the_same_priority() {
    use hyscribe_model::hooks::within;
    use std::sync::Arc;

    for only_options in [false, true] {
        let hooks = Arc::new(CountHooks {
            only_options,
            ..CountHooks::default()
        });
        rolled_back(async |write| {
            write.update_option("user_count", b"1").await.unwrap();
            within(Some(hooks.clone()), async {
                let id = insert_ok(write, new_user("oracle-count")).await;
                assert!(
                    wp_delete_user(write, id, None, &admin())
                        .await
                        .unwrap()
                        .is_some()
                );
            })
            .await;
        })
        .await;
        assert_eq!(
            *hooks.seen.lock().unwrap(),
            [
                "user_register (-2147483648, 9) 1",
                "update_option_user_count",
                "user_register (10, 2147483647) 2",
                "deleted_user (-2147483648, 9) 2",
                "update_option_user_count",
                "deleted_user (10, 2147483647) 1",
            ]
        );
    }
}

struct Heard(std::sync::Mutex<Vec<(String, Vec<Value>)>>);

impl hyscribe_model::hooks::Dispatch for Heard {
    fn attached(&self, hook: &str) -> bool {
        matches!(
            hook,
            "user_register" | "profile_update" | "delete_user" | "deleted_user"
        )
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, hook: &str, args: &[Value]) {
        let mut heard = self.0.lock().unwrap();
        heard.push((hook.to_string(), args.to_vec()));
    }
}

/// A user's actions are handed the ID first, then the user before an update,
/// or the user an account passes its posts to and the user deleted.
#[tokio::test(flavor = "multi_thread")]
async fn user_actions_are_handed_their_arguments() {
    use hyscribe_model::hooks::within;
    use std::sync::Arc;

    let heard = Arc::new(Heard(std::sync::Mutex::default()));
    rolled_back(async |write| {
        within(Some(heard.clone()), async {
            let first = insert_ok(write, new_user("heard-a")).await;
            let named = UserData {
                id: first,
                display_name: some("Heard"),
                ..UserData::default()
            };
            wp_update_user(write, &named).await.unwrap();
            assert!(update_login(write, first, b"heard-b", NOOP).await.unwrap());
            let heir = insert_ok(write, new_user("heard-c")).await;
            assert!(
                wp_delete_user(write, first, Some(heir), &admin())
                    .await
                    .unwrap()
                    .is_some()
            );
            assert!(
                wp_delete_user(write, heir, None, &admin())
                    .await
                    .unwrap()
                    .is_some()
            );
            let heard = heard.0.lock().unwrap();
            let hooks: Vec<_> = heard.iter().map(|(hook, _)| hook.as_str()).collect();
            assert_eq!(
                hooks,
                [
                    "user_register",
                    "profile_update",
                    "profile_update",
                    "user_register",
                    "delete_user",
                    "deleted_user",
                    "delete_user",
                    "deleted_user",
                ]
            );
            let id = |n: usize, at: usize| heard[n].1[at].to_int();
            assert_eq!(id(0, 0), first.cast_signed());
            assert_eq!((id(1, 0), heard[1].1.len()), (first.cast_signed(), 3));
            assert_eq!((id(2, 0), heard[2].1.len()), (first.cast_signed(), 3));
            assert_eq!(heard[4].1[1], Value::Int(heir.cast_signed()));
            assert!(matches!(&heard[4].1[2], Value::Object { class, .. } if class == b"WP_User"));
            assert_eq!(heard[6].1[1], Value::Null);
            assert_eq!(heard[7].1[1], Value::Null);
        })
        .await;
    })
    .await;
}

/// What the lost password hooks are handed, and the answer to
/// `lostpassword_errors`.
struct Lost {
    seen: std::sync::Mutex<Vec<Vec<Value>>>,
    answer: Value,
}

impl hyscribe_model::hooks::Dispatch for Lost {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("lostpassword_")
    }

    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        if hook == "lostpassword_errors" {
            return self.answer.clone();
        }
        value
    }

    fn action(&self, hook: &str, args: &[Value]) {
        if hook == "lostpassword_post" {
            self.seen.lock().unwrap().push(args.to_vec());
        }
    }
}

/// An extension's check on the lost password form is handed core's error
/// and the user as PHP's `WP_Error` and `WP_User`, and refuses with the
/// first message of its answer, cleaned, where core found nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_can_refuse_a_lost_password_request() {
    use hyscribe_model::form_errors::wp_error;
    use std::sync::Arc;

    let refusing = |answer| {
        Arc::new(Lost {
            seen: Default::default(),
            answer,
        })
    };
    rolled_back(async |write| {
        let id = insert_ok(write, new_user("oracle-lost")).await;
        let answer = wp_error(&[("any", "<b>No</b><script>x</script>"), ("other", "Two")]);
        let hooks = refusing(answer);
        let refused = hyscribe_model::hooks::within(Some(hooks.clone()), async {
            retrieve_password(write, b"oracle-lost").await.unwrap()
        })
        .await;
        let refusal = refused.unwrap_err();
        assert_eq!(refusal.code, "extension_check");
        assert_eq!(refusal.message, "<b>No</b>");
        let seen = hooks.seen.lock().unwrap().clone();
        assert_eq!(seen[0][0], wp_error(&[]));
        assert_eq!(seen[0][1], hyscribe_model::form_errors::wp_user(id, None));

        // Core's own error stays, and an unknown account is handed as false.
        let hooks = refusing(wp_error(&[("any", "Ext")]));
        let refused = hyscribe_model::hooks::within(Some(hooks.clone()), async {
            retrieve_password(write, b"nobody").await.unwrap()
        })
        .await;
        assert_eq!(refused.unwrap_err().code, "extension_check");
        assert_eq!(hooks.seen.lock().unwrap()[0][1], Value::Bool(false));
        let hooks = refusing(wp_error(&[("any", "Ext")]));
        let refused = hyscribe_model::hooks::within(Some(hooks.clone()), async {
            retrieve_password(write, b"").await.unwrap()
        })
        .await;
        let refusal = refused.unwrap_err();
        assert_eq!(refusal.code, "empty_username");
        assert_eq!(
            hooks.seen.lock().unwrap()[0][0],
            wp_error(&[("empty_username", &refusal.message)])
        );

        // An answer that is not an error changes nothing.
        let hooks = refusing(Value::Bool(true));
        let found = hyscribe_model::hooks::within(Some(hooks), async {
            retrieve_password(write, b"oracle-lost").await.unwrap()
        })
        .await;
        assert_eq!(found.unwrap().unwrap().id, id);
    })
    .await;
}

/// A registration one of its checks did not run to its end on is refused
/// after core's own errors, and makes no user.
#[tokio::test(flavor = "multi_thread")]
async fn a_registration_that_was_not_checked_is_refused() {
    use hyscribe_model::hooks::within;
    use hyscribe_testkit::hooks::unrun;

    for hook in [
        "user_registration_email",
        "register_post",
        "registration_errors",
    ] {
        rolled_back(async |write| {
            let given = (&b"oracle-new"[..], &b"new@example.test"[..]);
            let refused = register_new_user(write, given, "");
            let refused = within(Some(unrun(&[hook], None)), refused).await;
            let errors = refused.unwrap().unwrap_err();
            assert_eq!(codes(&errors), ["extension_check"], "{hook}");
            let id = write.user_id_by_login(b"oracle-new").await.unwrap();
            assert_eq!(id, None, "{hook}");
            let refused = register_new_user(write, (b"", given.1), "");
            let refused = within(Some(unrun(&[hook], None)), refused).await;
            let errors = refused.unwrap().unwrap_err();
            assert_eq!(codes(&errors), ["empty_username", "extension_check"]);
        })
        .await;
    }
}

/// A lost password request one of its checks did not run to its end on is
/// refused and makes no key; core's own refusal stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_password_request_that_was_not_checked_is_refused() {
    use hyscribe_model::hooks::within;
    use hyscribe_testkit::hooks::unrun;

    rolled_back(async |write| {
        insert_ok(write, new_user("oracle-lost")).await;
        for hook in [
            "lostpassword_user_data",
            "lostpassword_post",
            "lostpassword_errors",
        ] {
            let asked = async |write: &mut Write<'_>, login: &[u8]| {
                let asked = retrieve_password(write, login);
                within(Some(unrun(&[hook], None)), asked).await.unwrap()
            };
            let refusal = asked(write, b"oracle-lost").await.unwrap_err();
            assert_eq!(refusal.code, "extension_check", "{hook}");
            assert!(refusal.message.contains("could not be checked"), "{hook}");
            let refusal = asked(write, b"no@one.test").await.unwrap_err();
            assert_eq!(refusal.code, "invalid_email", "{hook}");
        }
        let asked = retrieve_password(write, b"oracle-lost");
        let kept = within(Some(unrun(&["another_hook"], None)), asked).await;
        assert!(kept.unwrap().is_ok());
    })
    .await;
}

/// A `sanitize_title` filter's nicename is stored when valid, refused as too
/// long over 50 characters, and refused by `stored_whole()` when invalid UTF-8.
#[tokio::test(flavor = "multi_thread")]
async fn a_filtered_nicename_is_checked_before_storing() {
    use std::sync::Arc;

    struct Slug(Vec<u8>);
    impl hyscribe_model::hooks::Dispatch for Slug {
        fn attached(&self, hook: &str) -> bool {
            hook == "sanitize_title"
        }

        fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
            Value::String(self.0.clone())
        }

        fn filtering(
            &self,
            hook: &str,
            value: Value,
            args: &[Value],
            core: &mut dyn FnMut(Option<i32>, Value) -> Value,
        ) -> Value {
            let value = core(Some(10), value);
            let value = self.filter(hook, value, args);
            core(None, value)
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let with = |slug: Vec<u8>| -> Arc<dyn hyscribe_model::hooks::Dispatch> { Arc::new(Slug(slug)) };
    rolled_back(async |write| {
        let id = hyscribe_model::hooks::within(
            Some(with(b"custom-nick".to_vec())),
            wp_insert_user(write, &new_user("oracle-filt-ok")),
        )
        .await
        .unwrap();
        let (_, stored) = write.user(id).await.unwrap().unwrap();
        assert_eq!(stored.nicename, b"custom-nick");
        let long = hyscribe_model::hooks::within(
            Some(with(vec![b'n'; 51])),
            wp_insert_user(write, &new_user("oracle-filt-long")),
        )
        .await;
        assert!(refused(long, "user_nicename_too_long"));
        let invalid = hyscribe_model::hooks::within(
            Some(with(b"bad\xffnick".to_vec())),
            wp_insert_user(write, &new_user("oracle-filt-bad")),
        )
        .await;
        assert!(refused(invalid, "user_not_stored"));
    })
    .await;
}

/// `get_password_reset_key()` of a missing user answers `invalidcombo`
/// before firing any reset hook.
#[tokio::test(flavor = "multi_thread")]
async fn get_password_reset_key_of_missing_user_refuses_before_hooks() {
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Seen(Mutex<Vec<String>>);

    impl hyscribe_model::hooks::Dispatch for Seen {
        fn attached(&self, _: &str) -> bool {
            true
        }
        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }
        fn action(&self, hook: &str, _: &[Value]) {
            self.0.lock().unwrap().push(hook.into());
        }
    }

    rolled_back(async |write| {
        let seen = Arc::new(Seen::default());
        let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
        let refused = hyscribe_model::hooks::within(Some(dispatch), async {
            get_password_reset_key(write, 999_999_999).await.unwrap()
        })
        .await;
        let refusal = refused.unwrap_err();
        assert_eq!(refusal.code, "invalidcombo");
        assert_eq!(refusal.message, NO_ACCOUNT);
        assert!(seen.0.lock().unwrap().is_empty());
    })
    .await;
}

/// `send_retrieve_password_email` runs before `get_password_reset_key()`,
/// receives the login and user without secrets, and returning false stores
/// no reset key and skips the reset key actions.
#[tokio::test(flavor = "multi_thread")]
async fn send_retrieve_password_email_filter_controls_key_storage() {
    use std::sync::{Arc, Mutex};

    struct ResetFilter {
        answer: Value,
        seen: Mutex<Vec<Vec<Value>>>,
        actions: Mutex<Vec<String>>,
    }

    impl hyscribe_model::hooks::Dispatch for ResetFilter {
        fn attached(&self, hook: &str) -> bool {
            matches!(
                hook,
                "send_retrieve_password_email"
                    | "retreive_password"
                    | "retrieve_password"
                    | "retrieve_password_key"
            )
        }
        fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
            if hook == "send_retrieve_password_email" {
                let mut given = vec![value];
                given.extend(args.iter().cloned());
                self.seen.lock().unwrap().push(given);
                return self.answer.clone();
            }
            value
        }
        fn action(&self, hook: &str, _: &[Value]) {
            self.actions.lock().unwrap().push(hook.into());
        }
    }

    rolled_back(async |write| {
        let id = insert_ok(write, new_user("oracle-lost")).await;
        let hook = Arc::new(ResetFilter {
            answer: Value::Bool(false),
            seen: Default::default(),
            actions: Default::default(),
        });
        let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = hook.clone();
        let res = hyscribe_model::hooks::within(Some(dispatch), async {
            retrieve_password(write, b" oracle-lost@example.test ")
                .await
                .unwrap()
        })
        .await;
        assert!(res.unwrap().is_none());
        assert!(hook.actions.lock().unwrap().is_empty());
        let (_, row) = write.user(id).await.unwrap().unwrap();
        assert_eq!(row.activation_key, "");
        {
            let seen = hook.seen.lock().unwrap();
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0][0], Value::Bool(true));
            assert_eq!(
                seen[0][1],
                Value::String(b"oracle-lost@example.test".to_vec())
            );
            // The user as the hooks beside it get it: no password, key,
            // address or roles.
            assert_eq!(seen[0][2], crate::users::wp_user(id, b"oracle-lost", &row));
        }

        // Returning true proceeds to `get_password_reset_key()` and stores a key.
        let allow = Arc::new(ResetFilter {
            answer: Value::Bool(true),
            seen: Default::default(),
            actions: Default::default(),
        });
        let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = allow.clone();
        let res = hyscribe_model::hooks::within(Some(dispatch), async {
            retrieve_password(write, b"oracle-lost").await.unwrap()
        })
        .await;
        let key = res.unwrap().unwrap();
        assert_eq!(key.id, id);
        assert_eq!(
            *allow.actions.lock().unwrap(),
            [
                "retreive_password",
                "retrieve_password",
                "retrieve_password_key",
            ]
        );
        let (_, row) = write.user(id).await.unwrap().unwrap();
        assert!(!row.activation_key.is_empty());
    })
    .await;
}
