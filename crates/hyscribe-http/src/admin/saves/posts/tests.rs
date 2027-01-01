// SPDX-License-Identifier: AGPL-3.0-or-later

//! The posts lists' handlers through `act()` against the write oracle
//! (`reference/writes/actions-posts-admin.php`): each setup writes what
//! PHP's does, and the action must write PHP's rows.

use std::sync::Arc;

use hyscribe_config::Mode;
use hyscribe_db::{Connection, Writer};
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use hyscribe_write::posts::{wp_insert_post_data, wp_insert_registered_post};
use hyscribe_write::terms::{TermArgs, TermRef, wp_insert_term, wp_set_object_terms};
use hyscribe_write::users::{UserData, wp_insert_user};

use super::*;
use crate::admin::saves::tests::unread::Unread;
use crate::admin::saves::tests::{SITE, acted, asked, fields, turn, writer};
use crate::admin::saves::{Ajax, ajax_handler, handler};

/// What `screen`'s handler answers `user`'s `query` and `body` on a site
/// with `constants`, as one action on `conn` once every statement budget
/// short of it has failed.
async fn answered(
    writer: &Writer,
    conn: &mut Connection,
    asked: (u64, &str, Constants),
    sent: (&str, &str),
) -> Result<Answer, String> {
    let request = crate::admin::saves::tests::types::request();
    answered_within(request, (writer, conn), asked, sent).await
}

/// The same with the hooks of `request`.
async fn answered_within(
    request: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch>,
    (writer, conn): (&Writer, &mut Connection),
    (user, screen, constants): (u64, &str, Constants),
    (query, body): (&str, &str),
) -> Result<Answer, String> {
    let (get, post) = (fields(query), fields(body));
    let uri = format!("/hs-admin/{screen}?{query}");
    let asked = Asked {
        user,
        now: crate::now(),
        form: None,
        ..asked(&uri, &get, &post)
    };
    let action = action(screen, &asked);
    let answer = async {
        match screen {
            // Quick Edit's answers as pages: its text, or nothing for its row.
            "admin-ajax" => {
                let handler = ajax_handler(&action).unwrap();
                let saved = acted(
                    writer,
                    conn,
                    (handler, &Unread(constants, false, None, None)),
                    &asked,
                )
                .await;
                saved.map(|saved| match saved {
                    Ajax::Text(text) => Answer::Page(text),
                    _ => Answer::Page(String::new()),
                })
            }
            _ => {
                let handler = handler(screen, &action).unwrap();
                acted(
                    writer,
                    conn,
                    (handler, &Unread(constants, false, None, None)),
                    &asked,
                )
                .await
            }
        }
    };
    let answer = hyscribe_model::hooks::within(Some(request), answer).await;
    answer.map_err(|err| format!("{err:?}"))
}

/// User 1's context, as the setups write.
pub(in crate::admin) fn admin() -> Context {
    Context {
        can_publish: true,
        ..crate::admin::saves::dashboard::context(1, SITE, SITE, Default::default())
    }
}

/// Runs `f` as one committed action on `conn`, as a setup does.
async fn setup<T>(
    writer: &Writer,
    conn: &mut Connection,
    f: impl AsyncFnOnce(&mut Write<'_>, &Context) -> Result<T, Error>,
) -> Result<T, String> {
    let mut write = writer
        .begin_on(conn)
        .await
        .map_err(|err| format!("{err:?}"))?;
    let value = f(&mut write, &admin())
        .await
        .map_err(|err| format!("{err:?}"))?;
    write.commit().await.map_err(|err| format!("{err:?}"))?;
    Ok(value)
}

/// `$posts_admin_lock( $id )`: another user's fresh edit lock.
async fn lock(write: &mut Write<'_>, id: u64) -> Result<(), Error> {
    let some = |text: &str| Some(text.as_bytes().to_vec());
    let user = UserData {
        user_login: some("oracle-editing"),
        user_pass: some("A pass phrase"),
        user_email: some("oracle-editing@example.test"),
        ..UserData::default()
    };
    let user = wp_insert_user(write, &user).await?;
    let lock = Value::String(format!("{}:{user}", crate::now()).into_bytes());
    update_metadata(write, Meta::Post, id, "_edit_lock", &lock, &Value::Null).await?;
    Ok(())
}

/// The post with `import_id`, `title`, `status` and `post_type`.
fn oracle_post(import_id: u64, title: &str, (status, post_type): (&str, &str)) -> PostArgs {
    PostArgs {
        import_id,
        title: title.as_bytes().to_vec(),
        content: b"Its content.".to_vec(),
        status: status.into(),
        post_type: post_type.into(),
        author: Some(1),
        ..PostArgs::default()
    }
}

/// `$posts_admin_quick( $id )`'s fields, `more` over them.
fn quick(id: u64, more: &str) -> String {
    let mut fields = format!(
        "mm=10&jj=27&aa=2026&hh=08&mn=08&ss=15&post_author=1&post_password=&_status=publish\
         &post_view=list&action=inline-save&post_ID={id}&edit_date=true&post_status=\
         &hidden_mm=10&hidden_jj=27&hidden_aa=2026&hidden_hh=08&hidden_mn=08"
    );
    if id == 1 {
        fields.push_str("&comment_status=open&ping_status=open&post_format=0");
    }
    format!("{fields}&{more}")
}

async fn check<T>(
    golden: &str,
    setup: impl AsyncFnOnce(&mut Connection) -> Result<T, String>,
    action: impl AsyncFnOnce(&mut Connection, T) -> Result<(), String>,
) {
    let checked = check_writes(&fixture_database(), golden, setup, action).await;
    checked.unwrap_or_else(|differences| panic!("{differences}"));
}

/// `post.php`'s trash, restore and delete write PHP's rows.
#[tokio::test]
async fn post_php_writes_as_php() {
    let _turn = turn().await;
    let writer = &writer().await;
    let trashed = async |conn: &mut Connection| {
        setup(writer, conn, async |w, ctx| wp_trash_post(w, ctx, 1).await).await
    };
    let post_php = async |conn: &mut Connection, query: &str| {
        let answer = answered(writer, conn, (1, "post", Constants::default()), (query, "")).await?;
        assert!(matches!(answer, Answer::Redirect(_)), "{query}");
        Ok(())
    };
    check(
        "admin-post-trash",
        async |_| Ok(()),
        async |conn, ()| post_php(conn, "post=1&action=trash").await,
    )
    .await;
    check("admin-post-untrash", trashed, async |conn, _| {
        post_php(conn, "post=1&action=untrash").await
    })
    .await;
    check("admin-post-delete", trashed, async |conn, _| {
        post_php(conn, "post=1&action=delete").await
    })
    .await;
}

/// `edit.php`'s bulk actions and Empty Trash write PHP's rows.
#[tokio::test]
async fn bulk_actions_write_as_php() {
    let _turn = turn().await;
    let writer = &writer().await;
    let trashed = async |conn: &mut Connection, ids: &[u64]| {
        setup(writer, conn, async |w, ctx| {
            for &id in ids {
                wp_trash_post(w, ctx, id).await?;
            }
            Ok(())
        })
        .await
    };
    let edit = async |conn: &mut Connection, query: &str| {
        let answer = answered(writer, conn, (1, "edit", Constants::default()), (query, "")).await?;
        assert!(matches!(answer, Answer::Redirect(_)), "{query}");
        Ok(())
    };
    check(
        "admin-posts-bulk-trash",
        async |conn| setup(writer, conn, async |w, _| lock(w, 2).await).await,
        async |conn, ()| edit(conn, "post_type=page&action=trash&post[]=2&post[]=3").await,
    )
    .await;
    check(
        "admin-posts-bulk-undo",
        async |conn| trashed(conn, &[1]).await,
        async |conn, ()| edit(conn, "doaction=undo&action=untrash&ids=1").await,
    )
    .await;
    check(
        "admin-posts-bulk-delete",
        async |conn| trashed(conn, &[1]).await,
        async |conn, ()| edit(conn, "action=delete&post[]=1&post[]=2").await,
    )
    .await;
    check(
        "admin-posts-empty-trash",
        async |conn| trashed(conn, &[1, 2]).await,
        async |conn, ()| edit(conn, "action=-1&delete_all=Empty+Trash&post_status=trash").await,
    )
    .await;
    check(
        "admin-posts-bulk-edit",
        async |conn| {
            setup(writer, conn, async |w, ctx| {
                let post = oracle_post(960, "A bulk edited post", ("draft", "post"));
                hyscribe_write::posts::wp_insert_post(w, ctx, post).await
            })
            .await
        },
        async |conn, id| {
            let query = format!(
                "post_type=post&action=edit&bulk_edit=Update&post[]=1&post[]={id}\
                 &post_category[]=0&tax_input[post_tag]=Bulk+tag&post_author=-1\
                 &comment_status=closed&ping_status=&_status=pending&post_format=-1&sticky=sticky"
            );
            edit(conn, &query).await
        },
    )
    .await;
}

/// Posts as (ID, type, status) and kind terms as (post ID, name).
pub(crate) type OwnPosts<'a> = (&'a [(u64, &'a str, &'a str)], &'a [(u64, &'a str)]);

/// The administrator holds what the test extension gives it in its
/// `ext_screens` state, and the posts `posts` of its types are in: their
/// type and status (`trash` for one trashed after, `future` for 970 in 2030,
/// 971 in 2031), by ID, and a term of
/// `ext_ticket_kind` named for the posts `kinds` names, as
/// `$posts_admin_own()` makes them.
pub(crate) async fn own_posts(
    writer: &Writer,
    conn: &mut Connection,
    (posts, kinds): OwnPosts<'_>,
) -> Result<(), String> {
    let saved = setup(writer, conn, async |w, ctx| {
        for cap in crate::admin::saves::tests::types::TICKET_CAPS {
            hyscribe_write::roles::set_cap(w, "administrator", cap, Some(true)).await?;
        }
        for &(id, name, status) in posts {
            let own = crate::admin::saves::tests::types::registered();
            let kind = own.iter().find(|own| own.name == name).unwrap();
            let kind = crate::extensions::write_type(kind)?;
            let mut post = oracle_post(
                id,
                &format!("A {name}"),
                (if status == "trash" { "publish" } else { status }, name),
            );
            if status == "future" {
                post.date = format!("{}-01-01 10:00:00", id + 1060);
            }
            let prepared = wp_insert_post_data(w, ctx, post, &kind).await?;
            wp_insert_registered_post(w, ctx, prepared, &[]).await?;
            if let Some((_, name)) = kinds.iter().find(|(post, _)| *post == id) {
                let taxonomy = hyscribe_write::terms::Registered {
                    name: "ext_ticket_kind".into(),
                    hierarchical: false,
                    object_types: vec!["ext_ticket".into()],
                    default_term: false,
                    counter: None,
                };
                let taxonomy = &taxonomy;
                let args = TermArgs::default();
                let term = wp_insert_term(w, taxonomy, name.as_bytes(), &args).await?;
                let terms = [TermRef::Id(term.term_id)];
                wp_set_object_terms(w, id, &terms, taxonomy, false).await?;
            }
            if status == "trash" {
                wp_remove_registered_post(w, ctx, id, Removal::Trash, &kind).await?;
            }
        }
        Ok(())
    });
    let request = crate::admin::saves::tests::types::request();
    hyscribe_model::hooks::within(Some(request), saved).await
}

