// SPDX-License-Identifier: AGPL-3.0-or-later

//! The save actions against PHP's: each case of `reference/save-hooks/cases.php`
//! runs here as the port of its WordPress function, over `wordpress_saves`,
//! and fires the actions `reference/save-hooks/golden.sh` recorded, in order
//! and with the same arguments.

use std::sync::{Arc, Mutex, PoisonError};

use hyscribe_config::Mode;
use hyscribe_db::{Write, Writer, Wrote};
use hyscribe_model::hooks::{self, Dispatch};
use hyscribe_phpser::{Key, Value, json_encode, lookup};
use hyscribe_testkit::fixture_database;

use super::{
    Firing, Job, do_action, do_action_around, do_action_at, firing, redacted, run_in_firing_write,
};

use crate::comments::{
    CommentEdit, Commenter, NewComment, delete_comment, insert_comment, new_comment,
    restore_comment, set_comment_status, spam_comment, trash_comment, untrash_comment,
    update_comment,
};
use crate::menus::{
    MenuItem, wp_delete_nav_menu, wp_save_nav_menu_items, wp_update_nav_menu_item,
    wp_update_nav_menu_object,
};
use crate::options::{
    Meta, add_metadata, add_option, delete_metadata, delete_metadata_by_mid, delete_option,
    delete_site_transient, delete_transient, get_option, set_site_transient, set_transient,
    update_metadata, update_metadata_by_mid, update_option,
};
use crate::posts::{
    Context, PostArgs, stick_post, unstick_post, wp_delete_post, wp_insert_post, wp_publish_post,
};
use crate::posts::{
    PostType, wp_after_insert_post, wp_delete_attachment, wp_insert_attachment,
    wp_insert_post_data, wp_insert_registered_post, wp_trash_post, wp_untrash_post, wp_update_post,
    wp_update_post_quietly,
};
use crate::terms::{
    Taxonomy, TermArgs, TermList, TermRef, wp_delete_term, wp_insert_term, wp_set_object_terms,
    wp_set_post_terms, wp_update_term,
};
use crate::tests::{MISSING, ONE_AT_A_TIME, SAVES, admin, writer};
use crate::users::{UserData, wp_delete_user, wp_insert_user};

/// The save actions the PHP plugin records, as `hyscribe_test_save_actions()` lists them.
fn save_action(hook: &str) -> bool {
    const FIXED: &[&str] = &[
        "save_post",
        "wp_insert_post",
        "wp_after_insert_post",
        "post_updated",
        "transition_post_status",
        "pre_post_insert",
        "pre_post_update",
        "post_stuck",
        "post_unstuck",
        "edit_post",
        "before_delete_post",
        "delete_post",
        "deleted_post",
        "wp_trash_post",
        "trashed_post",
        "untrash_post",
        "untrashed_post",
        "pre_untrash_post",
        "wp_untrash_post_status",
        "wp_insert_attachment_data",
        "clean_post_cache",
        "create_term",
        "created_term",
        "edit_term",
        "edited_term",
        "saved_term",
        "pre_delete_term",
        "edit_term_taxonomies",
        "edited_term_taxonomies",
        "delete_term_taxonomy",
        "deleted_term_taxonomy",
        "add_term_relationship",
        "added_term_relationship",
        "delete_term_relationships",
        "deleted_term_relationships",
        "delete_term",
        "edit_terms",
        "edited_terms",
        "edit_term_taxonomy",
        "edited_term_taxonomy",
        "update_term_count",
        "update_post_term_count_statuses",
        "set_object_terms",
        "user_register",
        "profile_update",
        "delete_user",
        "deleted_user",
        "wp_insert_comment",
        "edit_comment",
        "transition_comment_status",
        "comment_post",
        "preprocess_comment",
        "wp_set_comment_status",
        "trash_comment",
        "trashed_comment",
        "untrash_comment",
        "untrashed_comment",
        "spam_comment",
        "spammed_comment",
        "unspam_comment",
        "unspammed_comment",
        "delete_comment",
        "deleted_comment",
        "updated_option",
        "added_option",
        "deleted_option",
        "wp_create_nav_menu",
        "wp_update_nav_menu",
        "wp_delete_nav_menu",
        "wp_add_nav_menu_item",
        "wp_update_nav_menu_item",
    ];
    const TYPES: [&str; 12] = [
        "post",
        "page",
        "attachment",
        "revision",
        "wp_block",
        "wp_navigation",
        "wp_template",
        "wp_template_part",
        "wp_global_styles",
        "user_request",
        "nav_menu_item",
        "ext_item",
    ];
    const STATUSES: [&str; 13] = [
        "new",
        "publish",
        "future",
        "draft",
        "pending",
        "private",
        "trash",
        "auto-draft",
        "inherit",
        "request-pending",
        "request-confirmed",
        "request-completed",
        "request-failed",
    ];
    const TAXONOMIES: [&str; 8] = [
        "category",
        "post_tag",
        "post_format",
        "nav_menu",
        "link_category",
        "wp_theme",
        "wp_template_part_area",
        "wp_pattern_category",
    ];
    let meta = ["post", "term", "user", "comment"].iter().any(|kind| {
        ["added", "updated", "deleted"]
            .iter()
            .any(|done| hook == format!("{done}_{kind}_meta"))
    });
    let typed = TYPES.iter().any(|t| {
        hook == format!("save_post_{t}")
            || hook == format!("edit_post_{t}")
            || STATUSES.iter().any(|s| hook == format!("{s}_{t}"))
    });
    let moved = STATUSES
        .iter()
        .any(|old| STATUSES.iter().any(|new| hook == format!("{old}_to_{new}")));
    let termed = TAXONOMIES.iter().any(|x| {
        ["create", "created", "edit", "edited", "saved", "delete"]
            .iter()
            .any(|done| hook == format!("{done}_{x}"))
    });
    FIXED.contains(&hook) || meta || typed || moved || termed || MORE.contains(&hook)
}

/// The actions the golden records for the cases named `hooks-` alone: the
/// before actions of meta, the older post and comment ones and the
/// transients', of the transient `ext_t`.
const MORE: &[&str] = &[
    "add_post_meta",
    "update_post_meta",
    "delete_post_meta",
    "add_term_meta",
    "update_term_meta",
    "delete_term_meta",
    "add_user_meta",
    "update_user_meta",
    "delete_user_meta",
    "add_comment_meta",
    "update_comment_meta",
    "delete_comment_meta",
    "update_postmeta",
    "updated_postmeta",
    "delete_postmeta",
    "deleted_postmeta",
    "update_commentmeta",
    "updated_commentmeta",
    "delete_commentmeta",
    "deleted_commentmeta",
    "set_transient",
    "deleted_transient",
    "set_site_transient",
    "deleted_site_transient",
    "set_transient_ext_t",
    "delete_transient_ext_t",
    "set_site_transient_ext_t",
    "delete_site_transient_ext_t",
];

