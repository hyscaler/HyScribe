// SPDX-License-Identifier: AGPL-3.0-or-later

//! The global post an extension's callbacks find while the REST API prepares
//! a post, as PHP's `prepare_item_for_response()` sets it first.

use std::sync::{Arc, Mutex};

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_render::global::global;

use super::*;

const HOOKS: [&str; 12] = [
    "get_the_guid",
    "the_title",
    "the_content",
    "excerpt_length",
    "excerpt_more",
    "rest_prepare_post",
    "rest_prepare_page",
    "rest_prepare_attachment",
    "rest_prepare_revision",
    "rest_prepare_autosave",
    "rest_prepare_nav_menu_item",
    "preview_post_link",
];

/// What each hook of [`HOOKS`] found published when it ran: the global post
/// and whether it was in the loop.
#[derive(Default)]
struct Asked(Mutex<Vec<(String, Option<u64>, bool)>>);

impl Dispatch for Asked {
    fn attached(&self, hook: &str) -> bool {
        HOOKS.contains(&hook)
    }

    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        let found = global().map(|global| (global.post, global.in_the_loop));
        let (post, looping) = found.unwrap_or((None, false));
        self.0.lock().unwrap().push((hook.into(), post, looping));
        match hook {
            "excerpt_length" => Value::Int(2),
            _ => value,
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// Posts of 8101 on: two posts, a page with a query loop, an attachment, a
/// revision and an autosave of the first post, and a menu item.
fn content() -> &'static Content {
    let row = |id: u32, content: &str, title: &str, parent: u32, name: &str, kind: &str| {
        let date = format!("2026-12-{:02}", id - 8100);
        let (status, kind) = match kind {
            "autosave" | "revision" => ("inherit", "revision"),
            "attachment" => ("inherit", "attachment"),
            kind => ("publish", kind),
        };
        let mime = if kind == "attachment" {
            "text/plain"
        } else {
            ""
        };
        format!(
            "INSERT INTO `wp_posts` VALUES ({id},1,'{date} 10:00:00','{date} 10:00:00','{content}','{title}','','{status}','closed','closed','','{name}','','','{date} 10:00:00','{date} 10:00:00','',{parent},'http://127.0.0.1:8081/?p={id}',0,'{kind}','{mime}',0);\n"
        )
    };
    let query = r#"<!-- wp:query {"queryId":0,"query":{"perPage":2,"pages":0,"offset":0,"postType":"post","order":"desc","orderBy":"date","author":"","search":"","sticky":"","inherit":false}} -->\n<div class="wp-block-query"><!-- wp:post-template -->\n<!-- wp:post-title /-->\n<!-- /wp:post-template --></div>\n<!-- /wp:query -->\n\n<!-- wp:post-title /-->"#;
    let mut sql = String::new();
    sql.push_str(&row(
        8101,
        "One two three four five six",
        "Alpha",
        0,
        "alpha",
        "post",
    ));
    sql.push_str(&row(
        8102,
        "Eight nine ten eleven twelve",
        "Beta",
        0,
        "beta",
        "post",
    ));
    sql.push_str(&row(8110, query, "Looping", 0, "looping", "page"));
    sql.push_str(&row(
        8103,
        "Revised words",
        "Alpha",
        8101,
        "8101-revision-v1",
        "revision",
    ));
    sql.push_str(&row(
        8104,
        "Saved words",
        "Alpha",
        8101,
        "8101-autosave-v1",
        "autosave",
    ));
    sql.push_str(&row(
        8105,
        "Gamma delta epsilon zeta",
        "Gamma",
        0,
        "gamma",
        "attachment",
    ));
    sql.push_str(&row(8106, "", "", 0, "8106", "nav_menu_item"));
    sql.push_str(
        "INSERT INTO `wp_postmeta` VALUES (81051,8105,'_wp_attached_file','2026/12/gamma.txt'),\
         (81061,8106,'_menu_item_type','post_type'),(81062,8106,'_menu_item_object','post'),\
         (81063,8106,'_menu_item_object_id','8101');\n",
    );
    static CONTENT: std::sync::OnceLock<Content> = std::sync::OnceLock::new();
    CONTENT.get_or_init(|| content::default_install_with(&sql))
}

/// What `target`'s hooks found as `who`, with the answer's status.
fn asked(who: &str, target: &str) -> (u16, Vec<(String, Option<u64>, bool)>) {
    let hooks = Arc::new(Asked::default());
    let dispatch: Arc<dyn Dispatch> = hooks.clone();
    let served = scoped(&dispatch, || get(content(), who, target));
    assert!(global().is_none(), "{target}");
    let seen = hooks.0.lock().unwrap().clone();
    (served.status, seen)
}

/// The posts `hook` found published, in order, a run of one post once (the
/// content is rendered again for an excerpt).
fn posts(seen: &[(String, Option<u64>, bool)], hook: &str) -> Vec<Option<u64>> {
    let named = seen.iter().filter(|(name, ..)| name == hook);
    let mut found: Vec<_> = named.map(|(_, post, _)| *post).collect();
    found.dedup();
    found
}

/// Every filter of a post's answer runs with the post the global one,
/// outside the loop, and nothing stays published after.
#[test]
fn a_post_is_the_global_post_while_it_is_prepared() {
    let target = "/?rest_route=/wp/v2/posts/8101&_fields=guid,title,content,excerpt";
    let (status, seen) = asked("administrator", target);
    assert_eq!(status, 200);
    let ran = |hook: &str| posts(&seen, hook);
    for hook in [
        "get_the_guid",
        "the_title",
        "the_content",
        "excerpt_length",
        "excerpt_more",
        "rest_prepare_post",
    ] {
        assert_eq!(ran(hook), [Some(8101)], "{hook}");
    }
    assert!(seen.iter().all(|(_, _, looping)| !looping), "{seen:?}");
}

/// Each post of a collection is the global one for its own filters, one
/// after the other, and a page and an attachment are as a post is.
#[test]
fn each_post_of_a_collection_is_prepared_as_the_global_one() {
    let target = "/?rest_route=/wp/v2/posts&include=8102,8101&orderby=include&_fields=id,excerpt";
    let (status, seen) = asked("administrator", target);
    assert_eq!(status, 200);
    assert_eq!(posts(&seen, "rest_prepare_post"), [Some(8102), Some(8101)]);
    assert_eq!(posts(&seen, "excerpt_more"), [Some(8102), Some(8101)]);
    let target = "/?rest_route=/wp/v2/pages/8110&_fields=id";
    let (_, seen) = asked("administrator", target);
    assert_eq!(posts(&seen, "rest_prepare_page"), [Some(8110)]);
    let target = "/?rest_route=/wp/v2/media/8105&_fields=description,caption";
    let (status, seen) = asked("administrator", target);
    assert_eq!(status, 200);
    assert_eq!(posts(&seen, "the_content"), [Some(8105)]);
    assert_eq!(posts(&seen, "excerpt_more"), [Some(8105)]);
    assert_eq!(posts(&seen, "rest_prepare_attachment"), [Some(8105)]);
}

/// A HEAD request prepares nothing but applies the filter of the type with
/// the post the global one, as PHP does.
#[test]
fn a_head_request_is_filtered_with_the_global_post() {
    let hooks = Arc::new(Asked::default());
    let dispatch: Arc<dyn Dispatch> = hooks.clone();
    let case = RestCase {
        who: "administrator".into(),
        method: "HEAD".into(),
        target: "/?rest_route=/wp/v2/posts/8101".into(),
        flags: String::new(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    let served = scoped(&dispatch, || serve_over(content(), &case));
    assert_eq!(served.status, 200);
    let seen = hooks.0.lock().unwrap().clone();
    assert_eq!(posts(&seen, "rest_prepare_post"), [Some(8101)]);
    assert_eq!(seen.len(), 1);
}

/// A query loop in a post's content has its own posts the global one, and
/// the post being prepared is the global one again after it.
#[test]
fn a_query_loop_puts_the_outer_post_back() {
    let target = "/?rest_route=/wp/v2/pages/8110&_fields=content";
    let (status, seen) = asked("administrator", target);
    assert_eq!(status, 200);
    assert_eq!(
        posts(&seen, "the_title"),
        [Some(8102), Some(8101), Some(8110)]
    );
    assert_eq!(posts(&seen, "the_content"), [Some(8110)]);
    assert_eq!(posts(&seen, "rest_prepare_page"), [Some(8110)]);
}

/// A revision is the global post for the filter of revisions, and an
/// autosave's filter runs after the previous global post is back, as does
/// the filter of its preview link.
#[test]
fn a_revision_is_the_global_post_until_the_autosave_filter() {
    let target = "/?rest_route=/wp/v2/posts/8101/revisions/8103";
    let (status, seen) = asked("administrator", target);
    assert_eq!(status, 200);
    assert_eq!(posts(&seen, "rest_prepare_revision"), [Some(8103)]);
    assert_eq!(posts(&seen, "get_the_guid"), [Some(8103)]);
    assert_eq!(
        posts(&seen, "rest_prepare_autosave"),
        Vec::<Option<u64>>::new()
    );
    let target = "/?rest_route=/wp/v2/posts/8101/autosaves/8104&context=edit";
    let (status, seen) = asked("administrator", target);
    assert_eq!(status, 200);
    assert_eq!(posts(&seen, "rest_prepare_revision"), [Some(8104)]);
    assert_eq!(posts(&seen, "rest_prepare_autosave"), [None]);
    assert_eq!(posts(&seen, "preview_post_link"), [None]);
    let (status, seen) = asked("administrator", "/?rest_route=/wp/v2/posts/8101/revisions");
    assert_eq!(status, 200);
    let both = [Some(8104), Some(8103)];
    assert_eq!(posts(&seen, "rest_prepare_revision"), both);
}

/// A menu item's controller sets no global post, as PHP's sets none.
#[test]
fn a_menu_item_is_prepared_without_a_global_post() {
    let (status, seen) = asked("administrator", "/?rest_route=/wp/v2/menu-items/8106");
    assert_eq!(status, 200);
    assert_eq!(posts(&seen, "rest_prepare_nav_menu_item"), [None]);
}

/// The content ability sets each post up as the global one, as the REST
/// controller does, for the filters of its title, excerpt and content.
#[test]
fn the_content_ability_sets_each_post_up() {
    let target = "/?rest_route=/wp-abilities/v1/abilities/core/content-query/run\
        &input[where][type]=post&input[fields][]=title&input[fields][]=content\
        &input[fields][]=excerpt";
    let (status, seen) = asked("administrator", target);
    assert_eq!(status, 200);
    let titled = posts(&seen, "the_title");
    assert!(titled.len() >= 3, "{seen:?}");
    assert!(titled.iter().all(Option::is_some), "{seen:?}");
    assert_eq!(titled, posts(&seen, "the_content"));
}

/// A post the requester may not read is not prepared, so no filter runs for
/// it.
#[test]
fn an_unreadable_post_runs_no_filter() {
    let (status, seen) = asked("visitor", "/?rest_route=/wp/v2/pages/8110&context=edit");
    assert_eq!(status, 401);
    assert!(seen.is_empty(), "{seen:?}");
}