/// `post.php`'s trash, restore and delete, `edit.php`'s bulk actions and
/// Empty Trash of the types an extension registered write PHP's rows.
#[tokio::test]
async fn an_extension_s_posts_are_removed_as_php_removes_them() {
    let _turn = turn().await;
    let writer = &writer().await;
    let post_php = async |conn: &mut Connection, query: &str| {
        let answer = answered(writer, conn, (1, "post", Constants::default()), (query, "")).await?;
        assert!(matches!(answer, Answer::Redirect(_)), "{query}");
        Ok(())
    };
    let edit = async |conn: &mut Connection, query: &str| {
        let answer = answered(writer, conn, (1, "edit", Constants::default()), (query, "")).await?;
        assert!(matches!(answer, Answer::Redirect(_)), "{query}");
        Ok(())
    };
    let ticket = |status| [(970, "ext_ticket", status)];
    check(
        "admin-own-post-trash",
        async |conn| own_posts(writer, conn, (&ticket("publish"), &[])).await,
        async |conn, ()| post_php(conn, "post=970&action=trash").await,
    )
    .await;
    check(
        "admin-own-post-untrash",
        async |conn| own_posts(writer, conn, (&ticket("trash"), &[])).await,
        async |conn, ()| post_php(conn, "post=970&action=untrash").await,
    )
    .await;
    check(
        "admin-own-post-delete",
        async |conn| own_posts(writer, conn, (&ticket("trash"), &[])).await,
        async |conn, ()| post_php(conn, "post=970&action=delete").await,
    )
    .await;
    check(
        "admin-own-lease-delete",
        async |conn| {
            let leases = [(970, "ext_lease", "trash"), (971, "ext_lease", "publish")];
            own_posts(writer, conn, (&leases, &[])).await
        },
        async |conn, ()| post_php(conn, "post=970&action=delete").await,
    )
    .await;
    check(
        "admin-own-posts-bulk-trash",
        async |conn| {
            let posts = [
                (970, "ext_ticket", "publish"),
                (971, "ext_ticket", "draft"),
                (972, "ext_ticket", "publish"),
            ];
            own_posts(writer, conn, (&posts, &[])).await
        },
        async |conn, ()| {
            let query = "post_type=ext_ticket&action=trash&post[]=970&post[]=971&post[]=972";
            edit(conn, query).await
        },
    )
    .await;
    check(
        "admin-own-posts-bulk-undo",
        async |conn| {
            let posts = [(970, "ext_ticket", "trash"), (971, "ext_ticket", "trash")];
            own_posts(writer, conn, (&posts, &[])).await
        },
        async |conn, ()| {
            let query = "post_type=ext_ticket&doaction=undo&action=untrash&ids=970,971";
            edit(conn, query).await
        },
    )
    .await;
    check(
        "admin-own-posts-bulk-delete",
        async |conn| {
            let posts = [
                (970, "ext_ticket", "trash"),
                (971, "ext_ticket", "publish"),
                (972, "ext_lease", "publish"),
            ];
            own_posts(writer, conn, (&posts, &[])).await
        },
        async |conn, ()| {
            edit(
                conn,
                "post_type=ext_ticket&action=delete&post[]=970&post[]=971",
            )
            .await
        },
    )
    .await;
    check(
        "admin-own-posts-empty-trash",
        async |conn| {
            let posts = [
                (970, "ext_ticket", "trash"),
                (971, "ext_ticket", "publish"),
                (972, "ext_lease", "trash"),
            ];
            own_posts(writer, conn, (&posts, &[])).await
        },
        async |conn, ()| {
            let query = "post_type=ext_ticket&action=-1&delete_all=Empty+Trash&post_status=trash";
            edit(conn, query).await
        },
    )
    .await;
    let bug = [(970, "Bug")];
    check(
        "admin-own-posts-bulk-edit",
        async |conn| {
            let tickets = [(970, "ext_ticket", "draft"), (971, "ext_ticket", "publish")];
            own_posts(writer, conn, (&tickets, &[])).await
        },
        async |conn, ()| {
            let query = "post_type=ext_ticket&action=edit&bulk_edit=Update&post[]=970&post[]=971\
                         &post_author=-1&comment_status=closed&ping_status=&_status=pending";
            edit(conn, query).await
        },
    )
    .await;
    let labelled = async |conn: &mut Connection, query: &str| {
        Unread::label(true);
        let request = crate::admin::saves::tests::types::labelled_request();
        let asked = (1, "edit", Constants::default());
        let answer = answered_within(request, (writer, conn), asked, (query, "")).await;
        Unread::label(false);
        answer
    };
    check(
        "admin-own-posts-bulk-edit-terms",
        async |conn| {
            let tickets = [(970, "ext_ticket", "draft"), (971, "ext_ticket", "publish")];
            own_posts(writer, conn, (&tickets, &bug)).await?;
            let saved = setup(writer, conn, async |w, _| {
                let taxonomy = |name: &str| hyscribe_write::terms::Registered {
                    name: name.into(),
                    hierarchical: true,
                    object_types: vec!["ext_ticket".into()],
                    default_term: false,
                    counter: None,
                };
                let (label, held) = (taxonomy("ext_label"), taxonomy("ext_held"));
                let args = TermArgs::default();
                let red = wp_insert_term(w, &label, b"Red", &args).await?.term_id;
                let kept = wp_insert_term(w, &held, b"Kept", &args).await?.term_id;
                let blue = wp_insert_term(w, &label, b"Blue", &args).await?.term_id;
                wp_set_object_terms(w, 970, &[TermRef::Id(blue)], &label, false).await?;
                Ok((red, kept))
            });
            let request = crate::admin::saves::tests::types::labelled_request();
            hyscribe_model::hooks::within(Some(request), saved).await
        },
        async |conn, (red, kept)| {
            let query = format!(
                "post_type=ext_ticket&action=edit&bulk_edit=Update&post[]=970&post[]=971\
                 &post_author=-1&comment_status=&ping_status=&_status=-1\
                 &post_category[]=0&post_category[]=1\
                 &tax_input[ext_label][]=0&tax_input[ext_label][]={red}\
                 &tax_input[ext_held][]=0&tax_input[ext_held][]={kept}\
                 &tax_input[ext_ticket_kind]=Crash,+Bug&tax_input[post_tag]=Urgent"
            );
            assert!(matches!(labelled(conn, &query).await?, Answer::Redirect(_)));
            Ok(())
        },
    )
    .await;
    let lease = "post_type=ext_lease&action=edit&bulk_edit=Update&post[]=970&post_author=-1\
                 &comment_status=&ping_status=&_status=-1&tax_input[post_tag]=Urgent";
    for categories in ["", "&post_category[]=0&post_category[]=1"] {
        check(
            "admin-own-posts-bulk-edit-tags",
            async |conn| own_posts(writer, conn, (&[(970, "ext_lease", "publish")], &[])).await,
            async |conn, ()| {
                // PHP dies of a type error on terms of the wrong shape.
                for (terms, why) in [
                    ("ext_ticket&tax_input[ext_label]=1", "terms PHP cannot read"),
                    (
                        "ext_ticket&tax_input[ext_ticket_kind][]=Bug",
                        "terms PHP cannot read",
                    ),
                    (
                        "ext_lease&tax_input[category][]=1",
                        "terms of another type's taxonomy",
                    ),
                ] {
                    let query = format!(
                        "action=edit&bulk_edit=Update&post[]=970&post_author=-1&comment_status=\
                         &ping_status=&_status=-1&post_type={terms}"
                    );
                    let refused = labelled(conn, &query).await.unwrap_err();
                    assert_eq!(refused, format!("Unported({why:?})"), "{terms}");
                }
                let query = format!("{lease}{categories}");
                assert!(matches!(labelled(conn, &query).await?, Answer::Redirect(_)));
                Ok(())
            },
        )
        .await;
    }
    check(
        "admin-own-posts-bulk-edit-categories",
        async |conn| own_posts(writer, conn, (&[(970, "ext_doc", "publish")], &[])).await,
        async |conn, ()| {
            let query = "post_type=ext_doc&action=edit&bulk_edit=Update&post[]=970&post_author=-1\
                         &comment_status=&ping_status=&_status=-1\
                         &post_category[]=0&post_category[]=1";
            assert!(matches!(labelled(conn, query).await?, Answer::Redirect(_)));
            Ok(())
        },
    )
    .await;
    // A type without tags.
    check(
        "admin-own-posts-bulk-edit-tags",
        async |conn| own_posts(writer, conn, (&[(970, "ext_lease", "publish")], &[])).await,
        async |conn, ()| {
            let asked = (1, "edit", Constants::default());
            let refused = answered(writer, conn, asked, (lease, ""))
                .await
                .unwrap_err();
            assert_eq!(refused, r#"Unported("terms of another type's taxonomy")"#);
            assert!(matches!(labelled(conn, lease).await?, Answer::Redirect(_)));
            Ok(())
        },
    )
    .await;
    check(
        "admin-own-post-trash-term",
        async |conn| own_posts(writer, conn, (&ticket("publish"), &bug)).await,
        async |conn, ()| post_php(conn, "post=970&action=trash").await,
    )
    .await;
    check(
        "admin-own-post-untrash-term",
        async |conn| own_posts(writer, conn, (&ticket("trash"), &bug)).await,
        async |conn, ()| post_php(conn, "post=970&action=untrash").await,
    )
    .await;
    check(
        "admin-own-post-delete-term",
        async |conn| own_posts(writer, conn, (&ticket("trash"), &bug)).await,
        async |conn, ()| post_php(conn, "post=970&action=delete").await,
    )
    .await;
    check(
        "admin-own-posts-delete-term",
        async |conn| own_posts(writer, conn, (&ticket("publish"), &bug)).await,
        async |conn, ()| edit(conn, "post_type=ext_ticket&action=delete&post[]=970").await,
    )
    .await;
}

/// The scheduled posts of an extension's type: trashed, restored, deleted
/// and edited in its list, and scheduled, moved and published by Quick
/// Edit's date, as PHP writes them.
#[tokio::test]
async fn an_extension_s_scheduled_posts_are_written_as_php_s() {
    let _turn = turn().await;
    let writer = &writer().await;
    let bug = [(970, "Bug")];
    let ticket = |id, status| (id, "ext_ticket", status);
    let one = [ticket(970, "future")];
    let post_php = [
        ("admin-own-future-trash", "trash"),
        ("admin-own-future-untrash", "untrash"),
        ("admin-own-future-delete", "delete"),
    ];
    for (golden, action) in post_php {
        let setup = async |conn: &mut Connection| {
            own_posts(writer, conn, (&one, &bug)).await?;
            if action == "untrash" {
                let own = crate::admin::saves::tests::types::registered();
                let kind = own.iter().find(|own| own.name == "ext_ticket").unwrap();
                let kind = crate::extensions::write_type(kind).unwrap();
                self::setup(writer, conn, async |w, ctx| {
                    wp_remove_registered_post(w, ctx, 970, Removal::Trash, &kind).await
                })
                .await?;
            }
            Ok(())
        };
        check(golden, setup, async |conn, ()| {
            let query = format!("post=970&action={action}");
            let asked = (1, "post", Constants::default());
            let answer = answered(writer, conn, asked, (&query, "")).await?;
            assert!(matches!(answer, Answer::Redirect(_)), "{answer:?}");
            Ok(())
        })
        .await;
    }
    let edit = "post_type=ext_ticket&action=edit&bulk_edit=Update&post[]=970&post_author=-1\
                &ping_status=";
    let both = [ticket(970, "future"), ticket(971, "future")];
    let lists = [
        (
            "admin-own-future-bulk-trash",
            (&both[..], &[][..]),
            "post_type=ext_ticket&action=trash&post[]=970&post[]=971".to_string(),
        ),
        (
            "admin-own-future-bulk-edit",
            (&one, &bug),
            format!("{edit}&comment_status=closed&_status=-1"),
        ),
        (
            "admin-own-future-bulk-publish",
            (&one, &bug),
            format!("{edit}&comment_status=&_status=publish"),
        ),
    ];
    for (golden, posts, query) in lists {
        let setup = async |conn: &mut Connection| own_posts(writer, conn, posts).await;
        check(golden, setup, async |conn, ()| {
            let asked = (1, "edit", Constants::default());
            let answer = answered(writer, conn, asked, (&query, "")).await?;
            assert!(matches!(answer, Answer::Redirect(_)), "{answer:?}");
            Ok(())
        })
        .await;
    }
    let published = [ticket(970, "publish")];
    let inline = [
        (
            "admin-own-inline-schedule",
            (&published, &[][..]),
            ("publish", "aa=2030&mm=02&jj=03"),
        ),
        (
            "admin-own-inline-reschedule",
            (&one, &bug),
            ("future", "aa=2030&mm=02&jj=03"),
        ),
        (
            "admin-own-inline-due",
            (&one, &bug),
            ("future", "aa=2026&mm=01&jj=02"),
        ),
    ];
    for (golden, (posts, kinds), (status, date)) in inline {
        let setup = async |conn: &mut Connection| own_posts(writer, conn, (posts, kinds)).await;
        check(golden, setup, async |conn, ()| {
            let body = format!(
                "post_title=A+ticket+again&post_name=a-ticket-again&post_author=1\
                 &post_password=&_status={status}&screen=edit-ext_ticket&post_view=list\
                 &action=inline-save&post_type=ext_ticket&post_ID=970&edit_date=true\
                 &post_status=&comment_status=open&{date}&hh=10&mn=30&ss=00"
            );
            let asked = (1, "admin-ajax", Constants::default());
            let answer = answered(writer, conn, asked, ("", &body)).await?;
            assert_eq!(answer, Answer::Page(String::new()));
            Ok(())
        })
        .await;
    }
}

/// The extensions of a cron that registers the test extension's types.
struct Registering;

impl hyscribe_write::cron::Extensions for Registering {
    fn answers(&self, _: &str) -> bool {
        false
    }

    fn schedules(&self) -> Vec<hyscribe_write::cron::Schedule> {
        Vec::new()
    }

    fn fire<'a>(
        &'a self,
        _: &'a mut Write<'_>,
        _: &'a str,
        _: Vec<Value>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), hyscribe_write::Error>> + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn registrations<'a>(
        &'a self,
        _: &'a mut Write<'_>,
    ) -> std::pin::Pin<Box<dyn Future<Output = hyscribe_write::cron::Registrations> + 'a>> {
        let own = crate::admin::saves::tests::types::registered();
        let types = own.iter().map(|own| {
            let taken = crate::extensions::write_type(own);
            (own.name.clone(), taken)
        });
        let types = types.collect();
        let args = own.into_iter().map(|own| (own.name, own.args)).collect();
        Box::pin(async { hyscribe_write::cron::Registrations { args, types } })
    }

    fn settle(&self, _: bool) -> std::pin::Pin<Box<dyn Future<Output = ()> + '_>> {
        Box::pin(async {})
    }
}