/// Records the save actions and filters fired, each with its arguments as
/// JSON, and answers `preprocess_comment` with the golden's changes when told
/// to, and the filter of a case that has an answer of its own with it.
#[derive(Default)]
struct Recorder(Mutex<Vec<String>>, bool, Option<(&'static str, Value)>);

/// What the case `name` answers a filter with.
fn case_answer(name: &str) -> Option<(&'static str, Value)> {
    let list = |statuses: &[&str]| {
        let statuses = statuses.iter().zip(0..);
        Value::Array(
            statuses
                .map(|(status, n)| (Key::Int(n), text_value(status)))
                .collect(),
        )
    };
    let counted = "update_post_term_count_statuses";
    match name {
        "post-untrash-refused" => Some(("pre_untrash_post", Value::Bool(false))),
        "post-untrash-pending" => Some(("wp_untrash_post_status", text_value("pending"))),
        "post-counted-private" => Some((counted, list(&["publish", "private"]))),
        "post-counted-draft" => Some((counted, list(&["pending"]))),
        "post-counted-none" => Some((counted, list(&[]))),
        "post-counted-mixed" => {
            let entries = [Value::Int(5), text_value("private")];
            let entries = entries.into_iter().zip(0..);
            let answer = entries.map(|(status, n)| (Key::Int(n), status)).collect();
            Some((counted, Value::Array(answer)))
        }
        _ => None,
    }
}

/// `args` as the golden is compared: an attachment's row and whether it is
/// an update, as `$postarr` carries more of PHP's here.
fn compared(hook: &str, mut args: Vec<Value>) -> Vec<Value> {
    if hook == "wp_insert_attachment_data" {
        args.drain(1..3);
        if let Some(Value::Array(row)) = args.first_mut() {
            row[0].1 = Value::Int(row[0].1.to_int());
        }
    }
    args
}

impl Dispatch for Recorder {
    fn attached(&self, hook: &str) -> bool {
        save_action(hook)
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        // The commenter's IP address reaches the callbacks of an extension
        // with `[comments] client`; the golden is what the others are given.
        let given = std::iter::once(&value).chain(args);
        let given = given.map(|arg| crate::actions::withheld(arg.clone(), false));
        self.action(hook, &compared(hook, given.collect()));
        if let Some((_, answer)) = self.2.as_ref().filter(|(on, _)| *on == hook) {
            return answer.clone();
        }
        let Value::Array(mut data) = value else {
            return value;
        };
        let text = |name: &str, text: &str| (Key::String(name.into()), text_value(text));
        let changes = [
            text("comment_author", "Bob O\\'Neil"),
            text("comment_author_url", "example.org"),
            text("comment_content", "It\\'s <i>new</i> <script>x</script>"),
            text("comment_type", "ext_review"),
            (Key::String(b"comment_parent".to_vec()), Value::Int(1)),
        ];
        for change in changes.into_iter().filter(|_| self.1) {
            data.retain(|(key, _)| *key != change.0);
            data.push(change);
        }
        Value::Array(data)
    }

    fn action(&self, hook: &str, args: &[Value]) {
        let list = args
            .iter()
            .zip(0..)
            .map(|(arg, n)| (Key::Int(n), arg.clone()));
        let json = json_encode(&Value::Array(list.collect())).unwrap();
        let line = format!("{hook}\t{}", String::from_utf8_lossy(&json));
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line);
    }

    /// PHP's `all` hook runs before the callbacks of any priority, so the
    /// action is noted by the part that starts the range.
    fn action_between(&self, hook: &str, args: &[Value], (from, _): (i32, i32)) {
        if from == i32::MIN && self.attached(hook) {
            self.action(hook, args);
        }
    }
}

fn text_value(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// A golden line as an extension sees it: PHP's arguments without what
/// [`redacted`] withholds, empty when it withholds the action. Arguments
/// that are not JSON (a masked number) stay.
fn withheld(line: &str) -> String {
    let mut fields = line.splitn(3, '\t');
    let (case, hook) = (fields.next().unwrap(), fields.next().unwrap());
    let json = fields.next().unwrap();
    let Some(Value::Array(args)) = hyscribe_phpser::json_decode(json.as_bytes()) else {
        return line.to_string();
    };
    let args = args.into_iter().map(|(_, arg)| arg).collect();
    let Some(args) = redacted(hook, args) else {
        return String::new();
    };
    // `WP_Internal_Pointers` is a callback of the admin's own, which this
    // write does not run, and `_ext_saved` one of the plugin's.
    if json.contains("dismissed_wp_pointers") || json.contains("\"_ext_saved\"") {
        return String::new();
    }
    format!("{case}\t{hook}\t{}", json_list(compared(hook, args)))
}

/// Arguments as the JSON list the golden keeps.
fn json_list(args: Vec<Value>) -> String {
    let list = args.into_iter().zip(0..).map(|(arg, n)| (Key::Int(n), arg));
    String::from_utf8(json_encode(&Value::Array(list.collect())).unwrap()).unwrap()
}

/// `text` with each date and Unix time from `start` to `end` as `%now%`, as
/// the golden's runner masks them.
fn masked(text: &str, (start, end): (i64, i64)) -> String {
    let within = |at: i64| (start..=end).contains(&at);
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let date = bytes.get(at..at + 19).and_then(|run| {
            let run = std::str::from_utf8(run).ok()?;
            let shape = run.bytes().zip("dddd-dd-dd dd:dd:dd".bytes());
            let fits = shape.clone().all(|(b, s)| {
                if s == b'd' {
                    b.is_ascii_digit()
                } else {
                    b == s
                }
            });
            let unix = fits
                .then(|| hyscribe_render::date::strtotime(run))
                .flatten()?;
            within(unix).then_some(19)
        });
        let alnum = |n: usize| bytes.get(n).is_some_and(u8::is_ascii_alphanumeric);
        let unix = bytes.get(at..at + 10).and_then(|run| {
            let digits = run.iter().all(u8::is_ascii_digit);
            let alone = digits && (at == 0 || !alnum(at - 1)) && !alnum(at + 10);
            let unix: i64 = std::str::from_utf8(run).ok()?.parse().ok()?;
            (alone && within(unix)).then_some(10)
        });
        match date.or(unix) {
            Some(len) => {
                out.push_str("%now%");
                at += len;
            }
            None => {
                out.push(char::from(byte));
                at += 1;
            }
        }
    }
    out
}

/// The state a case's setup leaves for its action, written without actions.
async fn setup(name: &str, write: &mut Write<'_>, ctx: &Context) -> u64 {
    let comments = crate::comments::Context {
        now: ctx.now,
        home: &ctx.home,
        empty_trash_days: 30,
    };
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    match name {
        "post-publish-draft" => wp_insert_post(write, ctx, draft()).await.unwrap(),
        "page-delete-children" => {
            let child = PostArgs {
                post_type: "page".into(),
                title: b"Child".to_vec(),
                parent: 2,
                status: "publish".into(),
                ..PostArgs::default()
            };
            wp_insert_post(write, ctx, child).await.unwrap()
        }
        "post-delete-revisions" => {
            let change = |args: &mut PostArgs| args.content = b"Changed".to_vec();
            wp_update_post(write, ctx, 1, &change).await.unwrap()
        }
        "post-publish-future" => {
            let future = PostArgs {
                title: b"Future".to_vec(),
                status: "future".into(),
                date: "2099-01-01 00:00:00".into(),
                ..PostArgs::default()
            };
            wp_insert_post(write, ctx, future).await.unwrap()
        }
        "user-insert-update" | "user-delete" | "user-delete-reassign" => {
            wp_insert_user(write, &oracle_user()).await.unwrap()
        }
        "post-untrash" | "post-untrash-undo" | "post-untrash-refused" | "post-untrash-pending" => {
            u64::from(wp_trash_post(write, ctx, 1).await.unwrap())
        }
        "post-counted-draft" | "post-counted-mixed" => {
            wp_insert_post(write, ctx, draft()).await.unwrap()
        }
        "attachment-update" | "attachment-untrash" | "attachment-delete" => {
            let id = wp_insert_attachment(write, ctx, picture(), "picture.jpg");
            let id = id.await.unwrap();
            if name == "attachment-untrash" {
                assert!(wp_trash_post(write, ctx, id).await.unwrap());
            }
            id
        }
        "type-shown-status-pretty" | "type-hidden-status" => {
            let pretty = write.update_option("permalink_structure", b"/%postname%/");
            pretty.await.unwrap()
        }
        "page-untrash" => u64::from(wp_trash_post(write, ctx, 2).await.unwrap()),
        "post-delete-trashed" => u64::from(wp_trash_post(write, ctx, 1).await.unwrap()),
        "meta-update" | "meta-update-previous" | "meta-delete" => {
            add_metadata(write, Meta::Post, 1, "_ext", &text("a"), false)
                .await
                .unwrap();
            0
        }
        "hooks-meta-add-unique"
        | "hooks-meta-update-changed"
        | "hooks-meta-update-unchanged"
        | "hooks-meta-update-previous"
        | "hooks-meta-update-previous-miss"
        | "hooks-meta-update-previous-same"
        | "hooks-meta-delete-key"
        | "hooks-meta-delete-row"
        | "hooks-meta-update-row" => add_metadata(write, Meta::Post, 1, "_ext", &text("a"), false)
            .await
            .unwrap()
            .unwrap(),
        "hooks-meta-update-two-rows" | "hooks-meta-delete-key-value" => {
            for value in ["a", "b"] {
                add_metadata(write, Meta::Post, 1, "_ext", &text(value), false)
                    .await
                    .unwrap();
            }
            0
        }
        "hooks-comment-meta-row" => {
            add_metadata(write, Meta::Comment, 1, "_ext", &text("a"), false)
                .await
                .unwrap()
                .unwrap()
        }
        "option-delete" => u64::from(
            add_option(write, "ext_new", &text("v"), None)
                .await
                .unwrap(),
        ),
        "term-delete" => {
            let none = TermArgs::default();
            let alpha = wp_insert_term(write, Taxonomy::PostTag, b"Alpha", &none);
            alpha.await.unwrap().term_id
        }
        "term-delete-parent" => {
            let categories = Taxonomy::Category;
            let none = TermArgs::default();
            let parent = wp_insert_term(write, categories, b"Parent", &none).await;
            let parent = parent.unwrap().term_id;
            let under = TermArgs {
                parent: Some(parent.cast_signed()),
                ..TermArgs::default()
            };
            for name in [b"Child", b"Other"] {
                let child = wp_insert_term(write, categories, name, &under);
                child.await.unwrap();
            }
            let only = [TermRef::Id(parent)];
            let set = wp_set_object_terms(write, 1, &only, categories, false);
            set.await.unwrap();
            parent
        }
        "term-relate" => {
            let alpha = [TermRef::Text(b"Alpha")];
            let set = wp_set_object_terms(write, 1, &alpha, Taxonomy::PostTag, false);
            set.await.unwrap();
            0
        }
        "menu-rename" | "menu-item-add" => menu(write).await,
        "menu-item-update" | "menu-delete" => {
            let menu = menu(write).await;
            let items = [(Key::Int(-1), menu_fields(MENU_LINK))];
            wp_save_nav_menu_items(write, ctx, menu.cast_signed(), &items)
                .await
                .unwrap();
            menu
        }
        "menu-page-added" => {
            let options = format!(
                "a:1:{{s:8:\"auto_add\";a:1:{{i:0;i:{};}}}}",
                menu(write).await
            );
            let options = hyscribe_phpser::unserialize(options.as_bytes()).unwrap();
            update_option(write, "nav_menu_options", &options, None)
                .await
                .unwrap();
            0
        }
        "comment-untrash" => u64::from(trash_comment(write, comments, 1).await.unwrap()),
        "comment-approve" | "comment-delete-held" => {
            u64::from(set_comment_status(write, 1, "hold").await.unwrap())
        }
        "comment-unspam" | "comment-delete-spam" => {
            u64::from(spam_comment(write, comments, 1).await.unwrap())
        }
        _ => 0,
    }
}

/// The user the cases add: `wp_insert_user()`'s array in its order.
fn oracle_user() -> UserData {
    let some = |text: &str| Some(text.as_bytes().to_vec());
    UserData {
        user_pass: some("secret"),
        user_login: some("oracle-a"),
        user_email: some("oracle-a@example.test"),
        role: some("editor"),
        ..UserData::default()
    }
}

/// The menu Main.
async fn menu(write: &mut Write<'_>) -> u64 {
    wp_update_nav_menu_object(write, 0, b"Main").await.unwrap()
}

/// A custom link as its box posts it.
const MENU_LINK: &str =
    "menu-item-type=custom&menu-item-url=+http://example.test/+&menu-item-title=It's a link";

fn menu_fields(query: &str) -> Value {
    hyscribe_phpser::parse_str(query.as_bytes())
}

fn draft() -> PostArgs {
    PostArgs {
        title: b"Draft".to_vec(),
        ..PostArgs::default()
    }
}

/// The attachment the cases insert.
fn picture() -> PostArgs {
    PostArgs {
        title: b"Picture".to_vec(),
        content: b"Text".to_vec(),
        mime_type: "image/jpeg".into(),
        ..PostArgs::default()
    }
}

/// A case's action, with `recorder` on the save actions.
async fn act(
    name: &str,
    write: &mut Write<'_>,
    (ctx, state): (&Context, u64),
    recorder: &Arc<Recorder>,
) -> Result<(), Box<dyn std::fmt::Debug>> {
    let page = |status: &str| PostArgs {
        post_type: "page".into(),
        title: b"Page".to_vec(),
        content: b"Text".to_vec(),
        status: status.into(),
        ..PostArgs::default()
    };
    let comments = crate::comments::Context {
        now: ctx.now,
        home: &ctx.home,
        empty_trash_days: 30,
    };
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let action = async {
        match name {
            "post-insert-draft" => {
                let args = PostArgs {
                    content: b"Text".to_vec(),
                    ..draft()
                };
                wp_insert_post(write, ctx, args).await.map(drop)
            }
            "post-insert-publish" => {
                let args = PostArgs {
                    title: b"Published".to_vec(),
                    content: b"Text".to_vec(),
                    status: "publish".into(),
                    ..PostArgs::default()
                };
                wp_insert_post(write, ctx, args).await.map(drop)
            }
            "page-insert-publish" => wp_insert_post(write, ctx, page("publish")).await.map(drop),
            "post-insert-meta" => {
                let args = PostArgs {
                    title: b"Meta".to_vec(),
                    status: "publish".into(),
                    meta_input: vec![("_ext", Value::String(b"v".to_vec()))],
                    ..PostArgs::default()
                };
                wp_insert_post(write, ctx, args).await.map(drop)
            }
            "post-update" => {
                let change = |args: &mut PostArgs| args.title = b"Changed".to_vec();
                wp_update_post(write, ctx, 1, &change).await.map(drop)
            }
            "post-update-author" => {
                let change = |args: &mut PostArgs| args.author = Some(2);
                wp_update_post(write, ctx, 1, &change).await.map(drop)
            }
            "post-update-quiet" => {
                let change = |args: &mut PostArgs| args.title = b"Quiet".to_vec();
                let (id, before) = wp_update_post_quietly(write, ctx, 1, &change, None)
                    .await
                    .map_err(boxed)?;
                let value = Value::String(b"v".to_vec());
                update_metadata(write, Meta::Post, id, "_ext", &value, &Value::Null)
                    .await
                    .map_err(boxed)?;
                wp_after_insert_post(write, ctx, (id, Some(&before)), None).await
            }
            "post-publish-draft" => {
                let change = |args: &mut PostArgs| args.status = "publish".into();
                wp_update_post(write, ctx, state, &change).await.map(drop)
            }
            "page-trash" => wp_trash_post(write, ctx, 2).await.map(drop),
            "post-untrash" | "post-untrash-pending" => {
                assert!(wp_untrash_post(write, ctx, 1, false).await.map_err(boxed)?);
                Ok(())
            }
            "post-untrash-refused" => {
                assert!(!wp_untrash_post(write, ctx, 1, false).await.map_err(boxed)?);
                Ok(())
            }
            "post-untrash-undo" => wp_untrash_post(write, ctx, 1, true).await.map(drop),
            "post-counted-private" => {
                let change = |args: &mut PostArgs| args.status = "private".into();
                wp_update_post(write, ctx, 1, &change).await.map(drop)
            }
            "post-counted-draft" => {
                let change = |args: &mut PostArgs| args.status = "pending".into();
                wp_update_post(write, ctx, state, &change).await.map(drop)
            }
            "post-counted-mixed" => {
                let change = |args: &mut PostArgs| args.status = "private".into();
                wp_update_post(write, ctx, state, &change).await.map(drop)
            }
            "post-counted-none" => {
                let alpha = TermList::Text(b"alpha");
                let set = wp_set_post_terms(write, 1, alpha, Taxonomy::PostTag, false);
                return set.await.map(drop).map_err(boxed);
            }
            "attachment-insert" => {
                let inserted = wp_insert_attachment(write, ctx, picture(), "picture.jpg");
                inserted.await.map(drop)
            }
            "attachment-update" => {
                let change = |args: &mut PostArgs| args.title = b"Changed".to_vec();
                wp_update_post(write, ctx, state, &change).await.map(drop)
            }
            "attachment-untrash" => wp_untrash_post(write, ctx, state, false).await.map(drop),
            "attachment-delete" => wp_delete_attachment(write, ctx, state, true)
                .await
                .map(drop),
            "type-shown-status" | "type-shown-status-pretty" | "type-hidden-status" => {
                let args = hyscribe_phpser::json_decode(br#"{"public":true}"#).unwrap();
                let own = PostType::registered("ext_item", &args).map_err(boxed)?;
                let status = vec!["ext_shown".to_string()];
                let shown = match name {
                    "type-hidden-status" => Vec::new(),
                    _ => status.clone(),
                };
                let own = own.with_statuses(status).with_public_statuses(shown);
                let item = PostArgs {
                    title: b"Item".to_vec(),
                    // What PHP's plugin filters every item's to.
                    excerpt: b"Filtered".to_vec(),
                    status: "ext_shown".into(),
                    post_type: "ext_item".into(),
                    ..PostArgs::default()
                };
                let prepared = wp_insert_post_data(write, ctx, item, &own);
                let prepared = prepared.await.map_err(boxed)?;
                wp_insert_registered_post(write, ctx, prepared, &[])
                    .await
                    .map(drop)
            }
            "page-untrash" => wp_untrash_post(write, ctx, 2, false).await.map(drop),
            "page-delete" => wp_delete_post(write, ctx, 2, true).await.map(drop),
            "page-delete-children" => wp_delete_post(write, ctx, 2, true).await.map(drop),
            "post-delete-revisions" => wp_delete_post(write, ctx, 1, true).await.map(drop),
            "post-publish-future" => wp_publish_post(write, ctx, state, None).await,
            "post-delete-trashed" => wp_delete_post(write, ctx, 1, true).await.map(drop),
            "post-trash" => wp_trash_post(write, ctx, 1).await.map(drop),
            "post-delete" => wp_delete_post(write, ctx, 1, true).await.map(drop),
            "post-stick" => stick_post(write, 1).await,
            "post-unstick" => {
                stick_post(write, 1).await.map_err(boxed)?;
                stick_post(write, 1).await.map_err(boxed)?;
                unstick_post(write, 1).await.map_err(boxed)?;
                unstick_post(write, 1).await
            }
            "post-import" => {
                let args = PostArgs {
                    import_id: 950,
                    title: b"Ann's post".to_vec(),
                    password: b"secret".to_vec(),
                    ..PostArgs::default()
                };
                wp_insert_post(write, ctx, args).await.map(drop)
            }
            "post-format" => {
                let aside = TermList::Text(b"post-format-aside");
                let set = wp_set_post_terms(write, 1, aside, Taxonomy::PostFormat, false);
                return set.await.map(drop).map_err(boxed);
            }
            "post-insert-tags" => {
                let args = PostArgs {
                    title: b"Tagged".to_vec(),
                    status: "publish".into(),
                    tax_input: vec![(Taxonomy::PostTag, b"alpha, beta".to_vec())],
                    ..PostArgs::default()
                };
                wp_insert_post(write, ctx, args).await.map(drop)
            }
            "user-insert" => wp_insert_user(write, &oracle_user()).await.map(drop),
            "user-insert-update" => {
                let change = UserData {
                    id: state,
                    user_login: oracle_user().user_login,
                    display_name: Some(b"Changed".to_vec()),
                    ..UserData::default()
                };
                wp_insert_user(write, &change).await.map(drop)
            }
            "user-delete" => wp_delete_user(write, state, None, ctx).await.map(drop),
            "user-delete-reassign" => wp_delete_user(write, state, Some(1), ctx).await.map(drop),
            other => return other_case(other, write, (state, comments)).await,
        }
        .map_err(boxed)
    };
    hooks::within(Some(dispatch), action).await
}

fn boxed<E: std::fmt::Debug + 'static>(err: E) -> Box<dyn std::fmt::Debug> {
    Box::new(err)
}

/// The cases of meta, options, terms and comments.
async fn other_case(
    name: &str,
    write: &mut Write<'_>,
    (state, comments): (u64, crate::comments::Context<'_>),
) -> Result<(), Box<dyn std::fmt::Debug>> {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let any = Value::String(Vec::new());
    match name {
        "meta-add" => {
            update_metadata(write, Meta::Post, 1, "_ext", &text("a"), &any)
                .await
                .map_err(boxed)?;
        }
        "meta-update" => {
            update_metadata(write, Meta::Post, 1, "_ext", &text("b"), &any)
                .await
                .map_err(boxed)?;
        }
        "meta-update-previous" => {
            update_metadata(write, Meta::Post, 1, "_ext", &text("b"), &text("a"))
                .await
                .map_err(boxed)?;
        }
        "meta-delete" => {
            delete_metadata(write, Meta::Post, 1, "_ext", &any, false)
                .await
                .map_err(boxed)?;
        }
        "hooks-meta-add" | "hooks-meta-update-new" => {
            let value = text("a");
            let done = match name {
                "hooks-meta-add" => add_metadata(write, Meta::Post, 1, "_ext", &value, false)
                    .await
                    .map(drop),
                _ => update_metadata(write, Meta::Post, 1, "_ext", &value, &any)
                    .await
                    .map(drop),
            };
            done.map_err(boxed)?;
        }
        "hooks-meta-add-unique" => {
            let value = text("b");
            let added = add_metadata(write, Meta::Post, 1, "_ext", &value, true);
            assert!(added.await.map_err(boxed)?.is_none());
        }
        "hooks-meta-update-changed"
        | "hooks-meta-update-unchanged"
        | "hooks-meta-update-previous"
        | "hooks-meta-update-previous-miss"
        | "hooks-meta-update-previous-same"
        | "hooks-meta-update-two-rows" => {
            let (value, previous) = match name {
                "hooks-meta-update-changed" => ("b", None),
                "hooks-meta-update-unchanged" => ("a", None),
                "hooks-meta-update-previous" => ("b", Some("a")),
                "hooks-meta-update-previous-miss" => ("b", Some("zz")),
                "hooks-meta-update-previous-same" => ("a", Some("a")),
                _ => ("c", None),
            };
            let previous = previous.map_or_else(|| any.clone(), text);
            update_metadata(write, Meta::Post, 1, "_ext", &text(value), &previous)
                .await
                .map_err(boxed)?;
        }
        "hooks-meta-delete-key" | "hooks-meta-delete-key-value" | "hooks-meta-delete-missing" => {
            let value = if name == "hooks-meta-delete-key-value" {
                text("b")
            } else {
                any.clone()
            };
            delete_metadata(write, Meta::Post, 1, "_ext", &value, false)
                .await
                .map_err(boxed)?;
        }
        "hooks-meta-delete-row" | "hooks-meta-delete-row-missing" => {
            let id = if name == "hooks-meta-delete-row" {
                state
            } else {
                999_999
            };
            delete_metadata_by_mid(write, Meta::Post, id)
                .await
                .map_err(boxed)?;
        }
        "hooks-meta-update-row" => {
            for (id, key, value) in [
                (state, "_ext", "a"),
                (state, "_ext", "b"),
                (state, "_ext2", "b"),
                (999_999, "_ext", "b"),
            ] {
                update_metadata_by_mid(write, Meta::Post, id, key, text(value))
                    .await
                    .map_err(boxed)?;
            }
        }
        "hooks-comment-meta-row" => {
            update_metadata_by_mid(write, Meta::Comment, state, "_ext", text("b"))
                .await
                .map_err(boxed)?;
            delete_metadata_by_mid(write, Meta::Comment, state)
                .await
                .map_err(boxed)?;
        }
        "hooks-comment-meta" | "hooks-term-meta" | "hooks-user-meta" => {
            let meta = match name {
                "hooks-comment-meta" => Meta::Comment,
                "hooks-term-meta" => Meta::Term,
                _ => Meta::User,
            };
            add_metadata(write, meta, 1, "_ext", &text("a"), false)
                .await
                .map_err(boxed)?;
            for value in ["b", "b"] {
                update_metadata(write, meta, 1, "_ext", &text(value), &any)
                    .await
                    .map_err(boxed)?;
            }
            delete_metadata(write, meta, 1, "_ext", &any, false)
                .await
                .map_err(boxed)?;
        }
        "hooks-transient" | "hooks-site-transient" => {
            let site = name == "hooks-site-transient";
            for value in ["v", "v", "w"] {
                let value = text(value);
                match site {
                    false => set_transient(write, "ext_t", &value, 0).await.map(drop),
                    true => set_site_transient(write, "ext_t", &value, 0)
                        .await
                        .map(drop),
                }
                .map_err(boxed)?;
            }
            for _ in 0..2 {
                match site {
                    false => delete_transient(write, "ext_t").await.map(drop),
                    true => delete_site_transient(write, "ext_t").await.map(drop),
                }
                .map_err(boxed)?;
            }
        }
        "term-meta" | "user-meta" | "comment-meta" => {
            let meta = match name {
                "term-meta" => Meta::Term,
                "user-meta" => Meta::User,
                _ => Meta::Comment,
            };
            for value in ["a", "b"] {
                update_metadata(write, meta, 1, "_ext", &text(value), &any)
                    .await
                    .map_err(boxed)?;
            }
            delete_metadata(write, meta, 1, "_ext", &any, false)
                .await
                .map_err(boxed)?;
        }
        "user-insert-account" => {
            let data = crate::users::UserData {
                user_login: Some(b"oracle-ann".to_vec()),
                display_name: Some(b"Ann".to_vec()),
                first_name: Some(b"Ann".to_vec()),
                last_name: Some(b"O\\'Neil".to_vec()),
                user_pass: Some(b"A pass phrase".to_vec()),
                user_email: Some(b"ann@shop.test".to_vec()),
                role: Some(b"subscriber".to_vec()),
                ..crate::users::UserData::default()
            };
            crate::users::wp_insert_user(write, &data)
                .await
                .map_err(boxed)?;
        }
        "user-update" => {
            let data = crate::users::UserData {
                id: 1,
                display_name: Some(b"Ann <b>Admin</b>".to_vec()),
                first_name: Some(b"Ann".to_vec()),
                user_url: Some(b"example.test/ann".to_vec()),
                description: Some(b"Bio".to_vec()),
                ..crate::users::UserData::default()
            };
            crate::users::wp_update_user(write, &data)
                .await
                .map_err(boxed)?;
        }
        "user-login" => {
            crate::users::update_login(write, 1, b"oracle-admin", || Ok(()))
                .await
                .map_err(boxed)?;
        }
        "option-add" => {
            let value = Value::Array(vec![(Key::String(b"a".to_vec()), Value::Int(1))]);
            add_option(write, "ext_new", &value, None)
                .await
                .map_err(boxed)?;
        }
        "option-update" => {
            update_option(write, "blogdescription", &text("Changed"), None)
                .await
                .map_err(boxed)?;
        }
        "option-delete" => {
            delete_option(write, "ext_new").await.map_err(boxed)?;
        }
        "term-insert-category" => {
            wp_insert_term(write, Taxonomy::Category, b"News", &TermArgs::default())
                .await
                .map_err(boxed)?;
        }
        "term-insert-tag" => {
            wp_insert_term(write, Taxonomy::PostTag, b"Alpha", &TermArgs::default())
                .await
                .map_err(boxed)?;
        }
        "term-insert-punctuation" | "term-insert-zero" => {
            let term: &[u8] = match name {
                "term-insert-zero" => b"0",
                _ => b"!!!",
            };
            wp_insert_term(write, Taxonomy::PostTag, term, &TermArgs::default())
                .await
                .map_err(boxed)?;
        }
        "term-delete-parent" => {
            wp_delete_term(write, Taxonomy::Category, state)
                .await
                .map_err(boxed)?;
        }
        "term-relate" => {
            let [alpha, beta, gamma] = [b"Alpha", &b"Beta"[..], b"Gamma"].map(TermRef::Text);
            let tags = Taxonomy::PostTag;
            wp_set_object_terms(write, 1, &[alpha, beta], tags, true)
                .await
                .map_err(boxed)?;
            wp_insert_term(write, tags, b"Gamma", &TermArgs::default())
                .await
                .map_err(boxed)?;
            wp_set_object_terms(write, 1, &[beta, gamma], tags, false)
                .await
                .map_err(boxed)?;
        }
        "term-update" => {
            let args = TermArgs {
                name: Some(b"General"),
                ..TermArgs::default()
            };
            wp_update_term(write, Taxonomy::Category, 1, &args)
                .await
                .map_err(boxed)?;
        }
        "term-delete" => {
            wp_delete_term(write, Taxonomy::PostTag, state)
                .await
                .map_err(boxed)?;
        }
        "comment-insert" => {
            let comment = NewComment {
                post_id: 1,
                author: b"Ann".to_vec(),
                author_email: b"ann@example.com".to_vec(),
                content: b"Raw".to_vec(),
                comment_type: "review".into(),
                ..NewComment::default()
            };
            insert_comment(write, comments, &comment)
                .await
                .map_err(boxed)?;
        }
        "comment-new" | "comment-preprocess" => {
            let comment = NewComment {
                post_id: 1,
                author: b"Ann O'Neil".to_vec(),
                author_email: b"ann@example.com".to_vec(),
                content: b"Great <b>stuff</b>, it's \"new\"".to_vec(),
                author_ip: b"127.0.0.1".to_vec(),
                agent: b"HyScribe's Test".to_vec(),
                comment_type: "review".into(),
                ..NewComment::default()
            };
            let commenter = Commenter {
                moderate_comments: true,
                manage_options: true,
                unfiltered_html: false,
            };
            let saved = new_comment(write, comments, comment, commenter)
                .await
                .map_err(boxed)?;
            saved.map_err(boxed)?;
        }
        "comment-update" => {
            let edit = CommentEdit {
                id: 1,
                content: Some(b"Changed".to_vec()),
                ..CommentEdit::default()
            };
            update_comment(write, comments, &edit, true)
                .await
                .map_err(boxed)?;
        }
        "comment-update-status" => {
            let edit = CommentEdit {
                id: 1,
                approved: Some("0".into()),
                ..CommentEdit::default()
            };
            update_comment(write, comments, &edit, true)
                .await
                .map_err(boxed)?;
        }
        "comment-hold" => {
            set_comment_status(write, 1, "hold").await.map_err(boxed)?;
        }
        "comment-hold-zero" => {
            set_comment_status(write, 1, "0").await.map_err(boxed)?;
        }
        "comment-approve" => {
            set_comment_status(write, 1, "approve")
                .await
                .map_err(boxed)?;
            set_comment_status(write, 1, "approve")
                .await
                .map_err(boxed)?;
        }
        "comment-unspam" => {
            restore_comment(write, 1).await.map_err(boxed)?;
        }
        "comment-trash" => {
            trash_comment(write, comments, 1).await.map_err(boxed)?;
        }
        "comment-untrash" => {
            untrash_comment(write, 1).await.map_err(boxed)?;
        }
        "comment-spam" => {
            spam_comment(write, comments, 1).await.map_err(boxed)?;
        }
        "comment-delete" | "comment-delete-held" | "comment-delete-spam" => {
            delete_comment(write, comments, 1, true)
                .await
                .map_err(boxed)?;
        }
        name => menu_case(name, write, state).await?,
    }
    Ok(())
}

/// The classic menus' cases of [`act`].
async fn menu_case(
    name: &str,
    write: &mut Write<'_>,
    menu: u64,
) -> Result<(), Box<dyn std::fmt::Debug>> {
    let (ctx, state) = (&admin(), menu);
    match name {
        "menu-create" => {
            wp_update_nav_menu_object(write, 0, b"It\\'s new")
                .await
                .map_err(boxed)?;
        }
        "menu-rename" => {
            wp_update_nav_menu_object(write, state.cast_signed(), b"Renamed")
                .await
                .map_err(boxed)?;
        }
        "menu-item-add" => {
            let items = [(Key::Int(-1), menu_fields(MENU_LINK))];
            wp_save_nav_menu_items(write, ctx, state.cast_signed(), &items)
                .await
                .map_err(boxed)?;
        }
        "menu-item-update" => {
            let fields = menu_fields(
                "menu-item-db-id=1000&menu-item-object-id=1000&menu-item-object=custom&menu-item-parent-id=1000&menu-item-position=3&menu-item-type=custom&menu-item-title=It's changed&menu-item-url=http://example.test/&menu-item-description=&menu-item-attr-title=&menu-item-target=_blank&menu-item-classes=a b!&menu-item-xfn=me <x>",
            );
            let items = [(Key::Int(1000), fields)];
            wp_save_nav_menu_items(write, ctx, state.cast_signed(), &items)
                .await
                .map_err(boxed)?;
        }
        "menu-page-added" => {
            let page = PostArgs {
                post_type: "page".into(),
                title: b"Page".to_vec(),
                status: "publish".into(),
                ..PostArgs::default()
            };
            wp_insert_post(write, ctx, page).await.map_err(boxed)?;
        }
        "menu-delete" => {
            let theme = ("twentytwentyfive", "Twenty Twenty-Five");
            wp_delete_nav_menu(write, ctx, theme, state.cast_signed())
                .await
                .map_err(boxed)?;
        }
        other => panic!("no case {other}"),
    }
    Ok(())
}

/// The auto increment counters PHP's runner sets before each case.
async fn number_from(db: &hyscribe_config::Database, from: u64) {
    use sqlx::Connection as _;
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    for table in [
        "posts",
        "postmeta",
        "comments",
        "commentmeta",
        "terms",
        "term_taxonomy",
        "termmeta",
        "users",
        "usermeta",
    ] {
        let alter = format!("ALTER TABLE wp_{table} AUTO_INCREMENT = {from}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(alter))
            .execute(&mut conn)
            .await
            .unwrap();
    }
}

const GOLDEN: &str = include_str!("../../tests/golden/save-hooks.tsv");

/// The golden's cases, in its order.
fn case_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = Vec::new();
    for line in GOLDEN.lines().filter(|line| !line.starts_with('#')) {
        let name = line.split('\t').next().unwrap();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    // Cases that fire no action the golden records leave no line of their own.
    names.extend([
        "hooks-meta-add-unique",
        "hooks-meta-update-unchanged",
        "hooks-meta-delete-missing",
        "hooks-meta-delete-row-missing",
    ]);
    names
}

/// Every case with each statement budget while the save actions are
/// listened to: each database error on the way fails the write.
#[tokio::test(flavor = "multi_thread")]
async fn save_actions_fail_at_each_step() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    for name in case_names() {
        for budget in 0.. {
            let ctx = admin();
            let mut write = writer.begin().await.unwrap();
            let state = setup(name, &mut write, &ctx).await;
            write.fail_after(budget);
            let recorder = Arc::new(Recorder(Mutex::default(), false, case_answer(name)));
            match act(name, &mut write, (&ctx, state), &recorder).await {
                Ok(()) => break,
                Err(err) => {
                    let err = format!("{err:?}");
                    assert!(err.contains("budget is spent"), "{name}: {err}");
                }
            }
        }
    }
}

/// Every case fires PHP's save actions, in order, with PHP's arguments.
#[tokio::test(flavor = "multi_thread")]
async fn writes_fire_php_s_save_actions() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let mut ours = Vec::new();
    for name in case_names() {
        number_from(&db, 1000).await;
        let ctx = admin();
        let start = ctx.now;
        let recorder = Arc::new(Recorder(
            Mutex::default(),
            name == "comment-preprocess",
            case_answer(name),
        ));
        let mut write = writer.begin().await.unwrap();
        let state = setup(name, &mut write, &ctx).await;
        act(name, &mut write, (&ctx, state), &recorder)
            .await
            .unwrap();
        drop(write);
        let end = crate::now();
        let fired = recorder.0.lock().unwrap().clone();
        // The golden records those only for its `hooks-` cases.
        let wanted = |line: &&String| {
            let hook = line.split('\t').next().unwrap_or_default();
            name.starts_with("hooks-") || !MORE.contains(&hook)
        };
        ours.extend(
            fired
                .iter()
                .filter(wanted)
                .map(|line| format!("{name}\t{}", masked(line, (start, end)))),
        );
    }
    number_from(&db, 1).await;
    let php: Vec<String> = GOLDEN
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(withheld)
        .filter(|line| !line.is_empty())
        .collect();
    let php: Vec<&str> = php.iter().map(String::as_str).collect();
    let ours: Vec<&str> = ours.iter().map(String::as_str).collect();
    assert_same_lines(&php, &ours);
}

/// The first line where the two lists part, and where in it.
fn assert_same_lines(php: &[&str], ours: &[&str]) {
    let at = php.iter().zip(ours).position(|(a, b)| a != b);
    let at = at.unwrap_or(php.len().min(ours.len()));
    if php.len() == ours.len() && at == php.len() {
        return;
    }
    let (a, b) = (
        php.get(at).copied().unwrap_or(""),
        ours.get(at).copied().unwrap_or(""),
    );
    let from = a
        .bytes()
        .zip(b.bytes())
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let near = |line: &str| {
        let chars: String = line
            .chars()
            .skip(from.saturating_sub(150))
            .take(300)
            .collect();
        format!(
            "{}\t{}",
            line.split('\t').take(2).collect::<Vec<_>>().join("\t"),
            chars
        )
    };
    panic!(
        "line {at} differs at {from}\nPHP:      {}\nHyScribe: {}",
        near(a),
        near(b)
    );
}

/// Answers `ext_saved` by writing an option in the firing write, and
/// panics on `ext_panics`.
struct Writing;

impl Dispatch for Writing {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("ext_")
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, hook: &str, _: &[Value]) {
        assert!(firing());
        assert_eq!(hook, "ext_saved", "the callback panics");
        let job: Job = Box::new(|write| {
            Box::pin(async move {
                let one = Value::Int(1);
                crate::options::update_option(write, "ext_saved", &one, None)
                    .await
                    .unwrap();
            })
        });
        assert!(run_in_firing_write(job).is_ok());
    }
}