/// The cron publishes a scheduled ticket whose time has come and deletes one
/// a long time in the trash with its terms, as PHP does.
#[tokio::test]
async fn the_cron_s_jobs_write_an_extension_s_posts_as_php() {
    use hyscribe_write::cron::{Event, Hook, Job, run};
    let _turn = turn().await;
    let writer = &writer().await;
    let jobs = [
        (
            "cron-own-publish-due",
            ("future", Job::PublishFuturePost),
            "UPDATE wp_posts SET post_date = '2026-01-01 10:00:00', \
             post_date_gmt = '2026-01-01 10:00:00' WHERE ID = 970",
        ),
        (
            "cron-own-scheduled-delete",
            ("trash", Job::ScheduledDelete),
            "UPDATE wp_postmeta SET meta_value = '1767225600' \
             WHERE post_id = 970 AND meta_key = '_wp_trash_meta_time'",
        ),
    ];
    for (golden, (status, job), moved) in jobs {
        let setup = async |conn: &mut Connection| {
            let posts = [(970, "ext_ticket", status)];
            own_posts(writer, conn, (&posts, &[(970, "Bug")])).await?;
            let moved = sqlx::query(moved).execute(&mut *conn).await;
            moved.map(drop).map_err(|err| format!("{err:?}"))
        };
        check(golden, setup, async |conn, ()| {
            self::setup(writer, conn, async |w, ctx| {
                let ctx = hyscribe_write::posts::Context {
                    user: 0,
                    ..ctx.clone()
                };
                let event = Event {
                    at: 0,
                    hook: Hook::Core(job),
                    args: Value::Array(vec![(Key::Int(0), Value::Int(970))]),
                    recurrence: None,
                };
                let exports = std::path::Path::new("/nowhere");
                run(
                    w,
                    (&ctx, exports.into()),
                    &event,
                    (Some(&Registering), None),
                )
                .await
            })
            .await
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn quick_edit_filters_posted_taxonomies_before_saving_terms() {
    use crate::admin::saves::tests::Scratch;
    use hyscribe_testkit::hooks::Recorder;

    let saves = Scratch::load().await;
    let hook = "quick_edit_show_taxonomy";
    let post = quick(
        1,
        "screen=edit-post&post_type=post&tax_input[post_tag]=News&tax_input[post_format]=aside&tax_input[unknown]=other",
    );
    for shown in [false, true] {
        let answers = [(hook, Value::Int(i64::from(shown)))];
        let recorder = Recorder::new(&answers, &[]);
        let inline = ajax_handler(b"inline-save").unwrap();
        let site = Unread::default();
        let save = saves.run((inline, &site), ("", &post));
        let answer = hyscribe_model::hooks::within(Some(recorder.clone()), save).await;
        assert_eq!(answer, Ajax::PostRow(1));
        let calls: Vec<_> = recorder
            .fired()
            .into_iter()
            .filter(|(name, ..)| name == hook)
            .collect();
        assert_eq!(calls.len(), 3);
        let mut write = saves.writer.begin().await.unwrap();
        let expected = [
            ("post_tag", Value::Bool(true)),
            ("post_format", Value::Bool(false)),
            ("unknown", Value::Null),
        ];
        for ((_, value, args), (name, default)) in calls.into_iter().zip(expected) {
            assert_eq!(value, default);
            assert_eq!(
                args,
                [Value::String(name.into()), Value::String(b"post".to_vec())]
            );
            let terms = write.object_terms(1, name).await.unwrap();
            assert_eq!(
                terms.len(),
                usize::from(shown && name != "unknown"),
                "{name}"
            );
        }
    }
}

/// Quick Edit of a post and of a page writes PHP's rows.
#[tokio::test]
async fn quick_edit_writes_as_php() {
    let _turn = turn().await;
    let writer = &writer().await;
    let quick_edit = async |conn: &mut Connection, body: &str, constants| {
        let answer = answered(writer, conn, (1, "admin-ajax", constants), ("", body)).await?;
        assert_eq!(answer, Answer::Page(String::new()));
        Ok(())
    };
    check(
        "admin-posts-inline-save",
        async |_| Ok(()),
        async |conn, ()| {
            let more = "post_title=Hello+again&post_name=hello-again&jj=28&screen=edit-post\
                        &post_type=post&post_category[]=0&post_category[]=1\
                        &tax_input[post_tag]=First+tag,+second+,+,&sticky=sticky";
            quick_edit(conn, &quick(1, more), Constants::default()).await
        },
    )
    .await;
    check(
        "admin-pages-inline-save",
        async |conn| {
            setup(writer, conn, async |w, ctx| {
                let page = oracle_post(0, "A parent page", ("publish", "page"));
                hyscribe_write::posts::wp_insert_post(
                    w,
                    ctx,
                    PostArgs {
                        content: Vec::new(),
                        ..page
                    },
                )
                .await
            })
            .await
        },
        async |conn, parent| {
            let more = format!(
                "post_title=Sample+Page&post_name=sample-page&post_type=page&screen=edit-page\
                 &post_parent={parent}&menu_order=3&page_template=default"
            );
            quick_edit(conn, &quick(2, &more), Constants::default()).await
        },
    )
    .await;
    // A title with HTML, filtered, then as an owner's .env lets user 1 post
    // it unfiltered.
    let open = Constants {
        disallow_unfiltered_html: false,
        ..Constants::default()
    };
    for (golden, constants) in [
        ("admin-posts-inline-save-html", Constants::default()),
        ("admin-posts-inline-save-html-unfiltered-html", open),
    ] {
        check(
            golden,
            async |_| Ok(()),
            async |conn, ()| {
                let more = "post_title=%3Cb%3EHi%3C%2Fb%3E+%3Cscript%3Ex()%3C%2Fscript%3E\
                            &post_name=hello-world&screen=edit-post&post_type=post";
                quick_edit(conn, &quick(1, more), constants).await
            },
        )
        .await;
    }
}

/// `wp_insert_post_data` changes what Quick Edit writes of a post, a page
/// and an extension's post, and Bulk Edit of the last, handed what PHP
/// hands it.
#[tokio::test(flavor = "multi_thread")]
async fn insert_data_callbacks_change_what_edits_write() {
    let _turn = turn().await;
    let writer = &writer().await;
    let marks = crate::admin::saves::tests::types::marks;
    let post = "post_title=%3Cb%3E%22Hi%22%3C%2Fb%3E+%3Cscript%3Ex()%3C%2Fscript%3E\
                &post_name=hello-world&screen=edit-post&post_type=post";
    let page = "post_title=A+renamed+page&post_name=sample-page&post_type=page\
                &screen=edit-page&post_parent=0&menu_order=3&page_template=default";
    for (golden, id, more) in [
        ("admin-posts-inline-save-data", 1, post),
        ("admin-pages-inline-save-data", 2, page),
    ] {
        check(
            golden,
            async |_| Ok(()),
            async |conn, ()| {
                let asked = (1, "admin-ajax", Constants::default());
                let body = quick(id, more);
                let answer = answered_within(marks(), (writer, conn), asked, ("", &body)).await?;
                assert_eq!(answer, Answer::Page(String::new()));
                Ok(())
            },
        )
        .await;
    }
    let theme = ("twentytwentyfive", "Twenty Twenty-Five");
    check(
        "admin-own-new-data",
        async |conn| {
            own_posts(writer, conn, (&[], &[])).await?;
            setup(writer, conn, async |w, ctx| {
                hyscribe_write::posts::site_editor_view(w, ctx, theme).await
            })
            .await
        },
        async |conn, _| {
            let own = crate::admin::saves::tests::types::registered();
            let kind = own.iter().find(|own| own.name == "ext_ticket").unwrap();
            let kind = crate::rest::writes::taken(kind).unwrap();
            let view = setup(writer, conn, async |w, ctx| {
                let new = hyscribe_write::posts::Edited::NewOf(&kind);
                hyscribe_write::posts::block_editor_view(w, ctx, new, Some(theme)).await
            });
            let view = hyscribe_model::hooks::within(Some(marks()), view).await;
            view.map(drop)
        },
    )
    .await;
    check(
        "admin-own-post-inline-save-data",
        async |conn| own_posts(writer, conn, (&[(970, "ext_ticket", "publish")], &[])).await,
        async |conn, ()| {
            let body = "post_title=A+%22ticket%22+again%5C&post_name=a-ticket-again&post_author=1\
                        &post_password=&_status=publish&screen=edit-ext_ticket&post_view=list\
                        &action=inline-save&post_type=ext_ticket&post_ID=970&post_status=\
                        &comment_status=open";
            let asked = (1, "admin-ajax", Constants::default());
            let answer = answered_within(marks(), (writer, conn), asked, ("", body)).await?;
            assert_eq!(answer, Answer::Page(String::new()));
            Ok(())
        },
    )
    .await;
    check(
        "admin-own-posts-bulk-edit-data",
        async |conn| {
            let tickets = [(970, "ext_ticket", "draft"), (971, "ext_ticket", "publish")];
            own_posts(writer, conn, (&tickets, &[])).await
        },
        async |conn, ()| {
            let query = "post_type=ext_ticket&action=edit&bulk_edit=Update&post[]=970&post[]=971\
                         &post_author=-1&comment_status=closed&ping_status=&_status=pending";
            let asked = (1, "edit", Constants::default());
            let answer = answered_within(marks(), (writer, conn), asked, (query, "")).await?;
            assert!(matches!(answer, Answer::Redirect(_)), "{answer:?}");
            Ok(())
        },
    )
    .await;
}

/// Quick Edit of a ticket, with terms of its taxonomy, and of a lease writes
/// PHP's rows.
#[tokio::test]
async fn quick_edit_of_an_extension_s_posts_writes_as_php() {
    let _turn = turn().await;
    let writer = &writer().await;
    let quick_edit = async |conn: &mut Connection, body: &str| {
        let answer = answered(
            writer,
            conn,
            (1, "admin-ajax", Constants::default()),
            ("", body),
        )
        .await?;
        assert_eq!(answer, Answer::Page(String::new()));
        Ok(())
    };
    check(
        "admin-own-post-inline-save",
        async |conn| {
            own_posts(
                writer,
                conn,
                (&[(970, "ext_ticket", "publish")], &[(970, "Bug")]),
            )
            .await
        },
        async |conn, ()| {
            let body = "post_title=A+ticket+again&post_name=a-ticket-again&post_author=1\
                        &post_password=&_status=publish&screen=edit-ext_ticket&post_view=list\
                        &action=inline-save&post_type=ext_ticket&post_ID=970&post_status=\
                        &comment_status=open&tax_input[ext_ticket_kind]=Bug,+Crash+,+,";
            quick_edit(conn, body).await
        },
    )
    .await;
    check(
        "admin-own-post-inline-save-list",
        async |conn| {
            own_posts(
                writer,
                conn,
                (&[(970, "ext_ticket", "publish")], &[(970, "Bug")]),
            )
            .await
        },
        async |conn, ()| {
            let body = "post_title=A+ticket+again&post_name=a-ticket-again&post_author=1\
                        &post_password=&_status=publish&screen=edit-ext_ticket&post_view=list\
                        &action=inline-save&post_type=ext_ticket&post_ID=970&post_status=\
                        &comment_status=open&tax_input[ext_ticket_kind][]=Crash\
                        &tax_input[ext_ticket_kind][]=&tax_input[ext_ticket_kind][]=Bug";
            // Another list's form is not one of this type's.
            let elsewhere = body.replace("edit-ext_ticket", "edit-nope");
            let asked = (1, "admin-ajax", Constants::default());
            let refused = answered(writer, conn, asked, ("", &elsewhere)).await;
            assert!(unported(&refused), "{refused:?}");
            quick_edit(conn, body).await
        },
    )
    .await;
    check(
        "admin-own-lease-inline-save",
        async |conn| own_posts(writer, conn, (&[(970, "ext_lease", "publish")], &[])).await,
        async |conn, ()| {
            let body = "post_title=A+lease+again&post_name=a-lease-again&post_author=1\
                        &post_password=&_status=draft&screen=edit-ext_lease&post_view=list\
                        &action=inline-save&post_type=ext_lease&post_ID=970&post_status=\
                        &post_parent=0&menu_order=2&page_template=default";
            quick_edit(conn, body).await
        },
    )
    .await;
}

/// The database the answers are compared on: `wordpress_saves` loaded with
/// the fixture, `reference/action-checks/content.sql` and `sql`.
async fn copy(sql: &str) -> hyscribe_config::Database {
    use sqlx::{Connection as _, Executor as _};
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let content = include_str!("../../../../../../reference/action-checks/content.sql");
    let content = content.split("-- cleanup").next().unwrap();
    for statement in [content, sql].into_iter().filter(|sql| !sql.is_empty()) {
        let statement = sqlx::AssertSqlSafe(statement.to_string());
        conn.execute(sqlx::raw_sql(statement)).await.unwrap();
    }
    db
}

/// `text` with the ten characters after each `_wpnonce=` of `from` those
/// of `to`'s.
fn nonces_of(text: &str, to: &str) -> String {
    let at = |text: &str| text.find("_wpnonce=").map(|at| at + 9);
    match (at(text), at(to)) {
        (Some(from), Some(ours)) => format!(
            "{}{}{}",
            text.get(..from).unwrap(),
            to.get(ours..ours + 10).unwrap(),
            nonces_of(text.get(from + 10..).unwrap(), to.get(ours + 10..).unwrap())
        ),
        _ => text.to_string(),
    }
}

/// `text` with its nonces masked: PHP's `%nonce:<action>%` and any ten
/// hexadecimal digits standing alone.
pub(in crate::admin) fn unnonced(text: &str) -> String {
    let mut placed = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("%nonce:") {
        placed.push_str(rest.get(..at).unwrap());
        placed.push_str("%nonce%");
        let tail = rest.get(at + 1..).unwrap();
        rest = tail.get(tail.find('%').unwrap() + 1..).unwrap();
    }
    placed.push_str(rest);
    let mut out = String::new();
    let mut word = String::new();
    for c in placed.chars().chain(['\0']) {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        // In an address encoded into another, a `%3D` stands before it.
        let (equals, value) = match word.strip_prefix("3D") {
            Some(value) if out.ends_with('%') => ("3D", value),
            _ => ("", word.as_str()),
        };
        let nonce = value.len() == 10 && value.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        out.push_str(equals);
        out.push_str(if nonce { "%nonce%" } else { value });
        word.clear();
        out.push(c);
    }
    out.pop();
    out
}

/// `page` with its last modified dates, which are the time of the action.
fn undated(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some(at) = rest.find("Last Modified<br />") {
        let (head, tail) = rest.split_at(at + 19);
        out.push_str(head);
        rest = tail.get(tail.find("</td>").unwrap()..).unwrap();
    }
    out.push_str(rest);
    out
}

/// The posts lists' actions of `reference/admin-saves/golden.sh`, sent to
/// hs-admin on a copy of the fixture its writer writes, answer as PHP's,
/// and so do the screens their redirects lead to.
#[tokio::test(flavor = "multi_thread")]
async fn the_lists_actions_answer_as_php() {
    use crate::admin::tests::{location, logged_in, masked_nonces, page_of, send, session_nonce};
    let _saves = crate::admin::tests::SAVES.lock().await;
    use crate::admin::saves::tests::{AFTER, ANSWERS, CASES, case_row, hs};
    let dir = tempfile::tempdir().unwrap();
    let mut compared = 0;
    for line in CASES.lines().filter(|line| line.starts_with("posts-")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [case, method, target, body, action, field, ..] = fields[..] else {
            panic!("{line}");
        };
        let config = copy(fields.get(7).copied().unwrap_or_default()).await;
        let (site, cookies) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
        let writer = Writer::open(&config, Mode::Primary).await.unwrap();
        let site = Arc::new(Arc::try_unwrap(site).ok().unwrap().with_writer(writer));
        let nonce = session_nonce(&site, &cookies, action).await;
        let uri = format!("/hs-admin/{}", hs(target));
        let response = if method == "POST" {
            let form = format!("{body}&{field}={nonce}");
            let form = ("application/x-www-form-urlencoded", form.as_str());
            send(&site, "POST", &uri, &cookies, Some(form)).await
        } else {
            send(
                &site,
                "GET",
                &format!("{uri}&{field}={nonce}"),
                &cookies,
                None,
            )
            .await
        };
        let [_, status, php_location, php_body] = case_row(ANSWERS, case).unwrap()[..] else {
            panic!("{case}");
        };
        assert_eq!(response.status().as_str(), status, "{case}");
        let ours = response
            .headers()
            .get(axum::http::header::LOCATION)
            .map(|_| location(&response).to_string());
        let php_location = hs(&nonces_of(php_location, &format!("_wpnonce={nonce}")));
        assert_eq!(ours.as_deref().unwrap_or_default(), php_location, "{case}");
        let php = String::from_utf8(hyscribe_testkit::unhex(php_body)).unwrap();
        let page = page_of(response).await;
        // Quick Edit's row has the session's nonces, under hs-admin's names.
        let (page, php) = if php.contains("<tr") {
            (
                unnonced(&page),
                unnonced(&hyscribe_testkit::hs_admin_page(&php)),
            )
        } else {
            (page, php)
        };
        assert_eq!(page, php, "{case}");
        compared += 1;
        let Some(to) = ours else {
            continue;
        };
        let to = to.trim_start_matches(SITE);
        let [_, status, php_body] = case_row(AFTER, case).unwrap()[..] else {
            panic!("{case}");
        };
        // `send` serves `site` as it was loaded; a served site reads it
        // afresh for each request, as `current` does.
        let now = Arc::new(site.reloaded().await.unwrap());
        let response = send(&now, "GET", to, &cookies, None).await;
        assert_eq!(response.status().as_str(), status, "{case} {to}");
        if status == "200" {
            let php = String::from_utf8(hyscribe_testkit::unhex(php_body)).unwrap();
            let php = hyscribe_testkit::hs_admin_page(&php);
            let php = undated(&unnonced(&hyscribe_testkit::hyscribe_version(
                &php,
                "%version%",
            )));
            let page = undated(&unnonced(&masked_nonces(&page_of(response).await)));
            assert_eq!(page, php, "{case} {to}");
        }
    }
    assert_eq!(compared, 23);
}

/// What `screen`'s handler answers `user`'s `query` and `body` after `sql`,
/// and the values `read` selects after it, all rolled back.
async fn tried(
    user: u64,
    sql: &[String],
    sent: (&str, &str, &str),
    read: &str,
) -> (Result<Answer, String>, Vec<String>) {
    tried_with(Constants::default(), user, sql, sent, read).await
}

/// The same on a site with `constants`.
async fn tried_with(
    constants: Constants,
    user: u64,
    sql: &[String],
    (screen, query, body): (&str, &str, &str),
    read: &str,
) -> (Result<Answer, String>, Vec<String>) {
    use sqlx::{Acquire as _, Executor as _};
    let fixture = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&fixture.host)
        .port(fixture.port)
        .database(&fixture.name)
        .username(&fixture.user)
        .password(fixture.password.expose());
    let _alone = hyscribe_testkit::writes::turn().await;
    let mut conn = <Connection as sqlx::Connection>::connect_with(&options)
        .await
        .unwrap();
    let mut outer = conn.begin().await.unwrap();
    for statement in sql {
        let statement = sqlx::raw_sql(sqlx::AssertSqlSafe(statement.clone()));
        outer.execute(statement).await.unwrap();
    }
    let conn = outer.acquire().await.unwrap();
    let answer = answered(
        &writer().await,
        conn,
        (user, screen, constants),
        (query, body),
    )
    .await;
    let read = sqlx::query_scalar(sqlx::AssertSqlSafe(read.to_string()));
    (answer, read.fetch_all(&mut *conn).await.unwrap())
}

/// The user `id` with the serialized capabilities `caps`.
fn user(id: u64, caps: &str) -> [String; 2] {
    [
        format!(
            "INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, \
             user_url, user_registered, user_activation_key, user_status, display_name) VALUES \
             ({id}, 'user{id}', '', 'user{id}', 'user{id}@example.test', '', \
             '2026-11-01 00:00:00', '', 0, 'user{id}')"
        ),
        format!(
            "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) \
             VALUES ({id}, 'wp_capabilities', '{caps}')"
        ),
    ]
}

const AUTHOR: &str = "a:1:{s:6:\"author\";b:1;}";

/// The post `id` of `author`, `status` and `post_type`, titled `title`
/// with `content`, under `parent`.
fn post_row(
    id: u64,
    (author, status, post_type): (u64, &str, &str),
    (title, content): (&str, &str),
    parent: u64,
) -> String {
    format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
         post_title, post_excerpt, post_status, comment_status, ping_status, post_password, \
         post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
         post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES \
         ({id}, {author}, '2026-11-02 00:00:00', '2026-11-02 00:00:00', '{content}', '{title}', \
         '', '{status}', 'open', 'open', '', 'post-{id}', '', '', '2026-11-02 00:00:00', \
         '2026-11-02 00:00:00', '', {parent}, 'http://127.0.0.1:8081/?p={id}', 0, '{post_type}', \
         '', 0)"
    )
}

/// `post`'s meta `key` set to `value`.
fn meta(post: u64, key: &str, value: &str) -> String {
    format!(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES ({post}, '{key}', '{value}')"
    )
}

fn died(message: &'static str) -> Result<Answer, String> {
    Ok(Answer::Died(message))
}

fn unported(answer: &Result<Answer, String>) -> bool {
    matches!(answer, Err(err) if err.starts_with("Unported"))
}

fn redirect(to: &str) -> Result<Answer, String> {
    Ok(Answer::Redirect(format!("{SITE}{to}")))
}

/// What `post.php` cannot go on with dies or is not ported, as in PHP.
#[tokio::test]
async fn post_php_stops_as_php_stops() {
    let _turn = turn().await;
    let trashed = ["UPDATE wp_posts SET post_status = 'trash' WHERE ID = 1".to_string()];
    let (answer, _) = tried(
        1,
        &trashed,
        ("post", "post=1&action=trash", ""),
        "SELECT post_status FROM wp_posts WHERE ID = 2",
    )
    .await;
    assert_eq!(answer, died("Error in moving the item to Trash."));
    let (answer, _) = tried(
        1,
        &[],
        ("post", "post=1&action=untrash", ""),
        "SELECT post_status FROM wp_posts WHERE ID = 2",
    )
    .await;
    assert_eq!(answer, died("Error in restoring the item from Trash."));
    let attachment = [post_row(
        950,
        (1, "inherit", "attachment"),
        ("A file", ""),
        0,
    )];
    let (answer, _) = tried(
        1,
        &attachment,
        ("post", "post=950&action=delete", ""),
        "SELECT post_status FROM wp_posts WHERE ID = 2",
    )
    .await;
    // An attachment goes with its files, which the test site deletes none of.
    assert_eq!(answer, redirect("/hs-admin/upload?deleted=1"));
    let (answer, _) = tried(
        1,
        &[],
        ("post", "post=999&action=delete", ""),
        "SELECT post_status FROM wp_posts WHERE ID = 2",
    )
    .await;
    assert!(unported(&answer));
    // From the editor the list is the post type's; from a list, back to it.
    let read = "SELECT post_status FROM wp_posts WHERE ID = 2";
    for (referer, to) in [
        (
            "%2Fhs-admin%2Fpost-new",
            "/hs-admin/edit?post_type=post&trashed=1&ids=1",
        ),
        (
            "%2Fhs-admin%2Fpost%3Fpost%3D1",
            "/hs-admin/edit?post_type=post&trashed=1&ids=1",
        ),
        (
            "%2Fhs-admin%2Fedit%3Fids%3D9",
            "/hs-admin/edit?trashed=1&ids=1",
        ),
    ] {
        let query = format!("post=1&action=trash&_wp_http_referer={referer}");
        let (answer, _) = tried(1, &[], ("post", &query, ""), read).await;
        let to = if to.contains("post_type") {
            format!("{SITE}{to}")
        } else {
            to.into()
        };
        assert_eq!(answer, Ok(Answer::Redirect(to)), "{referer}");
    }
}

/// The old post formats' texts are saved as sent by who may post unfiltered
/// HTML, and filtered for anyone else.
#[tokio::test]
async fn a_post_format_s_text_is_filtered_as_the_content() {
    let _turn = turn().await;
    let body = "action=editpost&post_ID=1&_wpnonce=nonce-update-post_1\
                &_format_quote=%3Cb onclick=x%3Ea%3C/b%3E";
    let read = "SELECT meta_value FROM wp_postmeta WHERE meta_key = '_format_quote'";
    let open = Constants {
        disallow_unfiltered_html: false,
        ..Constants::default()
    };
    for (constants, kept) in [
        (open, "<b onclick=x>a</b>"),
        (Constants::default(), "<b>a</b>"),
    ] {
        let (answer, quotes) = tried_with(constants, 1, &[], ("post", "", body), read).await;
        assert!(matches!(answer, Ok(Answer::Redirect(_))), "{answer:?}");
        assert_eq!(quotes, [kept]);
    }
    // `wp_kses_post()` of an array is PHP's fatal error; unfiltered, it is kept.
    let body = body.replace("_format_quote=", "_format_quote[]=");
    let sent = ("post", "", body.as_str());
    let (answer, quotes) = tried_with(open, 1, &[], sent, read).await;
    assert!(matches!(answer, Ok(Answer::Redirect(_))), "{answer:?}");
    assert_eq!(quotes, ["a:1:{i:0;s:18:\"<b onclick=x>a</b>\";}"]);
    let (answer, quotes) = tried(1, &[], sent, read).await;
    assert!(unported(&answer), "{answer:?}");
    assert!(quotes.is_empty());
}

/// An attachment's save with an extension's terms, and a text for the terms
/// of a hierarchical taxonomy, are refused.
#[tokio::test]
async fn terms_the_form_cannot_send_are_refused() {
    let _turn = turn().await;
    let sql = [
        post_row(950, (1, "inherit", "attachment"), ("A file", ""), 0),
        post_row(951, (1, "publish", "post"), ("A post", ""), 0),
    ];
    let read = "SELECT post_title FROM wp_posts WHERE ID IN (950, 951)";
    Unread::label(true);
    for (id, terms, why) in [
        (
            950,
            "[]=1",
            "a field the attachment edit screen does not send",
        ),
        (951, "=1", "a text for the terms of a taxonomy"),
    ] {
        let body = format!(
            "action=editpost&post_ID={id}&_wpnonce=nonce-update-post_{id}\
             &post_title=Changed&tax_input[ext_label]{terms}"
        );
        let (answer, titles) = tried(1, &sql, ("post", "", &body), read).await;
        assert_eq!(answer, Err(format!("Unported({why:?})")));
        assert_eq!(titles, ["A file", "A post"]);
    }
    Unread::label(false);
}

/// Bulk Edit passes over the terms of a taxonomy no one registered, and the
/// tags of a user who may not edit posts.
#[tokio::test]
async fn bulk_edit_leaves_terms_it_may_not_save() {
    let _turn = turn().await;
    let tags = "SELECT name FROM wp_terms WHERE name IN ('Mine', 'Theirs')";
    let bulk = "action=edit&bulk_edit=Update&post_author=-1&comment_status=&ping_status=\
                &_status=-1";
    let query = format!("{bulk}&post[]=1&tax_input[ext_nothing]=x&tags_input=Mine");
    let (answer, kept) = tried(1, &[], ("edit", &query, ""), tags).await;
    assert!(matches!(answer, Ok(Answer::Redirect(_))), "{answer:?}");
    assert_eq!(kept, ["Mine"]);
    let caps = "a:3:{s:10:\"edit_pages\";b:1;s:17:\"edit_others_pages\";b:1;\
                s:20:\"edit_published_pages\";b:1;}";
    let read = "SELECT CONCAT(comment_status, ' ', (SELECT COUNT(*) FROM wp_terms WHERE name = \
                'Theirs')) FROM wp_posts WHERE ID = 2";
    let query = format!("{bulk}&post_type=page&post[]=2&tags_input=Theirs")
        .replace("comment_status=", "comment_status=open");
    let (answer, kept) = tried(903, &user(903, caps), ("edit", &query, ""), read).await;
    assert!(matches!(answer, Ok(Answer::Redirect(_))), "{answer:?}");
    assert_eq!(kept, ["open 0"]);
}

/// `edit.php`'s requests that write nothing, or stop part way.
#[tokio::test]
async fn bulk_actions_stop_as_php_stops() {
    let _turn = turn().await;
    let none = "SELECT post_status FROM wp_posts WHERE ID = 1";
    let edit = async |sql: &[String], query: &str| tried(1, sql, ("edit", query, ""), none).await;
    for query in [
        "post_type=attachment&action=trash&post[]=1",
        "action=trash&media[]=1",
        "action=trash&ids[]=1",
        "action=trash&post=1",
        "action=edit&bulk_edit=1&post[]=1&_thumbnail_id=7",
        "action=edit&bulk_edit=1&post[]=1&post_title[]=x",
    ] {
        let (answer, _) = edit(&[], query).await;
        assert!(unported(&answer), "{query}");
    }
    let (answer, _) = edit(&[], "action=trash&p=5").await;
    assert_eq!(answer, redirect("/hs-admin/edit-comments?p=5"));
    let from_editor = "_wp_http_referer=%2Fhs-admin%2Fpost%3Fpost%3D1";
    let (answer, _) = edit(&[], &format!("action=trash&{from_editor}")).await;
    assert_eq!(answer, redirect("/hs-admin/post-new"));
    let (answer, _) = edit(
        &[],
        &format!("post_type=page&action=trash&post=&{from_editor}"),
    )
    .await;
    assert_eq!(answer, redirect("/hs-admin/post-new?post_type=page"));
    let (answer, _) = edit(&[], "delete_all=1&post_status=g_o-ne!").await;
    assert_eq!(
        answer,
        Ok(Answer::Redirect(
            "/hs-admin/edit?delete_all=1&post_status=g_o-ne%21&paged=1".into()
        ))
    );
    // Empty Trash's status is stripped to the characters a status has.
    let draft = [post_row(950, (1, "auto-draft", "post"), ("Draft", ""), 0)];
    let read = "SELECT post_status FROM wp_posts WHERE ID = 950";
    let query = "delete_all=1&post_status=auto-draft%21";
    let (_, statuses) = tried(1, &draft, ("edit", query, ""), read).await;
    assert_eq!(statuses, ["trash"]);
    let (answer, kept) = edit(&[], "action=edit&post[]=1").await;
    assert_eq!(
        answer,
        Ok(Answer::Redirect("/hs-admin/edit?paged=1".into()))
    );
    assert_eq!(kept, ["publish"]);
    for (query, message) in [
        (
            "action=trash&post[]=999",
            "Sorry, you are not allowed to move this item to the Trash.",
        ),
        (
            "action=untrash&post[]=999",
            "Sorry, you are not allowed to restore this item from the Trash.",
        ),
        (
            "action=delete&ids=1,x",
            "Sorry, you are not allowed to delete this item.",
        ),
        (
            "action=trash&post[]=1&post[]=1",
            "Error in moving the item to Trash.",
        ),
        (
            "action=untrash&post[]=1",
            "Error in restoring the item from Trash.",
        ),
    ] {
        let (answer, kept) = edit(&[], query).await;
        assert_eq!(answer, died(message), "{query}");
        assert_eq!(kept, ["publish"], "{query}");
    }
    // A revision is never deleted from the list.
    let revision = [post_row(
        951,
        (1, "inherit", "revision"),
        ("A revision", ""),
        1,
    )];
    let (answer, _) = edit(&revision, "action=delete&post[]=951").await;
    assert_eq!(
        answer,
        died("Sorry, you are not allowed to delete this item.")
    );
}

/// A post is locked by another user who exists and holds a fresh lock,
/// read from `_edit_last` when the lock does not name the user.
#[tokio::test]
async fn bulk_trash_skips_locked_posts() {
    let _turn = turn().await;
    let now = crate::now();
    let [author, caps] = user(900, AUTHOR);
    let sql = [
        author,
        caps,
        post_row(950, (1, "publish", "post"), ("Locked", "Text."), 0),
        meta(1, "_edit_lock", &now.to_string()),
        meta(1, "_edit_last", "900"),
        meta(2, "_edit_lock", &format!("{}:900", now - 150)),
        meta(3, "_edit_lock", &format!("{now}:1")),
        meta(950, "_edit_lock", &format!("{now}:12345")),
    ];
    let query = "action=trash&post[]=1&post[]=2&post[]=3&post[]=950";
    let read = "SELECT post_status FROM wp_posts WHERE ID IN (1, 2, 3, 950) ORDER BY ID";
    let (answer, statuses) = tried(1, &sql, ("edit", query, ""), read).await;
    let to = "/hs-admin/edit?paged=1&trashed=3&ids=1%2C2%2C3%2C950&locked=1";
    assert_eq!(answer, Ok(Answer::Redirect(to.into())));
    assert_eq!(statuses, ["publish", "trash", "trash", "trash"]);
}

/// Quick Edit of what the golden cases leave out: refused fields, another
/// list, a private post, a draft's slug, another user's limits.
#[tokio::test]
async fn quick_edit_edges() {
    let _turn = turn().await;
    let status = "SELECT CONCAT(post_status, ' ', post_name, ' ', post_password) FROM wp_posts \
                  WHERE ID IN (1, 3, 950) ORDER BY ID";
    let quick_edit = async |user: u64, sql: &[String], body: &str| {
        tried(user, sql, ("admin-ajax", "", body), status).await
    };
    let post = |more: &str| quick(1, &format!("screen=edit-post&post_type=post&{more}"));
    for more in [
        "screen=edit-attachment",
        "post_ID=999",
        "tax_input[category]=1",
        "tax_input[post_tag][]=a",
        "post_title[]=x",
        "aa=x",
        "aa[]=1",
        "_status[]=publish",
    ] {
        let (answer, _) = quick_edit(1, &[], &post(more)).await;
        assert!(unported(&answer), "{more}");
    }
    let (answer, kept) = quick_edit(1, &[], &post("mm=13")).await;
    assert_eq!(answer, Ok(Answer::Page("Invalid date.".into())));
    assert_eq!(kept[0], "publish hello-world ");
    let private = "keep_private=private&sticky=sticky&post_password=x&_status=inherit";
    let (answer, statuses) = quick_edit(1, &[], &post(private)).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    assert_eq!(statuses[0], "private hello-world ");
    // `inherit` is dropped by `edit_post()`, as PHP drops it: the post keeps
    // its status.
    let (answer, statuses) =
        quick_edit(1, &[], &post("_status=inherit&tax_input[category][]=1")).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    assert_eq!(statuses[0], "publish hello-world ");
    // A draft's slug is made unique as a published one's.
    let draft = quick(
        3,
        "screen=edit-page&post_type=page&post_name=sample-page&_status=draft",
    );
    let (_, statuses) = quick_edit(1, &[], &draft).await;
    assert_eq!(statuses[1], "draft sample-page-2 ");
    // Revisions from before 3.6, and a post format taken off.
    let revision = [
        post_row(951, (1, "inherit", "revision"), ("A revision", ""), 1),
        "UPDATE wp_posts SET post_name = '1-autosave-v1' WHERE ID = 951".into(),
    ];
    let (answer, _) = quick_edit(1, &revision, &post("")).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    let body = quick(951, "screen=edit-post&post_type=post");
    let (answer, _) = quick_edit(1, &revision, &body).await;
    assert!(unported(&answer));
    let old = "UPDATE wp_posts SET post_name = '1-revision-v0' WHERE ID = 951".to_string();
    let (answer, _) = quick_edit(1, &[revision[0].clone(), old], &post("")).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    let formatted = [
        "INSERT INTO wp_terms (term_id, name, slug) VALUES (960, 'Aside', 'post-format-aside')"
            .to_string(),
        "INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description) \
         VALUES (960, 960, 'post_format', '')"
            .into(),
        "INSERT INTO wp_term_relationships (object_id, term_taxonomy_id) VALUES (1, 960)".into(),
    ];
    let (answer, _) = quick_edit(1, &formatted, &post("")).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    // A post left with no title, content or excerpt keeps its title.
    let blank = [post_row(950, (1, "publish", "post"), ("Titled", ""), 0)];
    let body = quick(950, "screen=edit-post&post_type=post&post_title=");
    let (answer, _) = quick_edit(1, &blank, &body).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    // An author may not give a post to another user.
    let [author, caps] = user(900, AUTHOR);
    let (answer, _) = quick_edit(900, &[author.clone(), caps.clone()], &post("")).await;
    assert_eq!(
        answer,
        Ok(Answer::Page(
            "Sorry, you are not allowed to edit posts as this user.".into()
        ))
    );
    let page = quick(2, "screen=edit-page&post_type=page");
    let (answer, _) = quick_edit(900, &[author, caps], &page).await;
    assert_eq!(
        answer,
        Ok(Answer::Page(
            "Sorry, you are not allowed to edit pages as this user.".into()
        ))
    );
    // Who edits others' posts, but publishes none and assigns no terms.
    let [editor, caps] = user(903, "a:1:{s:17:\"edit_others_posts\";b:1;}");
    let draft = post_row(950, (1, "draft", "post"), ("Draft", "Text."), 0);
    let sql = [editor, caps, draft];
    let more = "screen=edit-post&post_type=post&_status=publish&post_password=x\
                &post_category[]=0&tax_input[post_tag]=Unassigned&sticky=sticky";
    let (answer, statuses) = quick_edit(903, &sql, &quick(950, more)).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    assert_eq!(statuses[2], "pending  ");
    let sticky = "SELECT option_value FROM wp_options WHERE option_name = 'sticky_posts'";
    let body = quick(950, more);
    let (_, stickies) = tried(903, &sql, ("admin-ajax", "", &body), sticky).await;
    assert_eq!(stickies, ["a:0:{}"]);
    let more = "screen=edit-post&post_type=post&keep_private=private";
    let (_, statuses) = quick_edit(903, &sql, &quick(950, more)).await;
    assert_eq!(statuses[2], "draft post-950 ");
    // The date's parts as PHP reads them: an hour past 23, a day past 31.
    let dated = "SELECT CAST(post_date AS CHAR) FROM wp_posts WHERE ID = 1";
    let (_, dates) = tried(1, &[], ("admin-ajax", "", &post("hh=25&jj=40")), dated).await;
    assert_eq!(dates, ["2026-10-31 01:08:15"]);
    let undated = quick(1, "screen=edit-post&post_type=post").replace("&aa=2026", "");
    let (_, dates) = tried(1, &[], ("admin-ajax", "", &undated), dated).await;
    let year = format_unix("Y", crate::now(), Zone::Utc);
    assert_eq!(dates, [format!("{year}-10-27 08:08:15")]);
    // A month of 0 is this month's; the last hour, minute and second stay.
    let (_, dates) = tried(
        1,
        &[],
        ("admin-ajax", "", &post("mm=0&hh=23&mn=59&ss=59")),
        dated,
    )
    .await;
    let month = format_unix("m", crate::now(), Zone::Utc);
    assert_eq!(dates, [format!("2026-{month}-27 23:59:59")]);
}

/// Bulk Edit keeps a post's tags by name, as `bulk_edit_posts()` reads
/// them, so none is added named by its ID (found by the switch-back suite).
#[tokio::test]
async fn bulk_edit_keeps_tags() {
    let _turn = turn().await;
    let tagged = [
        "INSERT INTO wp_terms (term_id, name, slug) VALUES (962, 'Kept', 'kept')".to_string(),
        "INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, count) \
         VALUES (962, 962, 'post_tag', '', 1)"
            .into(),
        "INSERT INTO wp_term_relationships (object_id, term_taxonomy_id) VALUES (1, 962)".into(),
    ];
    let names = "SELECT t.name FROM wp_terms AS t \
                 INNER JOIN wp_term_taxonomy AS tt ON tt.term_id = t.term_id \
                 INNER JOIN wp_term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id \
                 WHERE tr.object_id = 1 AND tt.taxonomy = 'post_tag' ORDER BY t.name";
    let query = "action=edit&bulk_edit=Update&post_type=post&post[]=1&tax_input[post_tag]=Added";
    let (_, tags) = tried(1, &tagged, ("edit", query, ""), names).await;
    assert_eq!(tags, ["Added", "Kept"]);
}

/// Bulk Edit of what the golden cases leave out.
#[tokio::test]
async fn bulk_edit_edges() {
    let _turn = turn().await;
    let base = "action=edit&bulk_edit=Update&post_type=post&post_author=-1\
                &comment_status=&ping_status=&sticky=-1&post_format=-1";
    let read = "SELECT CONCAT(ID, ' ', post_status, ' ', post_parent, ' ', comment_status) \
                FROM wp_posts WHERE ID IN (1, 2, 3, 950) ORDER BY ID";
    let bulk_edit = async |user: u64, sql: &[String], more: &str| {
        tried(user, sql, ("edit", &format!("{base}&{more}"), ""), read).await
    };
    let counts = |answer: &Result<Answer, String>, (updated, skipped): (usize, usize)| {
        let counted = format!("&updated={updated}&skipped={skipped}&locked=0");
        matches!(answer, Ok(Answer::Redirect(to)) if to.ends_with(&counted))
    };
    for more in [
        "post[]=1&tax_input[category]=1",
        "post[]=1&tax_input[nav_menu][]=x",
        "post[]=1&aa=x&edit_date=1",
    ] {
        let (answer, _) = bulk_edit(1, &[], more).await;
        assert!(unported(&answer), "{more}");
    }
    let (answer, rows) = bulk_edit(
        1,
        &[],
        "post[]=1&post_category=5&tax_input[post_format]=x&tax_input[post_tag]=",
    )
    .await;
    assert!(counts(&answer, (1, 0)));
    assert_eq!(rows[0], "1 publish 0 open");
    let (_, rows) = bulk_edit(1, &[], "post[]=1&post[]=999&_status=inherit").await;
    assert_eq!(rows[0], "1 publish 0 open");
    let (answer, _) = bulk_edit(1, &[], "post[]=999&_status=draft").await;
    assert!(counts(&answer, (0, 1)));
    // A category added through `tax_input`, and one kept as indeterminate.
    let category = [
        "INSERT INTO wp_terms (term_id, name, slug) VALUES (961, 'Second', 'second')".to_string(),
        "INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description) \
         VALUES (961, 961, 'category', '')"
            .into(),
    ];
    let categories = "SELECT CAST(term_taxonomy_id AS CHAR) FROM wp_term_relationships WHERE object_id = 1 ORDER BY term_taxonomy_id";
    for more in [
        "post[]=1&tax_input[category][]=961",
        "post[]=1&post_category[]=0&post_category[]=961&indeterminate_post_category[]=1",
    ] {
        let query = format!("{base}&{more}");
        let (_, terms) = tried(1, &category, ("edit", &query, ""), categories).await;
        assert_eq!(terms, ["1", "961"], "{more}");
    }
    // A post another user is editing is counted as locked.
    let [editing, caps] = user(900, AUTHOR);
    let lock = meta(1, "_edit_lock", &format!("{}:900", crate::now()));
    let (answer, _) = bulk_edit(1, &[editing, caps, lock], "post[]=1").await;
    assert!(
        matches!(answer, Ok(Answer::Redirect(to)) if to.ends_with("&updated=0&skipped=0&locked=1"))
    );
    // A date part that differs from its hidden copy edits the date.
    let dated = "SELECT CAST(post_date AS CHAR) FROM wp_posts WHERE ID = 1";
    let query = format!("{base}&post[]=1&hidden_jj=27&jj=28&aa=2026&mm=10&hh=08&mn=08&ss=15");
    let (_, dates) = tried(1, &[], ("edit", &query, ""), dated).await;
    assert_eq!(dates, ["2026-10-28 08:08:15"]);
    // Pages are not put under themselves or their children.
    let pages = "action=edit&bulk_edit=Update&post_type=page&post_parent=2&post[]=2&post[]=3";
    let (answer, rows) = tried(1, &[], ("edit", pages, ""), read).await;
    let skipped =
        "/hs-admin/edit?post_type=page&post_parent=2&paged=1&updated=1&skipped=1&locked=0";
    assert_eq!(answer, Ok(Answer::Redirect(skipped.into())));
    assert_eq!(rows[2], "3 draft 2 closed");
    // Parents in a loop end the walk up.
    let looped = [
        post_row(950, (1, "publish", "page"), ("A", ""), 951),
        post_row(951, (1, "publish", "page"), ("B", ""), 950),
    ];
    let pages = "action=edit&bulk_edit=Update&post_type=page&post_parent=950&post[]=951";
    let (answer, _) = tried(1, &looped, ("edit", pages, ""), read).await;
    let skipped =
        "/hs-admin/edit?post_type=page&post_parent=950&paged=1&updated=0&skipped=1&locked=0";
    assert_eq!(answer, Ok(Answer::Redirect(skipped.into())));
    // Only pages are walked up: a post's own parent is not.
    let under = [post_row(950, (1, "publish", "post"), ("Post", "Text."), 2)];
    let pages = "action=edit&bulk_edit=Update&post_type=page&post_parent=950&post[]=2";
    let (answer, _) = tried(1, &under, ("edit", pages, ""), read).await;
    let updated =
        "/hs-admin/edit?post_type=page&post_parent=950&paged=1&updated=1&skipped=0&locked=0";
    assert_eq!(answer, Ok(Answer::Redirect(updated.into())));
    let pages = "action=edit&bulk_edit=Update&post_type=page&post_parent=1&post[]=3";
    let (_, rows) = tried(1, &[], ("edit", pages, ""), read).await;
    assert_eq!(rows[2], "3 draft 1 closed");
    // An author's own post given to another user is skipped; a draft
    // published gets the time of the action.
    let [author, caps] = user(900, AUTHOR);
    let own = post_row(950, (900, "draft", "post"), ("Own", "Text."), 0);
    let sql = [author, caps, own];
    let (answer, _) = bulk_edit(900, &sql, "post[]=950&post_author=1&_status=publish").await;
    assert!(counts(&answer, (0, 1)));
    let dated = "SELECT CAST(post_date AS CHAR) FROM wp_posts WHERE ID = 950";
    let query = format!("{base}&post[]=950&_status=publish");
    let (_, dates) = tried(1, &sql, ("edit", &query, ""), dated).await;
    assert_ne!(dates, ["2026-11-02 00:00:00"]);
    // A post with nothing in it is not saved by `wp_update_post()`.
    let empty = [post_row(950, (1, "publish", "post"), ("", ""), 0)];
    let (answer, _) = bulk_edit(1, &empty, "post[]=950").await;
    assert!(unported(&answer));
    let revision = [post_row(
        951,
        (1, "inherit", "revision"),
        ("A revision", ""),
        1,
    )];
    let (answer, _) = bulk_edit(1, &revision, "post[]=951").await;
    assert!(unported(&answer));
    // Sticky posts: unstuck, and left as they are for an author; an
    // auto-draft becomes a draft.
    let stuck =
        "UPDATE wp_options SET option_value = 'a:1:{i:0;i:1;}' WHERE option_name = 'sticky_posts'";
    let sticky = "SELECT option_value FROM wp_options WHERE option_name = 'sticky_posts'";
    let query = format!("{base}&post[]=1&sticky=unsticky");
    let (_, stickies) = tried(1, &[stuck.into()], ("edit", &query, ""), sticky).await;
    assert_eq!(stickies, ["a:0:{}"]);
    let query = format!("{base}&post[]=1");
    let (_, stickies) = tried(1, &[stuck.into()], ("edit", &query, ""), sticky).await;
    assert_eq!(stickies, ["a:1:{i:0;i:1;}"]);
    let mut sql = sql.to_vec();
    sql.push(stuck.into());
    sql[2] = post_row(950, (900, "auto-draft", "post"), ("Own", "Text."), 0);
    let query = format!("{base}&post[]=950&sticky=unsticky");
    let (_, stickies) = tried(900, &sql, ("edit", &query, ""), sticky).await;
    assert_eq!(stickies, ["a:1:{i:0;i:1;}"]);
    let (_, rows) = tried(900, &sql, ("edit", &query, ""), read).await;
    assert_eq!(rows[3], "950 draft 0 open");
}

/// Quick Edit and Bulk Edit give the Trash as a status only to who may
/// delete the post, and no internal status to anyone, a deliberate
/// difference (docs/COMPATIBILITY.md); an administrator trashes as
/// WordPress does.
#[tokio::test]
async fn list_statuses_need_their_capabilities() {
    let _turn = turn().await;
    let read = "SELECT CONCAT(ID, ' ', post_status) FROM wp_posts WHERE ID = 950";
    let [editor, caps] = user(903, "a:1:{s:17:\"edit_others_posts\";b:1;}");
    let draft = post_row(950, (1, "draft", "post"), ("Draft", "Text."), 0);
    let sql = [editor, caps, draft.clone()];
    let quick_edit = async |user: u64, sql: &[String], status: &str| {
        let body = quick(
            950,
            &format!("screen=edit-post&post_type=post&_status={status}"),
        );
        tried(user, sql, ("admin-ajax", "", &body), read).await
    };
    let trash = "Sorry, you are not allowed to move this item to the Trash.";
    let (answer, rows) = quick_edit(903, &sql, "trash").await;
    assert_eq!(answer, Ok(Answer::Page(trash.into())));
    assert_eq!(rows, ["950 draft"]);
    for status in ["request-pending", "request-failed", "request-confirmed"] {
        let (answer, rows) = quick_edit(1, std::slice::from_ref(&draft), status).await;
        let refused = Ok(Answer::Page("Invalid post status.".into()));
        assert_eq!(answer, refused, "{status}");
        assert_eq!(rows, ["950 draft"], "{status}");
    }
    let (answer, rows) = quick_edit(1, std::slice::from_ref(&draft), "trash").await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    assert_eq!(rows, ["950 trash"]);
    let base = "action=edit&bulk_edit=Update&post_type=post&post[]=950";
    let bulk_edit = async |user: u64, sql: &[String], status: &str| {
        let query = format!("{base}&_status={status}");
        tried(user, sql, ("edit", &query, ""), read).await
    };
    let counted = |answer: &Result<Answer, String>, counts: &str| matches!(answer, Ok(Answer::Redirect(to)) if to.ends_with(counts));
    let (answer, rows) = bulk_edit(903, &sql, "trash").await;
    assert!(
        counted(&answer, "&updated=0&skipped=1&locked=0"),
        "{answer:?}"
    );
    assert_eq!(rows, ["950 draft"]);
    let (answer, rows) = bulk_edit(1, std::slice::from_ref(&draft), "request-completed").await;
    assert!(
        counted(&answer, "&updated=0&skipped=1&locked=0"),
        "{answer:?}"
    );
    assert_eq!(rows, ["950 draft"]);
    let (answer, rows) = bulk_edit(1, &[draft], "trash").await;
    assert!(
        counted(&answer, "&updated=1&skipped=0&locked=0"),
        "{answer:?}"
    );
    assert_eq!(rows, ["950 trash"]);
}

/// An administrator posts unfiltered HTML only on a site whose constants
/// allow it; a visitor never does.
#[tokio::test]
async fn unfiltered_html_follows_the_constants() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let open = Constants {
        disallow_unfiltered_html: false,
        ..Constants::default()
    };
    let can = [(1, Constants::default()), (1, open), (0, open)];
    let mut found = Vec::new();
    for (user, constants) in can {
        found.push(unfiltered_html(&mut write, user, constants).await.unwrap());
    }
    assert_eq!(found, [false, true, false]);
}

/// What Quick Edit and Bulk Edit read when a field is left out or odd.
#[tokio::test]
async fn edits_of_odd_fields() {
    let _turn = turn().await;
    let read = "SELECT CONCAT(post_status, ' ', post_author, ' ', post_password) FROM wp_posts \
                WHERE ID = 1";
    let quick_edit = async |body: String| tried(1, &[], ("admin-ajax", "", &body), read).await;
    let post = |more: &str| quick(1, &format!("screen=edit-post&post_type=post&{more}"));
    // An internal status is refused, a deliberate difference
    // (docs/COMPATIBILITY.md); PHP saves an auto-draft as a draft.
    let (answer, statuses) = quick_edit(post("_status=auto-draft")).await;
    assert_eq!(answer, Ok(Answer::Page("Invalid post status.".into())));
    assert_eq!(statuses, ["publish 1 "]);
    for (more, status) in [
        ("_status=bogus", "publish 1 "),
        ("post_password=secret", "publish 1 secret"),
        ("post_format=standard", "publish 1 "),
    ] {
        let (answer, statuses) = quick_edit(post(more)).await;
        assert_eq!(answer, Ok(Answer::Page(String::new())), "{more}");
        assert_eq!(statuses, [status], "{more}");
    }
    // No author and only the list's empty status: the user, and a draft,
    // as `wp_insert_post()` makes of an empty status.
    let bare = post("")
        .replace("&post_author=1", "")
        .replace("&_status=publish", "");
    let (answer, statuses) = quick_edit(bare).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    assert_eq!(statuses, ["draft 1 "]);
    // Bulk Edit sent as a form, a category given twice.
    let categories = "SELECT CAST(term_taxonomy_id AS CHAR) FROM wp_term_relationships \
                      WHERE object_id = 1 ORDER BY term_taxonomy_id";
    let body = "post[]=1&post_category[]=1&post_category[]=1";
    let query = "action=edit&bulk_edit=Update&post_type=post";
    let (answer, terms) = tried(1, &[], ("edit", query, body), categories).await;
    assert!(
        matches!(answer, Ok(Answer::Redirect(to)) if to.ends_with("&updated=1&skipped=0&locked=0"))
    );
    assert_eq!(terms, ["1"]);
}

/// Bulk Edit gives each post the format chosen, in the place of its own.
#[tokio::test]
async fn bulk_edit_sets_the_format() {
    let _turn = turn().await;
    let read = "SELECT CONCAT(r.object_id, ' ', t.slug) FROM wp_term_relationships AS r \
                JOIN wp_term_taxonomy AS x ON x.term_taxonomy_id = r.term_taxonomy_id \
                JOIN wp_terms AS t ON t.term_id = x.term_id WHERE x.taxonomy = 'post_format' \
                ORDER BY r.object_id";
    let row = [post_row(950, (1, "publish", "post"), ("A", "Text."), 0)];
    let query = "action=edit&bulk_edit=Update&post_type=post&post[]=1&post[]=950&post_format=aside";
    let (answer, formats) = tried(1, &row, ("edit", query, ""), read).await;
    assert!(matches!(answer, Ok(Answer::Redirect(to)) if to.contains("&updated=2&")));
    assert_eq!(formats, ["1 post-format-aside", "950 post-format-aside"]);
}

/// The capabilities read in the action: of a page's type, of a user who
/// must exist, and of a trashed post by the status it was trashed from.
#[tokio::test]
async fn capabilities_are_read_in_the_action() {
    let _turn = turn().await;
    // Who edits pages and publishes posts, but not pages.
    let caps = "a:5:{s:10:\"edit_pages\";b:1;s:17:\"edit_others_pages\";b:1;\
                s:20:\"edit_published_pages\";b:1;s:13:\"publish_posts\";b:1;s:10:\"edit_posts\";b:1;}";
    let [editor, meta_caps] = user(905, caps);
    let draft = quick(3, "screen=edit-page&post_type=page&_status=publish");
    let read = "SELECT post_status FROM wp_posts WHERE ID = 3";
    let (_, statuses) = tried(905, &[editor, meta_caps], ("admin-ajax", "", &draft), read).await;
    assert_eq!(statuses, ["pending"]);
    // An administrator's capabilities without the user are none.
    let [_, orphan] = user(906, "a:1:{s:13:\"administrator\";b:1;}");
    let (answer, _) = tried(906, &[orphan], ("edit", "action=trash&post[]=1", ""), read).await;
    assert_eq!(
        answer,
        died("Sorry, you are not allowed to move this item to the Trash.")
    );
    // A contributor's own post trashed once published needs more to delete.
    let [contributor, meta_caps] = user(907, "a:1:{s:11:\"contributor\";b:1;}");
    let trashed = post_row(950, (907, "trash", "post"), ("Gone", "Text."), 0);
    let sql = [
        contributor,
        meta_caps,
        trashed,
        meta(950, "_wp_trash_meta_status", "publish"),
    ];
    let (answer, _) = tried(907, &sql, ("edit", "action=delete&post[]=950", ""), read).await;
    assert_eq!(
        answer,
        died("Sorry, you are not allowed to delete this item.")
    );
}

mod restore;

/// Quick Edit and a bulk trash show to the next read of the post.
#[tokio::test(flavor = "multi_thread")]
async fn post_saves_show_to_the_next_read() {
    use crate::admin::saves::tests::Scratch;
    use hyscribe_testkit::cache::through;
    let saves = Scratch::load().await;
    let site = &Unread::default();
    let post = async || saves.db.post(1).await.unwrap().unwrap();
    let more = "post_title=Quick+titled&post_name=hello-again&screen=edit-post&post_type=post\
                &post_category[]=0&post_category[]=1";
    let inline = ajax_handler(b"inline-save").unwrap();
    let fields = quick(1, more);
    let edited = saves.run((inline, site), ("", &fields));
    let (was, now) = through(&saves.db, &post, edited).await;
    assert_ne!(was.title, now.title);
    assert_eq!(now.title, b"Quick titled");
    let bulk = handler("edit", b"trash").unwrap();
    let trashed = saves.run((bulk, site), ("action=trash&post[]=1", ""));
    let (was, now) = through(&saves.db, &post, trashed).await;
    assert_eq!(
        (was.status.as_str(), now.status.as_str()),
        ("publish", "trash")
    );
}

/// A post of a type whose arguments the writes do not take is refused by
/// every action of the lists, and stays as it was.
#[tokio::test]
async fn posts_of_a_type_the_writes_do_not_take_are_refused() {
    let _turn = turn().await;
    let row = [post_row(
        950,
        (1, "publish", "ext_unwritable"),
        ("Kept", "Text."),
        0,
    )];
    let read = "SELECT CONCAT(post_status, ' ', post_title) FROM wp_posts WHERE ID = 950";
    let quick = quick(950, "screen=edit-ext_unwritable&post_title=Changed");
    let bulk = "action=edit&bulk_edit=Update&post_type=ext_unwritable&post_author=-1\
                &comment_status=closed&ping_status=&_status=draft&sticky=-1&post_format=-1&post[]=950";
    let mixed = bulk.replace("post_type=ext_unwritable", "post_type=post");
    for asked in [
        ("post", "post=950&action=trash", ""),
        (
            "edit",
            "action=trash&post_type=ext_unwritable&post[]=950",
            "",
        ),
        ("edit", bulk, ""),
        // Sent from the list of posts, as only a made up request names it.
        ("edit", mixed.as_str(), ""),
        ("admin-ajax", "", quick.as_str()),
    ] {
        let (answer, kept) = tried(1, &row, asked, read).await;
        assert!(unported(&answer), "{asked:?}: {answer:?}");
        assert_eq!(kept, ["publish Kept"], "{asked:?}");
    }
}

/// Removing a post that is not there says so and writes nothing.
#[tokio::test]
async fn a_post_that_is_gone_is_not_removed() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = Unread::default();
    for removal in [
        Removal::Trash,
        Removal::UntrashPrevious,
        Removal::Delete(true),
    ] {
        let mut write = writer.begin().await.unwrap();
        let removed = remove(&mut write, (&admin(), &site), (999_999, removal)).await;
        assert!(!removed.unwrap());
    }
}

/// The block editor's meta boxes save a page as its `post.php` form, the
/// answer's message by the status the page has; who may not edit it is told so
/// for a page and for a post.
#[tokio::test]
async fn the_meta_boxes_save_a_page_or_refuse_it() {
    let _turn = turn().await;
    let query = "meta-box-loader=1&action=editpost";
    let body = |id: u64, kind: &str| {
        format!("post_ID={id}&post_type={kind}&action=editpost&post_title=Boxed&save=Update")
    };
    let read = "SELECT CONCAT(ID, ' ', post_title) FROM wp_posts WHERE ID IN (1, 2, 3) ORDER BY ID";
    for (id, message) in [(2, "1"), (3, "10")] {
        let body = body(id, "page");
        let (answer, titles) = tried(1, &[], ("post", query, &body), read).await;
        let Ok(Answer::Redirect(to)) = answer else {
            panic!("{answer:?}");
        };
        assert!(to.ends_with(&format!("&message={message}")), "{to}");
        assert!(titles.contains(&format!("{id} Boxed")), "{titles:?}");
    }
    let [author, caps] = user(900, AUTHOR);
    let sql = [author, caps];
    for (id, kind) in [(1, "post"), (2, "page")] {
        let (answer, titles) = tried(900, &sql, ("post", query, &body(id, kind)), read).await;
        let message = match kind {
            "page" => "Sorry, you are not allowed to edit this page.",
            _ => "Sorry, you are not allowed to edit this post.",
        };
        assert_eq!(answer, died(message));
        assert!(!titles.iter().any(|title| title.contains("Boxed")));
    }
}