/// A callback's database work runs in the write that fired its action,
/// which sees it; no other thread is firing.
#[tokio::test(flavor = "multi_thread")]
async fn callbacks_write_in_the_firing_write() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let dispatch: Arc<dyn Dispatch> = Arc::new(Writing);
    hooks::within(Some(dispatch), async {
        do_action(&mut write, "ext_saved", Vec::new());
    })
    .await;
    let saved = get_option(&mut write, "ext_saved").await.unwrap();
    assert_eq!(saved, Value::String(b"1".to_vec()));
    let job: Job = Box::new(|_| Box::pin(async {}));
    assert!(run_in_firing_write(job).is_err());
    assert!(!firing());
}

/// A job sent after the firing write has stopped taking work comes back to
/// the callback instead of being lost.
#[test]
fn a_job_comes_back_when_the_firing_write_has_ended() {
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    drop(receiver);
    let on = Firing::on(sender, Wrote::default());
    let job: Job = Box::new(|_| Box::pin(async {}));
    assert!(run_in_firing_write(job).is_err());
    drop(on);
    assert!(!firing());
}

/// A callback that panics fails the write that fired it.
#[tokio::test(flavor = "multi_thread")]
#[should_panic(expected = "the callback panics")]
async fn a_callback_s_panic_ends_the_write() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let dispatch: Arc<dyn Dispatch> = Arc::new(Writing);
    hooks::within(Some(dispatch), async {
        do_action(&mut write, "ext_panics", Vec::new());
    })
    .await;
}