/// Quick Edit gives a ticket no kind for a user who may edit it but not
/// assign the terms of its taxonomy.
#[tokio::test]
async fn quick_edit_assigns_no_term_the_user_may_not() {
    let _turn = turn().await;
    let caps = "a:3:{s:12:\"edit_tickets\";b:1;s:19:\"edit_others_tickets\";b:1;s:22:\"edit_published_tickets\";b:1;}";
    let [ticketer, caps] = user(904, caps);
    let row = post_row(950, (1, "publish", "ext_ticket"), ("A ticket", "Text."), 0);
    let body = quick(
        950,
        "screen=edit-ext_ticket&post_title=Renamed&tax_input[ext_ticket_kind]=Bug",
    );
    let read = "SELECT CONCAT(p.post_title, ' ', (SELECT COUNT(*) FROM wp_terms WHERE name = 'Bug')) \
                FROM wp_posts AS p WHERE p.ID = 950";
    let sql = [ticketer, caps, row];
    let (answer, rows) = tried(904, &sql, ("admin-ajax", "", &body), read).await;
    assert_eq!(answer, Ok(Answer::Page(String::new())));
    assert_eq!(rows, ["Renamed 0"]);
}

/// Bulk Edit walks at most 50 ancestors of the chosen parent page, as
/// `bulk_edit_posts()` does: the 50th ancestor is skipped while the 51st is
/// updated, and `wp_check_post_hierarchy_for_loops()` then breaks the loop
/// that parent makes, leaving its parent 0.
#[tokio::test]
async fn bulk_edit_stops_after_50_ancestors() {
    let _turn = turn().await;
    let mut chain = Vec::with_capacity(51);
    for step in 0..51_u64 {
        let id = 1000 + step;
        let parent = if step == 0 { 0 } else { id - 1 };
        let title = format!("Level {step}");
        chain.push(post_row(id, (1, "publish", "page"), (&title, ""), parent));
    }
    let query = "action=edit&bulk_edit=Update&post_type=page&post_parent=1050\
                 &comment_status=closed&post[]=1000&post[]=1001";
    let read = "SELECT CONCAT(ID, ' ', post_parent, ' ', comment_status) FROM wp_posts \
                WHERE ID IN (1000, 1001) ORDER BY ID";
    let (answer, rows) = tried(1, &chain, ("edit", query, ""), read).await;
    let expected =
        "/hs-admin/edit?post_type=page&post_parent=1050&paged=1&updated=1&skipped=1&locked=0";
    assert_eq!(answer, Ok(Answer::Redirect(expected.into())));
    assert_eq!(rows, ["1000 0 closed", "1001 1000 open"]);
}

/// Bulk Trash, Restore and Delete on `edit.php` handle attachments among
/// posts as PHP does: `wp_trash_post()` when Trash is on,
/// `wp_delete_attachment()` on Delete (respecting `MEDIA_TRASH`) and when
/// `EMPTY_TRASH_DAYS == 0`, refusing without an uploads folder, and checking
/// each ID's own `delete_post` capability.
#[tokio::test]
async fn bulk_actions_handle_attachments_as_php_does() {
    use sqlx::{Acquire as _, Executor as _};

    let _turn = turn().await;
    let attachment = [post_row(
        950,
        (1, "inherit", "attachment"),
        ("A file", ""),
        0,
    )];
    let statuses = "SELECT CONCAT(ID, ' ', post_status) FROM wp_posts \
                    WHERE ID IN (1, 2, 950, 951) ORDER BY ID";
    let to = |path: &str| Ok(Answer::Redirect(path.into()));
    let trashed_both = "/hs-admin/edit?paged=1&trashed=2&ids=1%2C950&locked=0";

    // Trash with default `EMPTY_TRASH_DAYS=30`: post and attachment move to trash.
    let (answer, rows) = tried(
        1,
        &attachment,
        ("edit", "action=trash&post[]=1&post[]=950", ""),
        statuses,
    )
    .await;
    assert_eq!(answer, to(trashed_both));
    assert_eq!(rows, ["1 trash", "2 publish", "950 trash"]);

    // Trash with `EMPTY_TRASH_DAYS=0`: both post and attachment are deleted.
    let no_trash = Constants {
        empty_trash_days: 0,
        ..Constants::default()
    };
    let (answer, rows) = tried_with(
        no_trash,
        1,
        &attachment,
        ("edit", "action=trash&post[]=1&post[]=950", ""),
        statuses,
    )
    .await;
    assert_eq!(answer, to(trashed_both));
    assert_eq!(rows, ["2 publish"]);

    // Delete with default `MEDIA_TRASH=false`: post moves to trash, attachment deletes.
    let (answer, rows) = tried(
        1,
        &attachment,
        ("edit", "action=delete&post[]=1&post[]=950", ""),
        statuses,
    )
    .await;
    assert_eq!(answer, to("/hs-admin/edit?paged=1&deleted=2"));
    assert_eq!(rows, ["1 trash", "2 publish"]);

    // Delete with `MEDIA_TRASH=true`: first delete trashes the attachment, second deletes it.
    let media_trash = Constants {
        media_trash: true,
        ..Constants::default()
    };
    let (answer, rows) = tried_with(
        media_trash,
        1,
        &attachment,
        ("edit", "action=delete&post[]=950", ""),
        statuses,
    )
    .await;
    assert_eq!(answer, to("/hs-admin/edit?paged=1&deleted=1"));
    assert_eq!(rows, ["1 publish", "2 publish", "950 trash"]);
    let (answer, rows) = tried_with(
        media_trash,
        1,
        &attachment,
        ("edit", "action=delete&post[]=950&post[]=950", ""),
        statuses,
    )
    .await;
    assert_eq!(answer, to("/hs-admin/edit?paged=1&deleted=2"));
    assert_eq!(rows, ["1 publish", "2 publish"]);

    // Untrash restores a trashed attachment.
    let trashed_attachment = [
        post_row(950, (1, "trash", "attachment"), ("A file", ""), 0),
        meta(950, "_wp_trash_meta_status", "inherit"),
    ];
    let (answer, rows) = tried(
        1,
        &trashed_attachment,
        ("edit", "doaction=undo&action=untrash&ids=950", ""),
        statuses,
    )
    .await;
    let untrashed = "/hs-admin/edit?doaction=undo&paged=1&untrashed=1";
    assert_eq!(answer, to(untrashed));
    assert_eq!(rows, ["1 publish", "2 publish", "950 inherit"]);

    // Edit lock held by another user skips trashing the attachment.
    let [author, caps] = user(900, AUTHOR);
    let locked = [
        author.clone(),
        caps.clone(),
        attachment[0].clone(),
        meta(950, "_edit_lock", &format!("{}:900", crate::now())),
    ];
    let (answer, rows) = tried(
        1,
        &locked,
        ("edit", "action=trash&post[]=950", ""),
        statuses,
    )
    .await;
    let trashed_locked = "/hs-admin/edit?paged=1&trashed=0&ids=950&locked=1";
    assert_eq!(answer, to(trashed_locked));
    assert_eq!(rows, ["1 publish", "2 publish", "950 inherit"]);

    // Capability checks per ID: a page-only editor cannot trash or delete an
    // attachment named alongside a page, rolling back the whole action.
    let page_caps = "a:6:{s:10:\"edit_pages\";b:1;s:17:\"edit_others_pages\";b:1;\
                     s:20:\"edit_published_pages\";b:1;s:12:\"delete_pages\";b:1;\
                     s:19:\"delete_others_pages\";b:1;s:22:\"delete_published_pages\";b:1;}";
    let [pager, pager_caps] = user(908, page_caps);
    let page_sql = [pager, pager_caps, attachment[0].clone()];
    for (query, message) in [
        (
            "post_type=page&action=trash&post[]=2&post[]=950",
            "Sorry, you are not allowed to move this item to the Trash.",
        ),
        (
            "post_type=page&action=delete&post[]=2&post[]=950",
            "Sorry, you are not allowed to delete this item.",
        ),
    ] {
        let (answer, rows) = tried(908, &page_sql, ("edit", query, ""), statuses).await;
        assert_eq!(answer, died(message), "{query}");
        assert_eq!(rows, ["1 publish", "2 publish", "950 inherit"], "{query}");
    }

    // An author may delete their own attachment, never another user's.
    let own_and_other = [
        author,
        caps,
        post_row(950, (900, "inherit", "attachment"), ("Own", ""), 0),
        post_row(951, (1, "inherit", "attachment"), ("Admin", ""), 0),
    ];
    let (answer, rows) = tried(
        900,
        &own_and_other,
        ("edit", "action=delete&post[]=950", ""),
        statuses,
    )
    .await;
    assert_eq!(answer, to("/hs-admin/edit?paged=1&deleted=1"));
    assert_eq!(rows, ["1 publish", "2 publish", "951 inherit"]);
    let (answer, rows) = tried(
        900,
        &own_and_other,
        ("edit", "action=delete&post[]=950&post[]=951", ""),
        statuses,
    )
    .await;
    assert_eq!(
        answer,
        died("Sorry, you are not allowed to delete this item.")
    );
    assert_eq!(
        rows,
        ["1 publish", "2 publish", "950 inherit", "951 inherit"]
    );

    // Without an uploads folder, permanent attachment deletion returns 501 and rolls back.
    let fixture = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&fixture.host)
        .port(fixture.port)
        .database(&fixture.name)
        .username(&fixture.user)
        .password(fixture.password.expose());
    let _alone = hyscribe_testkit::writes::turn().await;
    for (constants, query) in [
        (Constants::default(), "action=delete&post[]=1&post[]=950"),
        (no_trash, "action=trash&post[]=1&post[]=950"),
    ] {
        let mut conn = <Connection as sqlx::Connection>::connect_with(&options)
            .await
            .unwrap();
        let mut outer = conn.begin().await.unwrap();
        outer
            .execute(sqlx::raw_sql(sqlx::AssertSqlSafe(attachment[0].clone())))
            .await
            .unwrap();
        let conn = outer.acquire().await.unwrap();
        let get = fields(query);
        let uri = format!("/hs-admin/edit?{query}");
        let sent = Asked {
            user: 1,
            now: crate::now(),
            form: None,
            ..asked(&uri, &get, &[])
        };
        let act = action("edit", &sent);
        let handler = handler("edit", &act).unwrap();
        let request = crate::admin::saves::tests::types::request();
        let answer = hyscribe_model::hooks::within(
            Some(request),
            acted(
                &writer().await,
                conn,
                (handler, &Unread(constants, true, None, None)),
                &sent,
            ),
        )
        .await
        .map_err(|err| format!("{err:?}"));
        assert!(unported(&answer), "{query}: {answer:?}");
        let rows: Vec<String> = sqlx::query_scalar(statuses)
            .fetch_all(&mut *conn)
            .await
            .unwrap();
        assert_eq!(rows, ["1 publish", "2 publish", "950 inherit"], "{query}");
    }
}