/// No secret option, secret user meta key, password, key or commenter's
/// address reaches an extension.
#[test]
fn secrets_never_reach_an_extension() {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    for name in [
        "auth_key",
        "nonce_salt",
        "secret_key",
        "recovery_keys",
        "MAILSERVER_PASS",
        "wp_User_Roles",
        "abc_paused_extensions",
    ] {
        for prefix in ["add_option_", "update_option_", "delete_option_"] {
            assert_eq!(redacted(&format!("{prefix}{name}"), vec![text("x")]), None);
        }
        let args = vec![text(name), text("a"), text("b")];
        assert_eq!(redacted("updated_option", args), None);
    }
    let invalid = Value::String(vec![0xff]);
    assert_eq!(redacted("added_option", vec![invalid]), None);
    let meta = |hook: &str, key: &str| {
        redacted(
            hook,
            vec![Value::Int(1), Value::Int(1), text(key), text("x")],
        )
    };
    for key in [
        "session_tokens",
        "_application_passwords",
        "_new_email",
        "wp_capabilities",
        "wp_user_level",
    ] {
        assert_eq!(meta("updated_user_meta", key), None);
    }
    assert!(meta("added_post_meta", "session_tokens").is_some());
    for hook in ["added_post_meta", "updated_post_meta", "deleted_post_meta"] {
        assert_eq!(meta(hook, "_export_data_raw"), None);
        assert_eq!(meta(hook, "_export_file_name"), None);
    }
    // The old post meta actions name the key as the others do, and
    // `add_{$type}_meta` is handed the object first and the key second.
    for hook in ["update_postmeta", "updated_postmeta", "delete_postmeta"] {
        assert_eq!(meta(hook, "_export_data_raw"), None, "{hook}");
        assert!(meta(hook, "_edit_lock").is_some(), "{hook}");
    }
    let adding = |hook: &str, key: &str| redacted(hook, vec![Value::Int(1), text(key), text("x")]);
    assert_eq!(adding("add_user_meta", "session_tokens"), None);
    assert_eq!(adding("add_post_meta", "_export_file_path"), None);
    assert!(adding("add_user_meta", "nickname").is_some());
    // A secret transient is named by the first argument or by the hook.
    for name in ["auth_key", "recovery_keys"] {
        for hook in ["set_transient", "deleted_transient", "set_site_transient"] {
            assert_eq!(redacted(hook, vec![text(name), text("x")]), None);
        }
        for hook in [
            "set_transient_",
            "delete_transient_",
            "delete_site_transient_",
        ] {
            assert_eq!(redacted(&format!("{hook}{name}"), vec![text("x")]), None);
        }
    }
    let invalid = Value::String(vec![0xff]);
    assert_eq!(redacted("set_transient", vec![invalid, text("x")]), None);
    assert!(redacted("set_transient", vec![text("feed"), text("x")]).is_some());
    assert!(redacted("set_transient_feed", vec![text("x")]).is_some());
    assert!(meta("added_post_meta", "_export_file").is_some());
    assert!(meta("added_term_meta", "_export_file_name").is_some());
    assert!(redacted("updated_option", vec![text("blogname")]).is_some());
    let field = |name: &str| (Key::String(name.as_bytes().to_vec()), text("secret"));
    let names = ["user_pass", "user_activation_key", "post_password"];
    let more = [
        "comment_author_email",
        "comment_author_IP",
        "user_email",
        "ID",
    ];
    let mut fields: Vec<_> = names.iter().chain(&more).map(|name| field(name)).collect();
    // A `WP_User` holds its row one level down.
    let data = Value::Object {
        class: b"stdClass".to_vec(),
        properties: fields.clone(),
    };
    fields.push((Key::String(b"data".to_vec()), data));
    let user = Value::Object {
        class: b"WP_User".to_vec(),
        properties: fields.clone(),
    };
    let args = vec![user, Value::Array(fields), text("user_pass")];
    let given = redacted("profile_update", args).unwrap();
    let expected = r#"[{"ID":"secret","data":{"ID":"secret"}},{"ID":"secret","data":{"ID":"secret"}},"user_pass"]"#;
    assert_eq!(json_list(given), expected);
    // A user's roles are never read: the user actions leave them out, and
    // the password a new account is given with them.
    let names = [
        "caps",
        "cap_key",
        "roles",
        "allcaps",
        "role",
        "locale",
        "user_pass",
    ];
    let fields = || vec![Value::Array(names.iter().map(|name| field(name)).collect())];
    for hook in ["profile_update", "user_register"] {
        let given = redacted(hook, fields()).unwrap();
        assert_eq!(json_list(given), r#"[{"locale":"secret"}]"#, "{hook}");
    }
    let names = &names[..6];
    let fields = || vec![Value::Array(names.iter().map(|name| field(name)).collect())];
    for hook in [
        "profile_update",
        "user_register",
        "delete_user",
        "deleted_user",
    ] {
        let given = redacted(hook, fields()).unwrap();
        assert_eq!(json_list(given), r#"[{"locale":"secret"}]"#, "{hook}");
    }
    assert_eq!(redacted("save_post", fields()), Some(fields()));
}

/// A secret option's change and a missing post's trashing fire nothing.
#[tokio::test(flavor = "multi_thread")]
async fn secrets_and_missing_posts_fire_nothing() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let recorder = Arc::new(Recorder::default());
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let ctx = admin();
    hooks::within(Some(dispatch), async {
        let key = Value::String(b"key".to_vec());
        update_option(&mut write, "auth_key", &key, None)
            .await
            .unwrap();
        assert!(!wp_trash_post(&mut write, &ctx, MISSING).await.unwrap());
    })
    .await;
    assert!(recorder.0.lock().unwrap().is_empty());
}

/// On one hook alone: keeps what each call was given after its value and
/// answers with its own value where it has one.
struct Single(&'static str, Option<Value>, Mutex<Vec<Vec<Value>>>);

impl Dispatch for Single {
    fn attached(&self, hook: &str) -> bool {
        hook == self.0
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        self.2.lock().unwrap().push(args.to_vec());
        self.1.clone().unwrap_or(value)
    }

    fn action(&self, _: &str, args: &[Value]) {
        self.2.lock().unwrap().push(args.to_vec());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listener_on_just_the_typed_edit_receives_the_saved_page() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let single = Arc::new(Single("edit_post_page", None, Mutex::default()));
    let ctx = admin();
    let change = |args: &mut PostArgs| {
        args.title = b"Edited page".to_vec();
        args.password = b"secret".to_vec();
    };
    let update = wp_update_post(&mut write, &ctx, 2, &change);
    hooks::within(Some(single.clone()), update).await.unwrap();
    let given = single.2.lock().unwrap();
    assert_eq!(given.len(), 1);
    let [Value::Int(2), Value::Object { class, properties }] = given[0].as_slice() else {
        panic!("{given:?}");
    };
    assert_eq!(class, b"WP_Post");
    assert_eq!(
        lookup(properties, "post_title"),
        Some(&text_value("Edited page"))
    );
    assert_eq!(lookup(properties, "post_password"), None);
}

/// `wp_insert_attachment_data` is handed the file with the rest of
/// `$postarr`, before and after its sanitizing, and none for an update.
#[tokio::test(flavor = "multi_thread")]
async fn an_attachment_s_filter_is_handed_its_file() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let single = Arc::new(Single("wp_insert_attachment_data", None, Mutex::default()));
    let dispatch: Arc<dyn Dispatch> = single.clone();
    let ctx = admin();
    hooks::within(Some(dispatch), async {
        let inserted = wp_insert_attachment(&mut write, &ctx, picture(), "picture.jpg");
        let id = inserted.await.unwrap();
        let change = |args: &mut PostArgs| args.title = b"Changed".to_vec();
        wp_update_post(&mut write, &ctx, id, &change).await.unwrap();
    })
    .await;
    let given = single.2.lock().unwrap();
    let told = |call: usize, arg: usize, name: &str| given[call][arg].get_str(name).cloned();
    assert_eq!(given.len(), 2);
    for arg in [0, 1] {
        assert_eq!(told(0, arg, "file"), Some(text_value("picture.jpg")));
        assert_eq!(told(0, arg, "post_title"), Some(text_value("Picture")));
        assert_eq!(told(1, arg, "file"), Some(Value::Bool(false)));
        assert_eq!(told(1, arg, "post_title"), Some(text_value("Changed")));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pre_trash_can_answer_without_moving_a_post_or_page() {
    let ctx = admin();
    crate::tests::fails_at_each_step(
        async |_| (),
        async |write, ()| {
            let hook = Single("pre_trash_post", Some(Value::Bool(false)), Mutex::default());
            let trash = wp_trash_post(write, &ctx, 1);
            hooks::within(Some(Arc::new(hook)), trash).await.map(drop)
        },
    )
    .await;
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    for (id, answer) in [(1, false), (2, true)] {
        let mut write = writer.begin().await.unwrap();
        let hook = "pre_trash_post";
        let single = Arc::new(Single(hook, Some(Value::Bool(answer)), Mutex::default()));
        let trash = wp_trash_post(&mut write, &ctx, id);
        assert_eq!(
            hooks::within(Some(single.clone()), trash).await.unwrap(),
            answer
        );
        assert_eq!(write.post(id).await.unwrap().unwrap().status, "publish");
        let given = single.2.lock().unwrap();
        let [Value::Object { class, properties }, previous] = given[0].as_slice() else {
            panic!("expected post and status");
        };
        assert_eq!(given.len(), 1);
        assert_eq!(class, b"WP_Post");
        assert_eq!(
            lookup(properties, "ID"),
            Some(&Value::Int(id.cast_signed()))
        );
        assert_eq!(previous, &text_value("publish"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn comments_follow_the_post_in_and_out_of_trash() {
    use hyscribe_testkit::hooks::Recorder;

    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let ctx = admin();
    let mut write = writer.begin().await.unwrap();
    for id in [1, 2] {
        let recorder = Recorder::new(&[], &[]);
        hooks::within(Some(recorder.clone()), async {
            assert!(wp_trash_post(&mut write, &ctx, id).await.unwrap());
            if id == 1 {
                write.set_comments_status(&[1], "spam").await.unwrap();
            }
            assert!(wp_untrash_post(&mut write, &ctx, id, false).await.unwrap());
        })
        .await;
        let fired = recorder.fired();
        let mut seen = Vec::new();
        let post = Value::Int(id.cast_signed());
        for (hook, value, args) in &fired {
            if hook == "pre_trash_post" {
                assert_eq!(value, &Value::Null);
            } else if hook == "trashed_post_comments" {
                let saved = Value::Array(vec![(Key::Int(1), text_value("1"))]);
                assert_eq!(args, &[post.clone(), saved]);
            } else if hook.ends_with("trash_post_comments") || hook == "untrashed_post_comments" {
                assert_eq!(args, std::slice::from_ref(&post));
            } else if !matches!(
                hook.as_str(),
                "wp_trash_post" | "trashed_post" | "untrash_post" | "untrashed_post"
            ) {
                continue;
            }
            seen.push(hook.as_str());
        }
        let mut expected = vec!["pre_trash_post", "wp_trash_post", "trash_post_comments"];
        if id == 1 {
            expected.push("trashed_post_comments");
        }
        expected.extend(["trashed_post", "untrash_post"]);
        if id == 1 {
            expected.extend(["untrash_post_comments", "untrashed_post_comments"]);
        }
        expected.push("untrashed_post");
        assert_eq!(seen, expected);
    }
    // Marked as spam while the post was in the trash, it stays spam.
    assert_eq!(write.post_comments(1).await.unwrap(), [(1, "spam".into())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_runs_after_existing_priority_ten_callbacks_and_before_eleven() {
    struct Undo;

    impl Dispatch for Undo {
        fn attached(&self, hook: &str) -> bool {
            hook == "wp_untrash_post_status"
        }

        fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
            unreachable!()
        }

        fn action(&self, _: &str, _: &[Value]) {}

        fn filtering(
            &self,
            _: &str,
            value: Value,
            args: &[Value],
            core: &mut dyn FnMut(Option<i32>, Value) -> Value,
        ) -> Value {
            assert_eq!(args, &[Value::Int(1), text_value("publish")]);
            assert_eq!(core(Some(10), value), text_value("draft"));
            assert_eq!(core(Some(11), text_value("private")), text_value("publish"));
            core(None, text_value("pending"))
        }
    }

    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let ctx = admin();
    let mut write = writer.begin().await.unwrap();
    assert!(wp_trash_post(&mut write, &ctx, 1).await.unwrap());
    let restore = wp_untrash_post(&mut write, &ctx, 1, true);
    assert!(hooks::within(Some(Arc::new(Undo)), restore).await.unwrap());
    assert_eq!(write.post(1).await.unwrap().unwrap().status, "pending");
}

/// An attachment is restored as `inherit` and a post is not, whatever
/// `wp_untrash_post_status` answers besides the statuses served.
#[tokio::test(flavor = "multi_thread")]
async fn only_an_attachment_is_restored_as_inherit() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let ctx = admin();
    for (attachment, answer, restored) in [
        (true, "ext_unknown", "inherit"),
        (true, "auto-draft", "inherit"),
        (true, "private", "private"),
        (false, "ext_unknown", "draft"),
        (false, "inherit", "draft"),
    ] {
        let mut write = writer.begin().await.unwrap();
        let id = match attachment {
            true => wp_insert_attachment(&mut write, &ctx, picture(), "picture.jpg").await,
            false => Ok(1),
        };
        let id = id.unwrap();
        assert!(wp_trash_post(&mut write, &ctx, id).await.unwrap());
        let answer = Some(text_value(answer));
        let dispatch: Arc<dyn Dispatch> =
            Arc::new(Single("wp_untrash_post_status", answer, Mutex::default()));
        let untrashed = hooks::within(Some(dispatch), async {
            wp_untrash_post(&mut write, &ctx, id, false).await
        });
        assert!(untrashed.await.unwrap());
        let post = write.post(id).await.unwrap().unwrap();
        assert_eq!(post.status, restored);
    }
}

/// A post that leaves a status not counted for one of two that are has its
/// terms counted, and one that moves between the two has not.
#[tokio::test(flavor = "multi_thread")]
async fn terms_are_counted_where_one_status_counts() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let ctx = admin();
    let id = wp_insert_post(&mut write, &ctx, draft()).await.unwrap();
    let recorder = Arc::new(Recorder(
        Mutex::default(),
        false,
        case_answer("post-counted-private"),
    ));
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let mut counted = Vec::new();
    hooks::within(Some(dispatch), async {
        for status in ["private", "publish", "draft"] {
            recorder.0.lock().unwrap().clear();
            let change = |args: &mut PostArgs| args.status = status.into();
            wp_update_post(&mut write, &ctx, id, &change).await.unwrap();
            let fired = recorder.0.lock().unwrap();
            let count = |line: &&String| line.starts_with("update_term_count\t");
            counted.push(fired.iter().filter(count).count());
        }
    })
    .await;
    assert_eq!(counted, [1, 0, 1]);
}

/// An answer that is no array, which PHP dies on, and one longer than a count
/// takes leave `publish`; the longest one taken counts its statuses.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_no_count_takes_counts_published_posts() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let ctx = admin();
    let long = |most: i64| {
        let pending = (0..most).map(|n| (Key::Int(n), text_value("pending")));
        Value::Array(pending.collect())
    };
    for (answer, statuses) in [
        (text_value("pending"), [0, 1]),
        (long(65), [0, 1]),
        (long(64), [1, 1]),
    ] {
        let id = wp_insert_post(&mut write, &ctx, draft()).await.unwrap();
        let answer = Some(("update_post_term_count_statuses", answer));
        let recorder = Arc::new(Recorder(Mutex::default(), false, answer));
        let dispatch: Arc<dyn Dispatch> = recorder.clone();
        let mut counted = Vec::new();
        hooks::within(Some(dispatch), async {
            for status in ["pending", "publish"] {
                recorder.0.lock().unwrap().clear();
                let change = |args: &mut PostArgs| args.status = status.into();
                wp_update_post(&mut write, &ctx, id, &change).await.unwrap();
                let fired = recorder.0.lock().unwrap();
                let count = |line: &&String| line.starts_with("update_term_count\t");
                counted.push(fired.iter().filter(count).count());
            }
        })
        .await;
        assert_eq!(counted, statuses);
    }
}

/// Answers a `sanitize_option_` filter with what it was handed and the
/// option as the firing write holds it, read in that write.
struct Sanitizing;

impl Dispatch for Sanitizing {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("sanitize_option_")
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        assert!(firing());
        let (sender, stored) = std::sync::mpsc::channel();
        let job: Job = Box::new(move |write| {
            Box::pin(async move {
                let stored = get_option(write, "ext_title").await.unwrap();
                sender.send(stored).unwrap();
            })
        });
        assert!(run_in_firing_write(job).is_ok());
        let stored = stored.recv().unwrap().to_php_string();
        let [option, original] = args else {
            panic!("{args:?}");
        };
        let parts = [value.to_php_string(), option.to_php_string()];
        let parts = [&parts[..], &[original.to_php_string(), stored]].concat();
        Value::String(parts.join(&b'|'))
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `sanitize_option()` ends with its `sanitize_option_{$option}` filter,
/// handed the sanitized value, the option and the value given, its
/// callbacks reading in the write; after an error, the stored value is
/// filtered; no secret option reaches it.
#[tokio::test(flavor = "multi_thread")]
async fn sanitize_option_ends_with_its_filter() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    add_option(&mut write, "ext_title", &text("Stored"), None)
        .await
        .unwrap();
    let dispatch: Arc<dyn Dispatch> = Arc::new(Sanitizing);
    let sanitized = hooks::within(Some(dispatch), async {
        let mut sanitized = Vec::new();
        for (option, given) in [
            ("blogname", "a & b"),
            ("siteurl", "nope"),
            ("auth_key", "k"),
            ("wp_user_roles", "roles"),
            ("mailserver_pass", "pass"),
        ] {
            let value = crate::options::sanitize_option(&mut write, option, text(given));
            sanitized.push(value.await.unwrap().value.to_php_string());
        }
        sanitized
    })
    .await;
    let siteurl = get_option(&mut write, "siteurl")
        .await
        .unwrap()
        .to_php_string();
    let siteurl = format!("{}|siteurl|nope|Stored", String::from_utf8_lossy(&siteurl));
    let expected = [
        "a &amp; b|blogname|a & b|Stored",
        &siteurl,
        "k",
        "roles",
        "pass",
    ];
    assert_eq!(sanitized, expected.map(|s| s.as_bytes().to_vec()));
}

#[derive(Default)]
struct OptionHooks {
    seen: Mutex<Vec<String>>,
    change: Mutex<Option<Job>>,
}

impl Dispatch for OptionHooks {
    fn attached(&self, hook: &str) -> bool {
        hook.contains("_option") || matches!(hook, "post_stuck" | "post_unstuck")
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, hook: &str, _: &[Value]) {
        self.seen.lock().unwrap().push(hook.into());
        let job = self.change.lock().unwrap().take();
        if let Some(job) = job {
            assert!(matches!(hook, "add_option" | "update_option"));
            assert!(run_in_firing_write(job).is_ok());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn no_sticky_action_when_a_callback_has_already_stored_the_list() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let hooks = Arc::new(OptionHooks::default());
    for list in ["a:1:{i:0;i:1;}", "a:0:{}"] {
        *hooks.change.lock().unwrap() = Some(Box::new(move |w| {
            Box::pin(async move {
                w.update_option("sticky_posts", list.as_bytes())
                    .await
                    .unwrap();
            })
        }));
        hooks::within(Some(hooks.clone()), async {
            if list == "a:0:{}" {
                unstick_post(&mut write, 1).await.unwrap();
            } else {
                stick_post(&mut write, 1).await.unwrap();
            }
        })
        .await;
        assert_eq!(*hooks.seen.lock().unwrap(), ["update_option"]);
        hooks.seen.lock().unwrap().clear();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn update_option_fires_before_the_database_compares_the_bytes() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let hooks = Arc::new(OptionHooks::default());
    for (name, raw, value) in [
        ("ext_int", "1", Value::Int(1)),
        ("ext_false", "", Value::Bool(false)),
        ("ext_null", "", Value::Null),
        ("category_base", "news/", Value::String(b"news/".to_vec())),
    ] {
        write
            .add_option(name, raw.as_bytes(), "auto")
            .await
            .unwrap();
        let update = update_option(&mut write, name, &value, None);
        assert!(!hooks::within(Some(hooks.clone()), update).await.unwrap());
        assert_eq!(*hooks.seen.lock().unwrap(), ["update_option"]);
        hooks.seen.lock().unwrap().clear();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_option_write_uses_the_row_its_callback_left() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let hooks = Arc::new(OptionHooks::default());
    let name = "ext_saved";
    let value = Value::String(b"new".to_vec());
    let take = || std::mem::take(&mut *hooks.seen.lock().unwrap());
    let change = |job: Job| *hooks.change.lock().unwrap() = Some(job);
    change(Box::new(|w| {
        Box::pin(async move {
            let value = Value::String(b"new".to_vec());
            assert!(add_option(w, "ext_saved", &value, None).await.unwrap());
        })
    }));
    let add = add_option(&mut write, name, &value, None);
    assert!(!hooks::within(Some(hooks.clone()), add).await.unwrap());
    assert_eq!(
        take(),
        [
            "add_option",
            "add_option",
            "add_option_ext_saved",
            "added_option"
        ]
    );

    write.add_option(name, b"old", "auto-off").await.unwrap();
    change(Box::new(|w| {
        Box::pin(async move {
            w.update_option_autoload("ext_saved", b"old", "off")
                .await
                .unwrap();
        })
    }));
    let update = update_option(&mut write, name, &value, None);
    assert!(hooks::within(Some(hooks.clone()), update).await.unwrap());
    assert_eq!(
        take(),
        ["update_option", "update_option_ext_saved", "updated_option"]
    );
    assert_eq!(write.option_autoload(name).await.unwrap().unwrap(), "off");
    assert_eq!(get_option(&mut write, name).await.unwrap(), value);

    write.update_option(name, b"old").await.unwrap();
    change(Box::new(|w| {
        Box::pin(async move {
            let value = Value::String(b"new".to_vec());
            assert!(update_option(w, "ext_saved", &value, None).await.unwrap());
        })
    }));
    let update = update_option(&mut write, name, &value, None);
    assert!(!hooks::within(Some(hooks.clone()), update).await.unwrap());
    assert_eq!(
        take(),
        [
            "update_option",
            "update_option",
            "update_option_ext_saved",
            "updated_option"
        ]
    );

    write.update_option(name, b"old").await.unwrap();
    change(Box::new(|w| {
        Box::pin(async move {
            w.delete_option("ext_saved").await.unwrap();
        })
    }));
    let update = update_option(&mut write, name, &value, None);
    assert!(!hooks::within(Some(hooks.clone()), update).await.unwrap());
    assert_eq!(take(), ["update_option"]);
    assert_eq!(write.option_value(name).await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn add_option_replaces_a_callback_row_when_any_column_differs() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let hooks = Arc::new(OptionHooks::default());
    for (name, bytes, load) in [
        ("EXT_SAVED", "new", "auto"),
        ("ext_saved", "old", "auto"),
        ("ext_saved", "new", "off"),
    ] {
        let mut write = writer.begin().await.unwrap();
        let job: Job = Box::new(move |w| {
            Box::pin(async move {
                w.add_option(name, bytes.as_bytes(), load).await.unwrap();
            })
        });
        *hooks.change.lock().unwrap() = Some(job);
        let value = Value::String(b"new".to_vec());
        let add = add_option(&mut write, "ext_saved", &value, None);
        assert!(hooks::within(Some(hooks.clone()), add).await.unwrap());
        assert_eq!(
            std::mem::take(&mut *hooks.seen.lock().unwrap()),
            ["add_option", "add_option_ext_saved", "added_option"]
        );
        assert_eq!(
            write.option_for_update("ext_saved").await.unwrap(),
            Some(("ext_saved".into(), b"new".to_vec(), "auto".into()))
        );
    }
}

/// Runs callbacks at priorities 9, 10 and 20 around core's priority-10
/// work on `hook`, each counting linked menu items of `object` in the
/// firing write; for `delete_term`, also checks `delete_category`.
struct MenuHooks {
    hook: &'static str,
    object: u64,
    taxonomy: Option<&'static str>,
    seen: Mutex<Vec<(String, i32, usize)>>,
}

impl MenuHooks {
    fn new(hook: &'static str, object: u64, taxonomy: Option<&'static str>) -> Arc<MenuHooks> {
        Arc::new(MenuHooks {
            hook,
            object,
            taxonomy,
            seen: Mutex::new(Vec::new()),
        })
    }

    fn check(&self, hook: &str, priority: i32) {
        let (object, taxonomy) = (self.object, self.taxonomy);
        let (sender, found) = std::sync::mpsc::channel();
        let job: Job = Box::new(move |write| {
            Box::pin(async move {
                let items = write.linked_menu_items(object, taxonomy).await.unwrap();
                sender.send(items.len()).unwrap();
            })
        });
        assert!(run_in_firing_write(job).is_ok());
        let count = found.recv().unwrap();
        self.seen
            .lock()
            .unwrap()
            .push((hook.to_string(), priority, count));
    }

    fn take(&self) -> Vec<(String, i32, usize)> {
        self.seen.lock().unwrap().clone()
    }
}

impl Dispatch for MenuHooks {
    fn attached(&self, hook: &str) -> bool {
        hook == self.hook || (self.hook == "delete_term" && hook == "delete_category")
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, hook: &str, _: &[Value]) {
        self.check(hook, 5);
    }

    fn acting(&self, hook: &str, args: &[Value], core: &mut dyn FnMut(Option<i32>)) {
        let target = match hook {
            "transition_post_status" => match args.get(2) {
                Some(Value::Object { properties, .. }) => lookup(properties, "ID"),
                _ => None,
            },
            _ => args.first(),
        };
        if target.map(Value::to_int) != Some(self.object.cast_signed()) {
            core(None);
            return;
        }
        for priority in [9, 10, 20] {
            core(Some(priority));
            self.check(hook, priority);
        }
        core(None);
    }
}

/// Core's menu side effects on `transition_post_status`, `delete_post` and
/// `delete_term` run at priority 10: after lower-priority extension
/// callbacks and before priority-10 and later callbacks (and before
/// `delete_{$taxonomy}`).
#[tokio::test(flavor = "multi_thread")]
async fn menu_side_effects_run_at_priority_ten() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let ctx = admin();
    let main = menu(&mut write).await;
    let options = format!("a:1:{{s:8:\"auto_add\";a:1:{{i:0;i:{main};}}}}");
    let options = hyscribe_phpser::unserialize(options.as_bytes()).unwrap();
    let opt = "nav_menu_options";
    update_option(&mut write, opt, &options, None)
        .await
        .unwrap();
    let draft_page = PostArgs {
        post_type: "page".into(),
        title: b"Auto Page".to_vec(),
        status: "draft".into(),
        ..PostArgs::default()
    };
    let page = wp_insert_post(&mut write, &ctx, draft_page).await.unwrap();

    let added = MenuHooks::new("transition_post_status", page, None);
    let dispatch: Arc<dyn Dispatch> = added.clone();
    hooks::within(Some(dispatch), async {
        wp_publish_post(&mut write, &ctx, page, None).await.unwrap();
    })
    .await;
    assert_eq!(
        added.take(),
        [
            ("transition_post_status".into(), 9, 0),
            ("transition_post_status".into(), 10, 1),
            ("transition_post_status".into(), 20, 1),
        ]
    );

    let deleted_post = MenuHooks::new("delete_post", page, None);
    let dispatch: Arc<dyn Dispatch> = deleted_post.clone();
    hooks::within(Some(dispatch), async {
        wp_delete_post(&mut write, &ctx, page, true).await.unwrap();
    })
    .await;
    assert_eq!(
        deleted_post.take(),
        [
            ("delete_post".into(), 9, 1),
            ("delete_post".into(), 10, 0),
            ("delete_post".into(), 20, 0),
        ]
    );

    let (cat, none) = (Taxonomy::Category, TermArgs::default());
    let category = wp_insert_term(&mut write, cat, b"Menu Cat", &none)
        .await
        .unwrap()
        .term_id;
    let item = MenuItem {
        object_id: Value::Int(category.cast_signed()),
        object: b"category".to_vec(),
        kind: b"taxonomy".to_vec(),
        publish: true,
        ..MenuItem::default()
    };
    let at = (main.cast_signed(), 0);
    wp_update_nav_menu_item(&mut write, &ctx, at, &item)
        .await
        .unwrap();
    let deleted_term = MenuHooks::new("delete_term", category, Some("category"));
    let dispatch: Arc<dyn Dispatch> = deleted_term.clone();
    hooks::within(Some(dispatch), async {
        wp_delete_term(&mut write, cat, category).await.unwrap();
    })
    .await;
    assert_eq!(
        deleted_term.take(),
        [
            ("delete_term".into(), 9, 1),
            ("delete_term".into(), 10, 0),
            ("delete_term".into(), 20, 0),
            ("delete_category".into(), 5, 0),
        ]
    );
}

/// Core step used by [`do_action_at`]'s own tests so one instantiation takes
/// every branch (unattached, attached and panicking callback).
async fn step(write: &mut Write<'_>) -> Result<(), crate::Error> {
    if write.option_value("ext_fail").await?.is_some() {
        return Err(crate::Error::Refused("stop"));
    }
    Ok(())
}

/// A core error in [`do_action_at`] comes back even when an extension is
/// attached to the hook.
#[tokio::test(flavor = "multi_thread")]
async fn do_action_at_returns_core_s_error() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    let ok = do_action_at(w, "unattached", Vec::new, 10, step).await;
    assert!(ok.is_ok());
    add_option(w, "ext_fail", &Value::Int(1), None)
        .await
        .unwrap();
    let dispatch: Arc<dyn Dispatch> = Arc::new(Recorder::default());
    let err = hooks::within(Some(dispatch), async {
        do_action_at(w, "delete_post", Vec::new, 10, step).await
    })
    .await;
    assert!(matches!(err, Err(crate::Error::Refused("stop"))));
}

/// A secret option's action fires nothing, yet its core steps still run in
/// order and an error of the first stops the second.
#[tokio::test(flavor = "multi_thread")]
async fn a_withheld_action_still_runs_both_core_steps() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    let recorder = Arc::new(Recorder::default());
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let hook = "update_option_auth_key";
    let mark = |name: &'static str| {
        async move |w: &mut Write<'_>| add_option(w, name, &Value::Int(1), None).await.map(drop)
    };
    hooks::within(Some(dispatch), async {
        // The second step finds what the first left, so it ran after it.
        let after = async |w: &mut Write<'_>| match w.option_value("ext_one").await? {
            Some(_) => Ok(()),
            None => Err(crate::Error::Refused("the first step did not run first")),
        };
        do_action_around(w, hook, Vec::new, (5, mark("ext_one")), (10, after))
            .await
            .unwrap();
        assert!(w.option_value("ext_one").await.unwrap().is_some());
        add_option(w, "ext_fail", &Value::Int(1), None)
            .await
            .unwrap();
        let stopped = do_action_around(w, hook, Vec::new, (5, step), (10, mark("ext_two"))).await;
        assert!(matches!(stopped, Err(crate::Error::Refused("stop"))));
        assert!(w.option_value("ext_two").await.unwrap().is_none());
    })
    .await;
    let seen = recorder.0.lock().unwrap();
    assert!(
        seen.iter().all(|line| !line.contains("auth_key")),
        "{seen:?}"
    );
}

/// A callback that panics in [`do_action_at`] before core runs ends the write.
#[tokio::test(flavor = "multi_thread")]
#[should_panic(expected = "the callback panics")]
async fn a_callback_s_panic_in_do_action_at_ends_the_write() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    let dispatch: Arc<dyn Dispatch> = Arc::new(Writing);
    hooks::within(Some(dispatch), async {
        let _ = do_action_at(w, "ext_panics", Vec::new, 10, step).await;
    })
    .await;
}

/// Callbacks at priorities 3 and 7 around a core step at 5 and one at 10.
#[derive(Default)]
struct Staged(Arc<std::sync::Mutex<Vec<&'static str>>>);

impl Staged {
    fn log(&self, line: &'static str) {
        self.0.lock().unwrap().push(line);
    }
}

impl Dispatch for Staged {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn acting(&self, _: &str, _: &[Value], core: &mut dyn FnMut(Option<i32>)) {
        core(Some(3));
        self.log("callback 3");
        core(Some(7));
        self.log("callback 7");
        core(None);
    }
}

/// A core callback at each of two priorities runs between the extensions'
/// callbacks, in order; one that fails keeps the later one from running and
/// is the action's error once the callbacks are done.
#[tokio::test(flavor = "multi_thread")]
async fn do_action_around_runs_core_between_the_callbacks() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    for fails in [false, true] {
        let staged = Arc::new(Staged::default());
        let log = staged.0.clone();
        let dispatch: Arc<dyn Dispatch> = staged;
        let ran = hooks::within(Some(dispatch), async {
            let note = |line: &'static str| log.lock().unwrap().push(line);
            do_action_around(
                w,
                "transition_post_status",
                Vec::new,
                (5, async |_| {
                    note("core 5");
                    match fails {
                        true => Err(crate::Error::Refused("stop")),
                        false => Ok(()),
                    }
                }),
                (10, async |_| {
                    note("core 10");
                    Ok(())
                }),
            )
            .await
        })
        .await;
        let seen = log.lock().unwrap().clone();
        if fails {
            assert!(matches!(ran, Err(crate::Error::Refused("stop"))));
            assert_eq!(seen, ["callback 3", "core 5", "callback 7"]);
        } else {
            assert!(ran.is_ok());
            assert_eq!(seen, ["callback 3", "core 5", "callback 7", "core 10"]);
        }
    }
}

/// Callbacks that panic after the first core step has run.
struct PanicsBetween;

impl Dispatch for PanicsBetween {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn acting(&self, _: &str, _: &[Value], core: &mut dyn FnMut(Option<i32>)) {
        core(Some(7));
        panic!("the callbacks end between the core steps");
    }
}

/// A callback that panics between the two core steps keeps the second from
/// running and ends the write.
#[tokio::test(flavor = "multi_thread")]
#[should_panic(expected = "the callbacks end between the core steps")]
async fn a_panic_between_the_core_steps_ends_the_write() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let dispatch: Arc<dyn Dispatch> = Arc::new(PanicsBetween);
    hooks::within(Some(dispatch), async {
        let _ = do_action_around(
            &mut write,
            "transition_post_status",
            Vec::new,
            (5, async |_| Ok(())),
            (10, async |_| {
                unreachable!("the second step runs after the panic")
            }),
        )
        .await;
    })
    .await;
}

/// Callbacks that panic after both core steps have run.
struct PanicsAfter;

impl Dispatch for PanicsAfter {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn acting(&self, _: &str, _: &[Value], core: &mut dyn FnMut(Option<i32>)) {
        core(None);
        panic!("the callbacks end after the core steps");
    }
}

/// A callback that panics after core's steps ends the write.
#[tokio::test(flavor = "multi_thread")]
#[should_panic(expected = "the callbacks end after the core steps")]
async fn a_panic_after_the_core_steps_ends_the_write() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let dispatch: Arc<dyn Dispatch> = Arc::new(PanicsAfter);
    hooks::within(Some(dispatch), async {
        let _ = do_action_at(&mut write, "transition_post_status", Vec::new, 10, step).await;
    })
    .await;
}

/// With no extension on the hook, both core callbacks still run in order.
#[tokio::test(flavor = "multi_thread")]
async fn do_action_around_runs_both_without_callbacks() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let ran = std::sync::Mutex::new(Vec::new());
    let both = do_action_around(
        &mut write,
        "unattached",
        Vec::new,
        (5, async |_| {
            ran.lock().unwrap().push(5);
            Ok(())
        }),
        (10, async |_| {
            ran.lock().unwrap().push(10);
            Err(crate::Error::Refused("stop"))
        }),
    )
    .await;
    assert!(matches!(both, Err(crate::Error::Refused("stop"))));
    assert_eq!(*ran.lock().unwrap(), [5, 10]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_approval_notice_runs_after_existing_priority_ten_callbacks() {
    use crate::comments::{Moderation, moderate};

    #[derive(Default)]
    struct Approval(Mutex<Vec<String>>);

    impl Dispatch for Approval {
        fn attached(&self, hook: &str) -> bool {
            matches!(
                hook,
                "wp_set_comment_status" | "transition_comment_status" | "edit_post_post"
            )
        }

        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }

        fn action(&self, hook: &str, _: &[Value]) {
            self.0.lock().unwrap().push(hook.into());
        }

        fn action_between(&self, hook: &str, args: &[Value], range: (i32, i32)) {
            assert_eq!(hook, "wp_set_comment_status");
            assert_eq!(args, [text_value("1"), text_value("1")]);
            self.0.lock().unwrap().push(format!("{range:?}"));
        }
    }

    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    assert!(set_comment_status(&mut write, 1, "hold").await.unwrap());
    let seen = Arc::new(Approval::default());
    let notice = async |w: &mut Write<'_>, id| {
        assert_eq!(w.comment(id).await?.unwrap().approved, "1");
        seen.0.lock().unwrap().push("notice".into());
        Ok(())
    };
    hooks::within(Some(seen.clone()), async {
        for changed in [true, false] {
            let approved = moderate(&mut write, 1, Moderation::Status("1"), notice).await;
            assert_eq!(approved.unwrap(), changed);
        }
    })
    .await;
    assert_eq!(
        *seen.0.lock().unwrap(),
        [
            "(-2147483648, 10)",
            "notice",
            "(11, 2147483647)",
            "transition_comment_status",
            "edit_post_post",
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_fires_the_pre_write_actions_with_its_json() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let ctx = admin();
    let recorder = Arc::new(Recorder::default());
    let id = hooks::within(Some(recorder.clone()), async {
        use crate::posts::changeset;
        let id = changeset::insert(&mut write, &ctx, "draft", ("uuid", b"Draft", b"{}"))
            .await
            .unwrap();
        changeset::update(&mut write, &ctx, id, None, (b"", br#"{"title":"A"}"#))
            .await
            .unwrap();
        id
    })
    .await;
    let actions = recorder.0.lock().unwrap();
    assert_eq!(actions.len(), 2);
    assert!(actions[0].starts_with("pre_post_insert\t[{"));
    assert!(actions[0].contains(r#""post_content":"{}""#));
    assert!(actions[1].starts_with(&format!("pre_post_update\t[{id},{{")));
    assert!(actions[1].contains(r#""post_content":"{\"title\":\"A\"}""#));
}

/// Counts what `did_action()` is told of hooks nobody hooks.
#[derive(Default)]
struct Told(Arc<std::sync::Mutex<Vec<String>>>);

impl Dispatch for Told {
    fn attached(&self, hook: &str) -> bool {
        hook == "hooked"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn counted(&self, hook: &str, _: &[Value]) {
        self.0.lock().unwrap().push(hook.to_string());
    }
}

/// An action nobody hooks counts for `did_action()` all the same, whichever
/// way core fires it, and one somebody hooks is counted by its callbacks.
#[tokio::test(flavor = "multi_thread")]
async fn actions_nobody_hooks_are_counted() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    let told = Arc::new(Told::default());
    let log = told.0.clone();
    let dispatch: Arc<dyn Dispatch> = told;
    hooks::within(Some(dispatch), async {
        do_action(w, "plain", Vec::new());
        do_action(w, "hooked", Vec::new());
        do_action_at(w, "at", Vec::new, 10, step).await.unwrap();
        hooks::do_action_among("among", &[], Vec::new());
        let printed = hooks::do_action_printing("printing", &[], Vec::new());
        assert!(printed.is_empty());
    })
    .await;
    assert_eq!(*log.lock().unwrap(), ["plain", "at", "among", "printing"]);
}

/// Counts the actions no callback is attached to, as `did_action()` does.
struct Counting(std::sync::Mutex<Vec<(String, Vec<Value>)>>);

impl Dispatch for Counting {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn counted(&self, hook: &str, args: &[Value]) {
        self.0
            .lock()
            .unwrap()
            .push((hook.to_string(), args.to_vec()));
    }
}

/// An action with core callbacks, fired in parts with no extension on it,
/// counts once: in the part that starts at the lowest priority.
#[tokio::test(flavor = "multi_thread")]
async fn a_split_action_with_no_callback_counts_in_its_first_part() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let counting = Arc::new(Counting(std::sync::Mutex::new(Vec::new())));
    let dispatch: Arc<dyn Dispatch> = counting.clone();
    hooks::within(Some(dispatch), async {
        crate::actions::do_action_between(
            &mut write,
            "ext_split",
            vec![Value::Int(1)],
            (i32::MIN, 9),
        );
        crate::actions::do_action_between(
            &mut write,
            "ext_split",
            vec![Value::Int(2)],
            (10, i32::MAX),
        );
    })
    .await;
    assert_eq!(
        *counting.0.lock().unwrap(),
        [("ext_split".to_string(), vec![Value::Int(1)])]
    );
}

/// An extension widget's `update()` runs inside the write's action and
/// answers what the dispatcher answered.
#[tokio::test(flavor = "multi_thread")]
async fn widget_updates_run_inside_an_action() {
    struct Updating;
    impl Dispatch for Updating {
        fn attached(&self, _: &str) -> bool {
            false
        }
        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }
        fn action(&self, _: &str, _: &[Value]) {}
        fn update_widget(&self, id_base: &str, [new, old]: [Value; 2]) -> Option<Value> {
            (id_base == "ext_widget")
                .then_some(Value::Array(vec![(Key::Int(0), new), (Key::Int(1), old)]))
        }
    }
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let dispatch: Arc<dyn Dispatch> = Arc::new(Updating);
    hooks::within(Some(dispatch), async {
        let pair = [Value::Int(2), Value::Int(1)];
        let kept = crate::actions::update_widget(&mut write, "ext_widget", pair.clone());
        assert_eq!(
            kept,
            Some(Value::Array(vec![
                (Key::Int(0), Value::Int(2)),
                (Key::Int(1), Value::Int(1)),
            ]))
        );
        assert_eq!(
            crate::actions::update_widget(&mut write, "other", pair),
            None
        );
    })
    .await;
}

#[test]
fn a_request_s_title_is_an_address_in_both_post_actions() {
    let field = |name: &str, value| (Key::String(name.as_bytes().to_vec()), text_value(value));
    let post = |properties| Value::Object {
        class: b"WP_Post".to_vec(),
        properties,
    };
    for kind in ["user_request", "post"] {
        let mut row = vec![
            field("post_type", kind),
            field("post_status", "request-pending"),
        ];
        let mut kept = row.clone();
        row.push(field("post_title", "person@example.test"));
        if kind == "post" {
            kept.clone_from(&row);
        }
        row.push(field("post_password", "hash"));
        assert_eq!(
            redacted("pre_post_insert", vec![Value::Array(row.clone())]),
            Some(vec![Value::Array(kept.clone())])
        );
        assert_eq!(
            redacted("save_post", vec![Value::Int(2), post(row)]),
            Some(vec![Value::Int(2), post(kept)])
        );
    }
}