/// Quick Edit and Bulk Edit put a post under one its user may read, or
/// leave it where it is; a missing one is refused alike.
#[tokio::test]
async fn a_new_parent_is_one_the_user_may_read() {
    let _turn = turn().await;
    let [author, caps] = user(900, AUTHOR);
    let own = |parent| post_row(950, (900, "draft", "post"), ("Own", "Text."), parent);
    let others = [
        post_row(951, (1, "draft", "post"), ("Draft", ""), 0),
        post_row(952, (1, "private", "post"), ("Private", ""), 0),
        post_row(
            953,
            (0, "request-pending", "user_request"),
            ("a@b.test", ""),
            0,
        ),
        post_row(954, (1, "inherit", "attachment"), ("File", ""), 951),
        post_row(955, (900, "draft", "post"), ("Own too", ""), 0),
    ];
    let sql = |parent| {
        let mut sql = vec![author.clone(), caps.clone(), own(parent)];
        sql.extend(others.clone());
        sql
    };
    let read = "SELECT CAST(post_parent AS CHAR) FROM wp_posts WHERE ID = 950";
    let quickly = async |stored: u64, parent: u64| {
        let more = format!(
            "post_title=Own&post_name=own&screen=edit-post&post_type=post&post_parent={parent}"
        );
        let fields = quick(950, &more).replace("post_author=1", "post_author=900");
        tried(900, &sql(stored), ("admin-ajax", "", &fields), read).await
    };
    let at_once = async |stored: u64, parent: u64| {
        let query =
            format!("action=edit&bulk_edit=Update&post_type=page&post_parent={parent}&post[]=950");
        tried(900, &sql(stored), ("edit", &query, ""), read).await
    };
    for parent in [951, 952, 953, 954, 999] {
        let (answer, rows) = quickly(0, parent).await;
        assert_eq!(rows, ["0"], "{parent}: {answer:?}");
        let (answer, rows) = at_once(0, parent).await;
        assert_eq!(rows, ["0"], "{parent}");
        let skipped =
            matches!(&answer, Ok(Answer::Redirect(to)) if to.contains("updated=0&skipped=1"));
        assert!(skipped, "{parent}: {answer:?}");
    }
    for parent in [1, 2, 955] {
        let to = [parent.to_string()];
        let (answer, rows) = quickly(0, parent).await;
        assert_eq!(rows, to, "{answer:?}");
        let (answer, rows) = at_once(0, parent).await;
        assert_eq!(rows, to, "{answer:?}");
    }
    let (answer, rows) = quickly(951, 951).await;
    assert_eq!(rows, ["951"]);
    assert!(answer.is_ok(), "{answer:?}");
    let (answer, _) = at_once(951, 951).await;
    assert!(matches!(&answer, Ok(Answer::Redirect(to)) if to.contains("updated=1&skipped=0")));
}
