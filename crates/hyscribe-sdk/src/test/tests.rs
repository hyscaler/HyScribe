// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Every call of the SDK against the test host, through a small test
//! plugin and theme built natively, as a port's own tests are.

use alloc::format;
use alloc::string::ToString;
use alloc::vec;

use super::*;
use crate::admin::{self, Page, Piece};
use crate::ajax;
use crate::assets::{self, Asset, AssetKind};
use crate::attachments::{self, Size};
use crate::customize::{self, CustomizeKind};
use crate::headers;
use crate::mail::{self, Message};
use crate::query::{self, Query};
use crate::theme::{self, TemplateFile};
use crate::{
    SdkError, auth, blocks, clock, comments, constants, content, context, cron, dates, db, files,
    format, hooks, http, i18n, meta, options, post_content, posts, random, reads, rest, rewrite,
    roles, shortcodes, site, superglobals, template, terms, transients, uploads, urls,
    user_options, users, widgets,
};

crate::callbacks! {
    enum Cb {
        Append => append,
        Count => count,
        Nested => nested,
        Seen => seen,
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn append(args: Vec<Value>) -> Result<Value, String> {
    let first = args.first().and_then(Value::text).unwrap_or_default();
    Ok(text(&format!("{first}+demo")))
}

fn count(args: Vec<Value>) -> Result<Value, String> {
    Ok(Value::Int(args.len() as i64))
}

/// Fires `demo_inner` from inside a callback, as a port fires its own hooks.
fn nested(args: Vec<Value>) -> Result<Value, String> {
    let first = args.into_iter().next().unwrap_or(Value::Null);
    Ok(hooks::filter::<Demo>("demo_inner", first, &[]))
}

fn seen(_: Vec<Value>) -> Result<Value, String> {
    Err(hooks::current().unwrap_or_default())
}

/// The test plugin, and the test theme.
struct Demo;

impl Plugin for Demo {
    fn init() -> Result<(), String> {
        let why = |e: SdkError| format!("{e:?}");
        hooks::on_filter("the_content", Cb::Append, 10, 1).map_err(why)?;
        hooks::on_filter("demo_count", Cb::Count, 10, 2).map_err(why)?;
        hooks::on_filter("demo_outer", Cb::Nested, 10, 1).map_err(why)?;
        hooks::on_filter("demo_inner", Cb::Append, 20, 1).map_err(why)?;
        hooks::on_action("demo_seen", Cb::Seen, 10, 0).map_err(why)?;
        hooks::on_action("demo_own_slot", Cb::Append, 7, 1).map_err(why)?;
        hooks::on_action("demo_own_slot", Cb::Count, 8, 1).map_err(why)?;
        hooks::on_filter("demo_gone", Cb::Append, 10, 1).map_err(why)?;
        assert!(hooks::remove("demo_gone", Cb::Append, 10));
        assert!(!hooks::remove("demo_gone", Cb::Append, 10));
        assert_eq!(options::get("x"), Ok(None));
        theme::templates(&[
            file("index.php"),
            file("header.php"),
            file("header-wide.php"),
            file("footer.php"),
            file("sidebar-a.php"),
            file("template-parts/content.php"),
        ])
        .map_err(why)
    }

    fn activate() -> Result<(), String> {
        options::add("demo_active", &Value::Bool(true), None)
            .map(drop)
            .map_err(|e| format!("{e:?}"))
    }

    fn deactivate() -> Result<(), String> {
        Err("kept".into())
    }

    fn upgrade(previous: &str) -> Result<(), String> {
        Err(format!("from {previous}"))
    }

    fn uninstall() -> Result<(), String> {
        Err("kept".into())
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Cb::invoke(callback, args)
    }
}

impl Theme for Demo {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        let mut page = template::print("wp_head", &[]).map_err(|e| format!("{e:?}"))?;
        page.extend_from_slice(file.as_bytes());
        Ok(page)
    }
}

fn file(name: &str) -> TemplateFile {
    TemplateFile {
        file: name.into(),
        name: None,
        post_types: Vec::new(),
    }
}

fn host() -> Host<Demo> {
    let host = Host::new();
    assert_eq!(host.init(), Ok(()));
    host
}

fn failed(call: &str) -> SdkError {
    SdkError::Failed(format!("{call} failed in the test host"))
}

#[test]
fn registers_in_init_only() {
    let host = host();
    host.add("the_content", 1, |_| Value::Null);
    let hooks_added = host.state(|state| state.hooks());
    assert_eq!(hooks_added.len(), 7);
    assert_eq!(
        hooks_added.get(1),
        Some(&Hook {
            hook: "demo_count".into(),
            action: false,
            callback: Cb::Count as u32,
            priority: 10,
            accepted_args: 2,
        })
    );
    assert!(hooks_added.iter().any(|hook| hook.action));
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(hooks::on_filter("x", Cb::Append, 10, 1), denied);
    assert_eq!(hooks::on_action("x", Cb::Append, 10, 1), denied);
    assert_eq!(content::register_post_type("book", "{}"), denied);
    assert_eq!(content::register_taxonomy("genre", &[], "{}"), denied);
    assert_eq!(content::register_post_status("hold", "{}"), denied);
    assert_eq!(content::add_post_type_support("book", "excerpt"), denied);
    assert_eq!(content::remove_post_type_support("book", "title"), denied);
    assert_eq!(meta::register(ObjectKind::Post, "post", "_k", "{}"), denied);
    let route = rest::route("demo/v1", "/x", &["GET"], Cb::Append, Cb::Count, "{}");
    assert_eq!(route, denied);
    assert_eq!(shortcodes::register("demo", Cb::Append), denied);
    assert_eq!(blocks::register("blocks/a", None), denied);
    assert_eq!(blocks::register_skipping_inner("blocks/a", 4), denied);
    assert_eq!(theme::templates(&[]), denied);
    host.state(|state| state.registering = true);
    assert_eq!(
        content::register_post_type("book", "{\"public\":true}"),
        Ok(())
    );
    let types = ["book".to_string()];
    assert_eq!(content::register_taxonomy("genre", &types, "{}"), Ok(()));
    assert_eq!(content::register_post_status("hold", "{}"), Ok(()));
    assert_eq!(content::add_post_type_support("book", "excerpt"), Ok(()));
    assert_eq!(content::remove_post_type_support("book", "title"), Ok(()));
    assert_eq!(meta::register(ObjectKind::User, "", "_k", "{}"), Ok(()));
    assert_eq!(
        rest::route(
            "demo/v1",
            "/x",
            &["GET", "POST"],
            Cb::Append,
            Cb::Count,
            "{}"
        ),
        Ok(())
    );
    assert_eq!(
        rest::batch_route("demo/v1", "/y", &["POST"], Cb::Count, Cb::Append, "{}"),
        Ok(())
    );
    assert_eq!(shortcodes::register("demo", Cb::Append), Ok(()));
    assert_eq!(blocks::register("blocks/a", Some(3)), Ok(()));
    assert_eq!(blocks::register_skipping_inner("blocks/c", 4), Ok(()));
    host.state(|state| state.fails.insert("blocks.register"));
    assert_eq!(
        blocks::register("blocks/b", None),
        Err(failed("blocks.register"))
    );
    host.state(|state| {
        assert_eq!(
            state.post_types,
            [("book".into(), "{\"public\":true}".into())]
        );
        assert_eq!(
            state.taxonomies,
            [("genre".into(), vec!["book".into()], "{}".into())]
        );
        assert_eq!(state.post_statuses, [("hold".into(), "{}".into())]);
        let supports = [("book", "excerpt", true), ("book", "title", false)];
        let supports = supports.map(|(t, f, add)| (t.into(), f.into(), add));
        assert_eq!(state.type_supports, supports);
        let key = [String::new(), "_k".into(), "{}".into()];
        assert_eq!(state.meta_keys, [(ObjectKind::User, key)]);
        let route = state.routes.first().cloned();
        assert_eq!(
            route.map(|r| (r.namespace, r.methods.len(), r.permission, r.allow_batch)),
            Some(("demo/v1".into(), 2, 1, false))
        );
        let batched = state.routes.get(1).cloned();
        assert_eq!(
            batched.map(|r| (r.path, r.callback, r.permission, r.allow_batch)),
            Some(("/y".into(), Cb::Count as u32, Cb::Append as u32, true))
        );
        let blocks = [("blocks/a".into(), Some(3)), ("blocks/c".into(), Some(4))];
        assert_eq!(state.blocks, blocks);
        assert_eq!(state.templates.len(), 6);
    });
    assert!(shortcodes::remove("demo"));
    assert!(!shortcodes::remove("demo"));
}

/// What a render callback composes, and the calls of the block and style
/// helpers with their arguments.
#[test]
fn composes_a_block_and_asks_for_its_attributes() {
    let host = host();
    let pieces = [
        blocks::Piece::Html(b"<ul>".to_vec()),
        blocks::inner(&[("postId", Value::Int(7))]),
    ];
    assert_eq!(blocks::compose(&pieces), Ok(()));
    let more = [blocks::Piece::Blocks("<!-- wp:x /-->".into())];
    assert_eq!(blocks::compose(&more), Ok(()));
    host.state(|state| {
        assert_eq!(state.composed, [&pieces[..], &more[..]].concat());
        state.fails.insert("blocks.compose");
    });
    assert_eq!(blocks::compose(&more), Err(failed("blocks.compose")));
    let values = [
        (
            "get_block_wrapper_attributes[Json(\"{\\\"class\\\":\\\"a\\\"}\")]",
            text("class=\"a\""),
        ),
        (
            "safecss_filter_attr[Text(\"color:red;x\")]",
            text("color:red"),
        ),
        (
            "wp_get_typography_font_size_value[Json(\"{}\")]",
            Value::Null,
        ),
        (
            "wp_get_typography_font_size_value[Json(\"{\\\"size\\\":1}\"), Json(\"true\")]",
            text("1px"),
        ),
    ];
    host.state(|state| {
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    let wrapper = blocks::get_block_wrapper_attributes(r#"{"class":"a"}"#);
    assert_eq!(wrapper, Ok("class=\"a\"".into()));
    let css = context::safecss_filter_attr("color:red;x");
    assert_eq!(css, Ok("color:red".into()));
    let far = "post_password_required[Int(9223372036854775807)]";
    host.state(|state| {
        let held = ["post_password_required[]".to_string(), far.into()];
        state.conditionals.extend(held);
    });
    assert_eq!(context::post_password_required(None), Ok(true));
    assert_eq!(context::post_password_required(Some(7)), Ok(false));
    assert_eq!(context::post_password_required(Some(u64::MAX)), Ok(true));
    let size = context::wp_get_typography_font_size_value;
    assert_eq!(size("{}", None), Ok(Value::Null));
    assert_eq!(size(r#"{"size":1}"#, Some("true")), Ok(text("1px")));
}

/// A condition on the comments is kept as given, and what others print on an
/// action is answered.
#[test]
fn limits_comments_and_prints_an_action() {
    let host = host();
    let types = Value::Json(r#"["review"]"#.into());
    assert_eq!(
        comments::add_where("comment_type", "NOT IN", &types),
        Ok(())
    );
    host.state(|state| {
        let kept = (
            "comment_type".to_string(),
            "NOT IN".to_string(),
            types.clone(),
        );
        assert_eq!(state.comment_wheres, [kept]);
        state.fails.insert("comments.add-where");
    });
    let refused = comments::add_where("comment_type", "=", &text("x"));
    assert_eq!(refused, Err(failed("comments.add-where")));
    host.add("demo_slot", 5, |_| text("<b>first</b>"));
    host.add("demo_slot", 9, |_| text("last"));
    assert_eq!(hooks::print::<Demo>("demo_slot", &[]), "<b>first</b>last");
    // The plugin's own among them, and nothing for an answer that is no text.
    host.add("demo_own_slot", 9, |_| text("last"));
    let printed = hooks::print::<Demo>("demo_own_slot", &[text("own")]);
    assert_eq!(printed, "own+demolast");
    assert_eq!(hooks::print::<Demo>("demo_unheard", &[]), "");
}

/// Blocks are rendered at once.
#[test]
fn renders_blocks_anywhere() {
    let host = host();
    host.state(|state| {
        state
            .done_blocks
            .insert("<!-- wp:x /-->".into(), b"<p>x</p>".to_vec());
    });
    assert_eq!(
        blocks::do_blocks("<!-- wp:x /-->"),
        Ok(b"<p>x</p>".to_vec())
    );
    assert_eq!(blocks::do_blocks("else"), Ok(Vec::new()));
    host.state(|state| state.fails.insert("blocks.do-blocks"));
    assert_eq!(blocks::do_blocks("x"), Err(failed("blocks.do-blocks")));
}

#[test]
fn fires_hooks_as_core_and_as_the_plugin() {
    let host = host();
    host.add("the_content", 5, |args| {
        let first = args.first().and_then(Value::text).unwrap_or_default();
        text(&format!("{first}+core"))
    });
    host.add("demo_inner", 30, |args| {
        args.into_iter().next().unwrap_or(Value::Null)
    });
    host.add("demo_inner", 10, |_| text("other"));
    assert_eq!(
        host.filter("the_content", text("p"), &[]),
        text("p+core+demo")
    );
    assert_eq!(
        host.filter("demo_count", Value::Null, &[text("a"), text("b")]),
        Value::Int(2)
    );
    assert_eq!(
        host.filter("demo_outer", text("x"), &[]),
        text("other+demo")
    );
    assert_eq!(host.filter("demo_gone", text("x"), &[]), text("x"));
    assert_eq!(
        hooks::filter::<Demo>("the_content", text("q"), &[]),
        text("q+core+demo")
    );
    let ran = Rc::new(core::cell::Cell::new(0));
    let counted = ran.clone();
    host.add("demo_fired", 10, move |_| {
        counted.set(counted.get() + 1);
        Value::Null
    });
    hooks::fire::<Demo>("demo_fired", &[text("a")]);
    assert_eq!(ran.get(), 1);
    // An action prints the strings its callbacks answer, no other answer.
    assert_eq!(host.action("demo_fired", &[]), "");
    for _ in 0..2 {
        assert_eq!(host.action("demo_seen", &[]), "");
    }
    assert_eq!(hooks::did_action("demo_seen"), 2);
    // `has_action()`: a callback is on the hook, another's or its own.
    assert!(hooks::has_action("demo_fired"));
    assert!(hooks::has_filter("demo_count"));
    assert!(!hooks::has_action("demo_none"));
    host.state(|state| state.fails.insert("hooks.chain"));
    assert!(!hooks::has_action("demo_fired"));
    host.state(|state| state.fails.remove("hooks.chain"));
    assert_eq!(hooks::remove_core("the_content", "wpautop", 10), Ok(true));
    assert_eq!(hooks::remove_core("the_content", "wpautop", 10), Ok(false));
    host.state(|state| assert_eq!(state.core_removed.len(), 1));
    assert_eq!(hooks::restore_core("the_content", "wpautop", 10), Ok(true));
    assert_eq!(hooks::restore_core("the_content", "wpautop", 10), Ok(false));
    host.state(|state| state.fails.insert("hooks.restore-core"));
    assert!(hooks::restore_core("the_content", "wpautop", 10).is_err());
    host.state(|state| state.fails.remove("hooks.restore-core"));
    assert_eq!(hooks::did_action("demo_other"), 0);
    host.add("demo_seen", 20, |_| {
        text(&hooks::current().unwrap_or_default())
    });
    assert_eq!(host.action("demo_seen", &[]), "demo_seen");
    assert_eq!(
        host.filter("demo_seen", Value::Null, &[]),
        text("demo_seen")
    );
    assert_eq!(hooks::current(), None);
    assert!(hooks::remove("the_content", Cb::Append, 10));
    assert!(!hooks::remove("the_content", Cb::Append, 10));
    assert!(!hooks::remove("the_content", Cb::Count, 10));
    assert_eq!(host.filter("the_content", text("p"), &[]), text("p+core"));
    let no_step = Err(SdkError::Invalid("no such step".into()));
    assert_eq!(crate::sys::hooks::run_step(99, 0, &[]), no_step);
    assert_eq!(crate::sys::hooks::run_step(1, 99, &[]), no_step);
    host.state(|state| state.fails.insert("hooks.run-step"));
    assert_eq!(
        crate::sys::hooks::run_step(0, 0, &[]),
        Err(failed("hooks.run-step"))
    );
    host.state(|state| state.fails.insert("hooks.chain"));
    assert_eq!(
        hooks::filter::<Demo>("demo_inner", text("y"), &[]),
        text("y")
    );
}

#[test]
fn options_and_transients() {
    let _host = host();
    let one = Value::Int(1);
    assert_eq!(options::get("a"), Ok(None));
    assert_eq!(options::add("a", &one, None), Ok(true));
    assert_eq!(options::add("a", &Value::Int(2), Some(true)), Ok(false));
    assert_eq!(options::get("a"), Ok(Some(one.clone())));
    assert_eq!(options::set("a", &one, None), Ok(false));
    assert_eq!(options::set("a", &text("b"), Some(false)), Ok(true));
    assert_eq!(options::get("a"), Ok(Some(text("b"))));
    assert_eq!(options::delete("a"), Ok(true));
    assert_eq!(options::delete("a"), Ok(false));
    assert_eq!(transients::get("t"), Ok(None));
    assert_eq!(transients::set("t", &one, 60), Ok(true));
    assert_eq!(transients::get("t"), Ok(Some(one.clone())));
    assert_eq!(transients::get_site("t"), Ok(None));
    assert_eq!(transients::set_site("t", &text("s"), 0), Ok(true));
    assert_eq!(transients::get_site("t"), Ok(Some(text("s"))));
    assert_eq!(transients::delete("t"), Ok(true));
    assert_eq!(transients::delete("t"), Ok(false));
    assert_eq!(transients::delete_site("t"), Ok(true));
    assert_eq!(transients::delete_site("t"), Ok(false));
    with(|state| state.fails.insert("options.get"));
    assert_eq!(options::get("a"), Err(failed("options.get")));
}

#[test]
fn posts_inserted_and_the_clock() {
    let host = host();
    assert_eq!(posts::insert("{\"post_title\":\"A\"}"), Ok(1));
    assert_eq!(posts::insert("{}"), Ok(2));
    host.state(|state| {
        assert_eq!(state.inserted, ["{\"post_title\":\"A\"}", "{}"]);
        (state.now, state.gmt_offset) = (1_795_252_511, 3600);
    });
    assert_eq!(clock::time(), Ok(1_795_252_511));
    let at = |kind, gmt| clock::current_time(kind, gmt);
    assert_eq!(at("timestamp", true), Ok(Value::Int(1_795_252_511)));
    assert_eq!(at("U", false), Ok(Value::Int(1_795_256_111)));
    host.state(|state| {
        let time = "2026-11-21 10:15:11".to_string();
        state.times.insert(("mysql".into(), false), time);
    });
    assert_eq!(at("mysql", false), Ok(text("2026-11-21 10:15:11")));
    let refused = SdkError::Invalid("the test host has no mysql time".into());
    assert_eq!(at("mysql", true), Err(refused));
    assert_eq!(posts::update("{\"ID\":1}"), Ok(1));
    assert_eq!(posts::trash(1), Ok(true));
    assert_eq!(posts::untrash(1), Ok(true));
    assert_eq!(posts::delete(1, false), Ok(true));
    host.state(|state| {
        let kept = [
            "update {\"ID\":1}",
            "trash 1",
            "untrash 1",
            "delete 1 false",
        ];
        assert_eq!(state.post_writes, kept);
        state.fails.insert("post-writes.trash");
    });
    assert_eq!(posts::trash(1), Err(failed("post-writes.trash")));
    let note = text("n");
    assert_eq!(user_options::get("seen"), Ok(None));
    assert_eq!(user_options::update("seen", &note, true), Ok(true));
    assert_eq!(user_options::get("seen"), Ok(Some(note.clone())));
    assert_eq!(user_options::update("seen", &text("own"), false), Ok(true));
    assert_eq!(user_options::update("seen", &text("own"), false), Ok(false));
    assert_eq!(user_options::get("seen"), Ok(Some(text("own"))));
    host.state(|state| {
        let mut keys: Vec<&String> = state.user_options.keys().collect();
        keys.sort();
        assert_eq!(keys, ["seen", "wp_seen"]);
    });
    host.state(|state| {
        for (call, answer) in [
            (r#"wp_date("Y", None)"#, "2026"),
            (r#"date_i18n("Y", Some(0), true)"#, "1970"),
            (r#"get_date_from_gmt("2026-12-04 00:00:00", "H")"#, "05"),
            (r#"get_gmt_from_date("2026-12-04 05:30:00", "H")"#, "00"),
            (r#"mysql2date("Y", "2026-12-04 00:00:00", true)"#, "2026"),
        ] {
            state.dates.insert(call.into(), answer.into());
        }
    });
    assert_eq!(dates::wp_date("Y", None), Ok("2026".into()));
    assert_eq!(dates::date_i18n("Y", Some(0), true), Ok(text("1970")));
    assert_eq!(
        dates::get_date_from_gmt("2026-12-04 00:00:00", "H"),
        Ok("05".into())
    );
    assert_eq!(
        dates::get_gmt_from_date("2026-12-04 05:30:00", "H"),
        Ok("00".into())
    );
    let year = dates::mysql2date("Y", "2026-12-04 00:00:00", true);
    assert_eq!(year, Ok(Some(text("2026"))));
    assert_eq!(dates::mysql2date("Y", "", true), Ok(None));
    let missing = SdkError::Invalid(r#"the test host has no wp_date("Y", Some(1))"#.into());
    assert_eq!(dates::wp_date("Y", Some(1)), Err(missing));
    host.state(|state| state.fails.insert("posts.insert"));
    assert_eq!(posts::insert("{}"), Err(failed("posts.insert")));
    host.state(|state| state.registering = true);
    let in_init = Err(SdkError::Failed("runs in a request, not in init".into()));
    assert_eq!(clock::time(), in_init);
}

/// A post's content is what the test host holds for it, none for another.
#[test]
fn a_post_s_content() {
    let host = host();
    host.state(|state| state.contents.insert(1, b"<p>Hello</p>".to_vec()));
    assert_eq!(
        post_content::the_content(1),
        Ok(Some(b"<p>Hello</p>".to_vec()))
    );
    assert_eq!(post_content::the_content(2), Ok(None));
    host.state(|state| state.fails.insert("post-content.the-content"));
    let failing = post_content::the_content(1);
    assert_eq!(failing, Err(failed("post-content.the-content")));
}

/// A URL names the post the test host holds for it, 0 for another.
#[test]
fn a_url_s_post() {
    let host = host();
    host.state(|state| state.urls.insert("http://site.test/hello/".into(), 1));
    assert_eq!(urls::url_to_postid("http://site.test/hello/"), Ok(1));
    assert_eq!(urls::url_to_postid("http://site.test/"), Ok(0));
    host.state(|state| state.fails.insert("urls.url-to-postid"));
    assert_eq!(urls::url_to_postid("/"), Err(failed("urls.url-to-postid")));
}

/// Attachments are those the test host holds, by ID, and their sizes by
/// name or by sides.
#[test]
fn attachments_by_id() {
    let host = host();
    let small = ("http://site.test/a-150x150.jpg".to_string(), 150, 150, true);
    host.state(|state| {
        let mut sizes = BTreeMap::new();
        sizes.insert("thumbnail".to_string(), small.clone());
        sizes.insert("[100,100]".to_string(), small.clone());
        let found = Attachment {
            url: "http://site.test/a.jpg".into(),
            metadata: "{\"width\":600}".into(),
            sizes,
            image: "<img />".into(),
        };
        state.attachments.insert(5, found);
        state.thumbnails.insert(1, 5);
    });
    assert_eq!(attachments::url_to_postid("http://site.test/a.jpg"), Ok(5));
    assert_eq!(attachments::url_to_postid("http://site.test/b.jpg"), Ok(0));
    assert_eq!(
        attachments::url(5),
        Ok(Some("http://site.test/a.jpg".into()))
    );
    assert_eq!(attachments::url(6), Ok(None));
    let named = attachments::image_src(5, Size::Named("thumbnail"));
    assert_eq!(named, Ok(Some(small.clone())));
    assert_eq!(
        attachments::image_src(5, Size::Sides(100, 100)),
        Ok(Some(small))
    );
    assert_eq!(attachments::image_src(5, Size::Named("large")), Ok(None));
    assert_eq!(attachments::metadata(5), Ok(Some("{\"width\":600}".into())));
    assert_eq!(attachments::thumbnail_id(1), Ok(5));
    assert_eq!(attachments::thumbnail_id(2), Ok(0));
    let attr = [("class", "a \"b\"")];
    assert_eq!(
        attachments::image(5, Size::Named("large"), &attr),
        Ok("<img />".into())
    );
    assert_eq!(
        attachments::image(6, Size::Sides(1, 1), &[]),
        Ok(String::new())
    );
    host.state(|state| state.fails.insert("attachments.url"));
    assert_eq!(attachments::url(5), Err(failed("attachments.url")));
}

/// A widget area prints what the test host holds for it, by its index.
#[test]
fn widget_areas() {
    let host = host();
    let aside = b"<aside>Search</aside>".to_vec();
    host.state(|state| {
        state
            .printed
            .insert("dynamic_sidebar[sidebar-1]".into(), aside.clone())
    });
    assert_eq!(widgets::dynamic_sidebar(&text("sidebar-1")), Ok(aside));
    assert_eq!(widgets::dynamic_sidebar(&Value::Int(2)), Ok(Vec::new()));
    assert_eq!(widgets::registered_sidebars(), Ok("[]".into()));
    let one = br#"{"sidebar-1":{"name":"Footer"}}"#.to_vec();
    host.state(|state| state.printed.insert("wp_registered_sidebars".into(), one));
    let registered = widgets::registered_sidebars();
    assert_eq!(registered, Ok(r#"{"sidebar-1":{"name":"Footer"}}"#.into()));
}

/// The main query (SDK 0.9): `get` and `is` read what the test host holds,
/// and what the other calls give is kept.
#[test]
fn main_query_calls_are_kept() {
    use crate::main_query;
    let host = host();
    host.state(|state| {
        state.main_query.flags.insert("is_home".into());
        state.main_query.vars.insert("paged".into(), Value::Int(2));
    });
    assert_eq!(main_query::get("paged"), Ok(Value::Int(2)));
    assert_eq!(main_query::get("s"), Ok(text("")));
    assert_eq!(main_query::is("is_home"), Ok(true));
    assert_eq!(main_query::is("is_search"), Ok(false));
    assert_eq!(main_query::set("posts_per_page", &Value::Int(4)), Ok(()));
    let columns = ["min_price"];
    assert_eq!(
        main_query::add_join("lookup", "l", "product_id", &columns, true),
        Ok(())
    );
    assert_eq!(
        main_query::add_where("l.min_price", ">=", &Value::Float(1.5)),
        Ok(())
    );
    assert_eq!(main_query::set_orderby(&[("l.min_price", false)]), Ok(()));
    let conditions = [("stock", "=", &text("out"))];
    assert_eq!(
        main_query::add_where_children("lookup", "product_id", &conditions, "part"),
        Ok(())
    );
    host.state(|state| {
        let children = (
            "lookup".into(),
            "product_id".into(),
            vec![("stock".into(), "=".into(), text("out"))],
            "part".into(),
        );
        assert_eq!(state.main_query.children, [children]);
        let held = &state.main_query;
        assert_eq!(held.vars.get("posts_per_page"), Some(&Value::Int(4)));
        let join = (
            "lookup".into(),
            "l".into(),
            "product_id".into(),
            vec!["min_price".into()],
            true,
        );
        assert_eq!(held.joins, [join]);
        assert_eq!(
            held.wheres,
            [("l.min_price".into(), ">=".into(), Value::Float(1.5))]
        );
        assert_eq!(held.orderby, Some(vec![("l.min_price".into(), false)]));
    });
    host.state(|state| state.fails.insert("main-query.get"));
    assert_eq!(main_query::get("paged"), Err(failed("main-query.get")));
}

/// The own tables (SDK 0.7): what each call was given is kept, and a
/// plugin's `upgrade` and `uninstall` do nothing unless it says.
#[test]
fn own_tables_and_the_lifecycle() {
    let host = host();
    host.state(|state| {
        state.prefix = "wp_".into();
        state.charset_collate = "DEFAULT CHARACTER SET utf8mb4".into();
        state.delta_answer = vec!["Created table wp_log".into()];
    });
    assert_eq!(db::prefix(), Ok("wp_".to_string()));
    assert_eq!(db::table("log"), Ok("wp_log".to_string()));
    assert_eq!(
        db::charset_collate(),
        Ok("DEFAULT CHARACTER SET utf8mb4".to_string())
    );
    assert_eq!(
        db::delta("CREATE TABLE wp_log (\nid int\n)"),
        Ok(vec!["Created table wp_log".to_string()])
    );
    assert_eq!(db::drop("log"), Ok(()));
    assert_eq!(db::alter("ALTER TABLE wp_log DROP KEY a"), Ok(()));
    assert_eq!(db::truncate("log"), Ok(()));
    host.state(|state| {
        assert_eq!(state.deltas, ["CREATE TABLE wp_log (\nid int\n)"]);
        assert_eq!(state.altered, ["ALTER TABLE wp_log DROP KEY a"]);
        assert_eq!(
            (state.dropped.clone(), state.truncated.clone()),
            (vec!["log".to_string()], vec!["log".to_string()])
        );
        state.fails.insert("db.prefix");
    });
    assert_eq!(db::table("log"), Err(failed("db.prefix")));
    assert_eq!(host.upgrade("0.1.0"), Err("from 0.1.0".into()));
    assert_eq!(host.uninstall(), Err("kept".into()));
    let plain = Host::<Plain>::new();
    assert_eq!(plain.upgrade("0.1.0"), Ok(()));
    assert_eq!(plain.uninstall(), Ok(()));
}

#[test]
fn comment_inserts_are_kept() {
    let host = host();
    assert_eq!(comments::insert("{}"), Ok(1));
    assert_eq!(comments::new(r#"{"a":1}"#), Ok(Ok(2)));
    assert_eq!(comments::set_status(5, "spam"), Ok(true));
    assert_eq!(comments::delete(5, true), Ok(true));
    assert_eq!(comments::spam(6), Ok(true));
    assert_eq!(comments::unspam(6), Ok(true));
    assert_eq!(comments::trash(7), Ok(true));
    assert_eq!(comments::untrash(7), Ok(true));
    host.state(|state| {
        assert_eq!(
            state.comments,
            [
                "insert {}",
                r#"new {"a":1}"#,
                "status 5 spam",
                "delete 5 true",
                "spam 6",
                "unspam 6",
                "trash 7",
                "untrash 7"
            ]
        );
        state.fails.insert("comments");
    });
    assert_eq!(comments::insert("{}"), Err(failed("comments")));
}

#[test]
fn term_writes_are_kept() {
    let host = host();
    assert_eq!(terms::insert("ext_cat", "Shoes", "{}"), Ok(Ok((1, 1))));
    assert_eq!(terms::update("ext_cat", 4, "{}"), Ok(Ok((4, 4))));
    assert_eq!(terms::delete("ext_cat", 4), Ok(true));
    assert_eq!(
        terms::set_object_terms(7, "[1]", "ext_cat", true),
        Ok(Ok(vec![4]))
    );
    assert_eq!(terms::count_posts("ext_cat", &[4, 5]), Ok(()));
    assert_eq!(terms::set_count("ext_cat", 4, 9), Ok(()));
    host.state(|state| {
        let terms = [
            "insert ext_cat Shoes {}",
            "update ext_cat 4 {}",
            "delete ext_cat 4",
            "set 7 [1] ext_cat true",
            "count ext_cat [4, 5]",
            "set-count ext_cat 4 9",
        ];
        assert_eq!(state.terms, terms);
        state.fails.insert("terms");
    });
    assert_eq!(terms::delete("ext_cat", 4), Err(failed("terms")));
}

#[test]
fn user_writes_are_kept() {
    let host = host();
    let fields = [("display_name", "Ann"), ("user_url", "http://a.test")];
    assert_eq!(users::wp_update_user(3, &fields), Ok(Ok(3)));
    assert_eq!(users::update_login(3, "ann"), Ok(Ok(3)));
    host.state(|state| {
        let writes = [
            r#"update 3 [("display_name", "Ann"), ("user_url", "http://a.test")]"#,
            "login 3 ann",
        ];
        assert_eq!(state.user_writes, writes);
        state.user_refused = Some("existing_user_login".into());
    });
    let refused = Ok(Err("existing_user_login".to_string()));
    assert_eq!(users::update_login(3, "admin"), refused);
    host.state(|state| state.fails.insert("users.update-user"));
    assert_eq!(
        users::wp_update_user(3, &[]),
        Err(failed("users.update-user"))
    );
}

#[test]
fn account_calls_are_kept() {
    let host = host();
    let ann = [("user_login", "ann"), ("user_email", "ann@a.test")];
    assert_eq!(users::wp_insert_user("customer", &ann), Ok(Ok(1)));
    assert_eq!(users::start_session(1, true), Ok(()));
    let name = [("first_name", "Ann")];
    assert_eq!(users::update_own_account(&name, Some("old")), Ok(Ok(1)));
    assert_eq!(users::wp_signon("ann", "secret", false), Ok(Ok(1)));
    assert_eq!(users::wp_logout(), Ok(true));
    let email = [("user_email", "b@a.test")];
    assert_eq!(users::update_customer(8, &email), Ok(Ok(8)));
    assert_eq!(users::delete_customer(8, Some(1)), Ok(true));
    host.state(|state| {
        let writes = [
            r#"insert customer [("user_login", "ann"), ("user_email", "ann@a.test")]"#,
            "session 1 true",
            r#"own [("first_name", "Ann")] Some("old")"#,
            "sign on ann secret false",
            "log out",
            r#"customer 8 [("user_email", "b@a.test")]"#,
            "delete customer 8 Some(1)",
        ];
        assert_eq!(state.user_writes, writes);
        state.user_refused = Some("incorrect_password".into());
    });
    let wrong = vec![("incorrect_password".to_string(), String::new())];
    assert_eq!(users::wp_signon("ann", "x", false), Ok(Err(wrong)));
    host.state(|state| {
        for call in ["users.sign-on", "users.start-session", "users.log-out"] {
            state.fails.insert(call);
        }
    });
    assert_eq!(
        users::wp_signon("ann", "x", false),
        Err(failed("users.sign-on"))
    );
    assert_eq!(
        users::start_session(1, false),
        Err(failed("users.start-session"))
    );
    assert_eq!(users::wp_logout(), Err(failed("users.log-out")));
}

/// A plugin that leaves `upgrade` and `uninstall` as the SDK gives them.
struct Plain;

impl Plugin for Plain {
    fn init() -> Result<(), String> {
        Ok(())
    }

    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn deactivate() -> Result<(), String> {
        Ok(())
    }

    fn invoke(_: u32, _: Vec<Value>) -> Result<Value, String> {
        Ok(Value::Null)
    }
}

#[test]
fn meta_as_wordpress_keeps_it() {
    let _host = host();
    let post = ObjectKind::Post;
    assert_eq!(meta::get(post, 1, "_k"), Ok(Vec::new()));
    assert_eq!(meta::add(post, 1, "_k", &text("a"), true), Ok(Some(1)));
    assert_eq!(meta::add(post, 1, "_k", &text("b"), true), Ok(None));
    assert_eq!(meta::add(post, 1, "_k", &text("b"), false), Ok(Some(2)));
    assert_eq!(meta::get(post, 1, "_k"), Ok(vec![text("a"), text("b")]));
    assert_eq!(meta::get(ObjectKind::Term, 1, "_k"), Ok(Vec::new()));
    let a = text("a");
    assert_eq!(meta::update(post, 1, "_k", &text("c"), Some(&a)), Ok(true));
    assert_eq!(meta::update(post, 1, "_k", &text("c"), Some(&a)), Ok(false));
    assert_eq!(meta::get(post, 1, "_k"), Ok(vec![text("c"), text("b")]));
    assert_eq!(meta::update(post, 1, "_k", &text("d"), None), Ok(true));
    assert_eq!(meta::update(post, 1, "_k", &text("d"), None), Ok(false));
    assert_eq!(meta::update(post, 2, "_k", &text("e"), None), Ok(true));
    assert_eq!(meta::get(post, 2, "_k"), Ok(vec![text("e")]));
    assert_eq!(meta::delete(post, 1, "_k", Some(&text("x"))), Ok(false));
    assert_eq!(meta::add(post, 1, "_k", &text("f"), false), Ok(Some(3)));
    assert_eq!(meta::delete(post, 1, "_k", Some(&text("f"))), Ok(true));
    assert_eq!(meta::get(post, 1, "_k"), Ok(vec![text("d"), text("d")]));
    assert_eq!(meta::delete(post, 1, "_k", None), Ok(true));
    assert_eq!(meta::get(post, 1, "_k"), Ok(Vec::new()));
}

#[test]
fn queries_routes_assets_cron_and_mail() {
    let host = host();
    let post = query::Post {
        id: 4,
        title: "Four".into(),
        ..query::Post::default()
    };
    host.state(|state| {
        state.posts.push(post.clone());
        state.found.total = 9;
    });
    let found = Query::new()
        .var("post_type", "\"book\"")
        .var("paged", "2")
        .posts();
    assert_eq!(found.map(|found| found.total), Ok(9));
    assert_eq!(query::get_post(4), Ok(Some(post)));
    assert_eq!(query::get_post(5), Ok(None));
    host.state(|state| assert_eq!(state.queries, ["{\"post_type\":\"book\",\"paged\":2}"]));
    let asset = Asset {
        kind: AssetKind::Style,
        handle: "demo".into(),
        src: "style.css".into(),
        deps: Vec::new(),
        version: Some("1".into()),
        placement: "all".into(),
    };
    assert_eq!(assets::register(&asset), Ok(()));
    assert_eq!(assets::enqueue(AssetKind::Style, "demo"), Ok(()));
    assert_eq!(
        assets::add_inline(AssetKind::Script, "demo", "x()", true),
        Ok(())
    );
    assert_eq!(
        assets::add_data(AssetKind::Script, "demo", "strategy", "defer"),
        Ok(true)
    );
    assert_eq!(
        assets::set_script_translations("demo", "demo", None),
        Ok(true)
    );
    host.state(|state| {
        assert_eq!(state.assets, std::slice::from_ref(&asset));
        assert_eq!(state.enqueued, [(AssetKind::Style, "demo".into())]);
        assert_eq!(
            state.inline,
            [(AssetKind::Script, "demo".into(), "x()".into(), true)]
        );
        let data = (
            AssetKind::Script,
            "demo".into(),
            "strategy".into(),
            "defer".into(),
        );
        assert_eq!(state.data, [data]);
        assert_eq!(state.translations, [("demo".into(), "demo".into(), None)]);
    });
    let module = assets::ScriptModule {
        id: "demo/view".into(),
        src: "js/view.js".into(),
        deps: vec![("demo/base".into(), true)],
        version: None,
        in_footer: true,
        fetchpriority: "high".into(),
    };
    assert_eq!(assets::register_module(&module), Ok(()));
    assert_eq!(assets::enqueue_module("demo/view"), Ok(()));
    host.state(|state| {
        let kept = &state.modules[0];
        assert_eq!(
            (kept.id.as_str(), kept.src.as_str()),
            ("demo/view", "js/view.js")
        );
        assert_eq!(kept.deps, [("demo/base".to_string(), true)]);
        assert_eq!((kept.version.as_deref(), kept.in_footer), (None, true));
        assert_eq!(kept.fetchpriority, "high");
        assert_eq!(state.module_queue, ["demo/view"]);
    });
    let args = [Value::Int(1)];
    assert_eq!(cron::schedule(20, Some("daily"), "demo_job", &args), Ok(()));
    assert_eq!(cron::schedule(10, None, "demo_job", &args), Ok(()));
    assert_eq!(cron::schedule(5, None, "demo_job", &[]), Ok(()));
    assert_eq!(cron::schedule(1, None, "demo_other", &args), Ok(()));
    assert_eq!(cron::schedule(2, None, "demo_other", &args), Ok(()));
    assert_eq!(cron::next("demo_job", &args), Some(10));
    assert_eq!(cron::unschedule("demo_job", &args), Ok(2));
    assert_eq!(cron::next("demo_job", &args), None);
    assert_eq!(cron::next("demo_job", &[]), Some(5));
    host.state(|state| {
        assert_eq!(state.events.len(), 3);
        state.fails.insert("cron.next");
    });
    assert_eq!(cron::next("demo_job", &[]), None);
    let core = cron::schedules();
    assert_eq!(core.len(), 4);
    assert_eq!(core[2], ("daily".to_string(), 86_400));
    host.state(|state| state.schedules = vec![("demo_minute".into(), 60)]);
    assert_eq!(
        cron::schedules().last(),
        Some(&("demo_minute".to_string(), 60))
    );
    let message = Message {
        to: vec!["a@example.com".into()],
        subject: "Hi".into(),
        body: "Body".into(),
        headers: Vec::new(),
        attachments: Vec::new(),
    };
    assert_eq!(mail::send(&message), Ok(true));
    host.state(|state| assert_eq!(state.mails, [message]));
}

#[test]
fn users_translations_roles_and_requests() {
    let host = host();
    assert_eq!(auth::current_user(), 0);
    assert!(!auth::can("edit_posts", &[]));
    host.state(|state| {
        state.user = 3;
        state.caps.insert("edit_posts".into());
    });
    assert_eq!(auth::current_user(), 3);
    assert!(auth::can("edit_posts", &[Value::Int(1)]));
    assert!(auth::map_meta_cap("ext_edit", &["edit_posts"]).is_err());
    host.state(|state| state.registering = true);
    assert_eq!(auth::map_meta_cap("ext_edit", &["edit_posts"]), Ok(()));
    assert_eq!(
        auth::map_meta_cap("ext_manage", &["manage_options"]),
        Ok(())
    );
    host.state(|state| state.registering = false);
    assert!(auth::can("ext_edit", &[]));
    assert!(!auth::can("ext_manage", &[]));
    assert_eq!(auth::create_nonce("save"), "nonce-save");
    assert_eq!(auth::verify_nonce("nonce-save", "save"), 1);
    assert_eq!(auth::verify_nonce("nonce-x", "save"), 0);
    host.state(|state| state.fails.insert("auth.create-nonce"));
    assert_eq!(auth::verify_nonce("", "save"), 0);
    assert_eq!(auth::set_guest_nonce_subject("t_1"), Ok(()));
    assert_eq!(host.state(|state| state.guest.clone()), Some("t_1".into()));
    assert_eq!(i18n::translate("Hi"), "Hi");
    assert_eq!(i18n::translate_with_context("Post", "noun"), "Post");
    assert_eq!(i18n::plural("item", "items", 1), "item");
    assert_eq!(i18n::plural_with_context("item", "items", 2, "x"), "items");
    assert_eq!(roles::get("demo"), Ok(None));
    assert_eq!(roles::add("demo", "Demo", &[("read", true)]), Ok(true));
    assert_eq!(roles::add("demo", "Again", &[]), Ok(false));
    assert_eq!(roles::get("demo"), Ok(Some(vec![("read".into(), true)])));
    assert_eq!(roles::add_cap("demo", "read", false), Ok(true));
    assert_eq!(roles::add_cap("demo", "edit", true), Ok(true));
    assert_eq!(
        roles::get("demo"),
        Ok(Some(vec![("read".into(), false), ("edit".into(), true)]))
    );
    assert_eq!(roles::remove_cap("demo", "read"), Ok(true));
    assert_eq!(roles::get("demo"), Ok(Some(vec![("edit".into(), true)])));
    assert_eq!(roles::add_cap("none", "read", true), Ok(false));
    assert_eq!(roles::remove_cap("none", "read"), Ok(false));
    assert_eq!(roles::add_from("copy", "Copy", "demo"), Ok(true));
    assert_eq!(roles::add_from("copy", "Again", "demo"), Ok(false));
    assert_eq!(roles::add_from("other", "Other", "none"), Ok(false));
    assert_eq!(roles::get("other"), Ok(None));
    assert_eq!(roles::add_cap("copy", "edit", false), Ok(true));
    assert_eq!(roles::add_cap("copy", "own", true), Ok(true));
    assert_eq!(roles::sync("copy", "demo"), Ok(true));
    assert_eq!(
        roles::get("copy"),
        Ok(Some(vec![("edit".into(), true), ("own".into(), true)]))
    );
    assert_eq!(roles::sync("copy", "none"), Ok(false));
    assert_eq!(roles::sync("none", "demo"), Ok(false));
    assert_eq!(roles::remove("demo"), Ok(true));
    assert_eq!(roles::remove("demo"), Ok(false));
    // `roles::editable()`: refused in init, for a visitor and without the
    // capability; returns roles in order with `before_last_bar()` applied.
    host.state(|state| state.registering = true);
    assert_eq!(
        roles::editable(),
        Err(SdkError::Failed("runs in a request, not in init".into()))
    );
    host.state(|state| state.registering = false);
    let no_cap = Err(SdkError::Denied(
        "editable roles need edit_users, promote_users or manage_options".into(),
    ));
    host.state(|state| {
        state.user = 0;
        state.caps.insert("manage_options".into());
    });
    assert_eq!(roles::editable(), no_cap);
    host.state(|state| {
        state.user = 2;
        state.caps.clear();
        state.caps.insert("edit_posts".into());
    });
    assert_eq!(roles::editable(), no_cap);
    assert_eq!(
        roles::add("subscriber", "Subscriber|User role", &[("read", true)]),
        Ok(true)
    );
    assert_eq!(
        roles::add("editor", "A|B|User role", &[("edit_posts", true)]),
        Ok(true)
    );
    assert_eq!(roles::add_from("zcopied", "Copied", "editor"), Ok(true));
    host.state(|state| {
        state.role_order.push("stale".into());
        state
            .roles
            .insert("direct".into(), ("Direct|User role".into(), Vec::new()));
    });
    let expected: Vec<(String, String)> = [
        ("copy", "Copy"),
        ("subscriber", "Subscriber"),
        ("editor", "A|B"),
        ("zcopied", "Copied"),
        ("direct", "Direct"),
    ]
    .map(|(slug, name)| (slug.into(), name.into()))
    .into();
    for cap in ["edit_users", "promote_users", "manage_options"] {
        host.state(|state| {
            state.caps.clear();
            state.caps.insert(cap.into());
        });
        assert_eq!(roles::editable(), Ok(expected.clone()), "{cap}");
    }
    assert_eq!(roles::remove("subscriber"), Ok(true));
    assert_eq!(roles::add("subscriber", "Again", &[]), Ok(true));
    let slugs: Vec<String> = roles::editable()
        .unwrap()
        .into_iter()
        .map(|(slug, _)| slug)
        .collect();
    assert_eq!(slugs, ["copy", "editor", "zcopied", "subscriber", "direct"]);
    host.state(|state| state.fails.insert("roles.editable"));
    assert_eq!(roles::editable(), Err(failed("roles.editable")));
    host.state(|state| state.fails.remove("roles.editable"));
    let answer: Response = (200, vec![("x".into(), b"1".to_vec())], b"ok".to_vec());
    host.state(|state| {
        state
            .responses
            .insert("https://api.test/".into(), answer.clone())
    });
    let sent = http::send("POST", "https://api.test/", &[("a", "b")], b"body", 5);
    assert_eq!(sent, Ok(answer));
    assert_eq!(
        http::send("GET", "https://other.test/", &[], b"", 1),
        Err(SdkError::Failed("no answer for https://other.test/".into()))
    );
    host.state(|state| {
        let first = state.sent.first().cloned();
        let expected = Sent {
            method: "POST".into(),
            url: "https://api.test/".into(),
            headers: vec![("a".into(), "b".into())],
            body: b"body".to_vec(),
            timeout: 5,
        };
        assert_eq!(first, Some(expected));
        assert_eq!(state.sent.len(), 2);
        state.fails.insert("http.send");
    });
    let refused = http::send("GET", "https://api.test/", &[], b"", 1);
    assert_eq!(refused, Err(failed("http.send")));
    // A host the owner approves is one a request may go to; one the
    // manifest lets the owner name is pending until then.
    host.state(|state| {
        state.hosts.insert("api.test".into());
        state.dynamic_hosts = true;
    });
    assert!(http::host_approved("https://API.test:8443/x?y#z"));
    assert!(http::host_approved("http://user:pass@api.test/"));
    assert!(!http::host_approved("https://hooks.example/"));
    assert!(!http::host_approved("ftp://api.test/"));
    assert!(!http::host_approved("https:///x"));
    assert_eq!(http::host_pending("https://api.test/"), None);
    assert_eq!(
        http::host_pending("https://Hooks.example/x"),
        Some("hooks.example".to_string())
    );
    assert_eq!(http::host_pending("ftp://hooks.example/"), None);
    host.state(|state| state.dynamic_hosts = false);
    assert_eq!(http::host_pending("https://hooks.example/"), None);
    host.state(|state| state.redirect_hosts.insert("files.example".into()));
    assert!(rewrite::redirect_approved("https://Files.example/a?b#c"));
    assert!(!rewrite::redirect_approved("http://files.example/a"));
    assert!(!rewrite::redirect_approved("https://api.test/"));
}

#[test]
fn the_request_s_superglobals() {
    let host = host();
    host.state(|state| {
        state
            .server
            .insert("REMOTE_ADDR".into(), Some(b"127.0.0.1".to_vec()));
        state.server.insert("HTTP_REFERER".into(), None);
        state.post = r#"{"a":"1"}"#.into();
        state.files = r#"{"f":{"tmp_name":"t"}}"#.into();
        state.uploads.insert("t".into(), b"bytes".to_vec());
    });
    assert_eq!(
        superglobals::server("REMOTE_ADDR"),
        Ok(Some(b"127.0.0.1".to_vec()))
    );
    assert_eq!(superglobals::server("HTTP_REFERER"), Ok(None));
    let refused = SdkError::Invalid("$_SERVER['REQUEST_URI'] is not served".into());
    assert_eq!(superglobals::server("REQUEST_URI"), Err(refused));
    assert_eq!(superglobals::post().as_deref(), Ok(r#"{"a":"1"}"#));
    assert_eq!(
        superglobals::files().as_deref(),
        Ok(r#"{"f":{"tmp_name":"t"}}"#)
    );
    assert_eq!(superglobals::uploaded("t"), Some(b"bytes".to_vec()));
    assert_eq!(superglobals::uploaded("u"), None);
    host.state(|state| state.fails.insert("superglobals.uploaded"));
    assert_eq!(superglobals::uploaded("t"), None);
    host.state(|state| state.fails.insert("superglobals.server"));
    assert_eq!(
        superglobals::server("REMOTE_ADDR"),
        Err(failed("superglobals.server"))
    );
}

/// The host's form as it answers it; the theme's own rendered with the
/// arguments the host answers, through the `get_search_form` filter.
#[test]
fn a_search_form_is_the_host_s_or_the_theme_s_own() {
    let host = host();
    // One closure, as each closure is an instance of its own.
    let own = |args: &Value| match args {
        Value::Json(json) if json.contains("echo") => Ok(format!("<form {json}>").into_bytes()),
        _ => Err("failed".to_string()),
    };
    let form = || template::get_search_form::<Demo>(&[], own);
    assert_eq!(
        form(),
        Err("SdkError::Invalid(\"get_search_form is not served by the test host\")".into())
    );
    host.state(|state| {
        state
            .values
            .insert("get_search_form".into(), text("<form>"))
    });
    assert_eq!(form(), Ok(b"<form>".to_vec()));
    let other = Value::Json(r#"{"aria_label":""}"#.into());
    host.state(|state| state.values.insert("get_search_form".into(), other));
    assert_eq!(form(), Err("failed".into()));
    let args = Value::Json(r#"{"echo":true}"#.into());
    host.state(|state| state.values.insert("get_search_form".into(), args.clone()));
    assert_eq!(form(), Ok(br#"<form {"echo":true}>"#.to_vec()));
    host.add("get_search_form", 10, |args| match args.as_slice() {
        [Value::Text(form), Value::Json(_)] => text(&format!("{form}!")),
        _ => Value::Null,
    });
    assert_eq!(form(), Ok(br#"<form {"echo":true}>!"#.to_vec()));
    host.add("get_search_form", 20, |_| Value::Null);
    assert_eq!(form(), Ok(br#"<form {"echo":true}>"#.to_vec()));
}

#[test]
fn a_theme_renders_over_the_loop_and_its_tags() {
    let host = host();
    assert_eq!(
        host.render("index.php"),
        Err("SdkError::Invalid(\"wp_head is not served by the test host\")".into())
    );
    host.state(|state| {
        state.printed.insert("wp_head".into(), b"<head>".to_vec());
        state.values.insert("get_the_ID".into(), Value::Int(4));
        state.conditionals.insert("is_home".into());
        state.posts = vec![query::Post::default(), query::Post::default()];
    });
    assert_eq!(host.render("index.php"), Ok(b"<head>index.php".to_vec()));
    assert_eq!(template::is("is_home", &[]), Ok(true));
    assert_eq!(template::is("is_page", &[Value::Int(2)]), Ok(false));
    host.state(|state| state.refused.insert("is_home".into()));
    assert_eq!(
        template::is("is_home", &[]),
        Err(SdkError::Invalid(
            "is_home is not served by the test host".into()
        ))
    );
    host.state(|state| {
        state.refused.clear();
        state.fails.insert("template.conditional")
    });
    let failing = template::is("is_home", &[]);
    assert_eq!(failing, Err(failed("template.conditional")));
    host.state(|state| state.fails.clear());
    assert_eq!(template::get("get_the_ID", &[]), Ok(Value::Int(4)));
    host.state(|state| {
        let named = "get_the_ID[Int(2)]".to_string();
        state.values.insert(named.clone(), Value::Int(2));
        state
            .printed
            .insert("wp_head[Int(2)]".into(), b"<two>".to_vec());
    });
    assert_eq!(
        template::get("get_the_ID", &[Value::Int(2)]),
        Ok(Value::Int(2))
    );
    assert_eq!(
        template::get("get_the_ID", &[Value::Int(3)]),
        Ok(Value::Int(4))
    );
    assert_eq!(
        template::print("wp_head", &[Value::Int(2)]),
        Ok(b"<two>".to_vec())
    );
    assert_eq!(template::print("wp_head", &[]), Ok(b"<head>".to_vec()));
    assert_eq!(
        template::get("get_bloginfo", &[]),
        Err(SdkError::Invalid(
            "get_bloginfo is not served by the test host".into()
        ))
    );
    let mut seen = 0;
    while template::have_posts() {
        template::the_post();
        assert!(template::in_the_loop());
        seen += 1;
    }
    assert_eq!(seen, 2);
    assert!(!template::in_the_loop());
    template::rewind_posts();
    assert!(template::have_posts());
    template::wp_reset_postdata();
    assert_eq!(host.state(|state| state.resets), 1);
    assert_eq!(template::get_header(None, &[]), Some("header.php".into()));
    assert_eq!(
        template::get_header(Some("wide"), &[]),
        Some("header-wide.php".into())
    );
    assert_eq!(
        template::get_header(Some("x"), &[]),
        Some("header.php".into())
    );
    assert_eq!(template::get_footer(None, &[]), Some("footer.php".into()));
    assert_eq!(
        template::get_sidebar(Some("a"), &[]),
        Some("sidebar-a.php".into())
    );
    assert_eq!(template::get_sidebar(None, &[]), None);
    let part = template::get_template_part("template-parts/content", Some("page"), &[]);
    assert_eq!(part, Some("template-parts/content.php".into()));
    host.state(|state| {
        state.fails.insert("template.have-posts");
        state.fails.insert("template.print");
        state.fails.insert("template.get");
    });
    assert!(!template::have_posts());
    assert_eq!(
        template::print("wp_head", &[]),
        Err(failed("template.print"))
    );
    assert_eq!(
        template::get("get_the_ID", &[]),
        Err(failed("template.get"))
    );
}

#[test]
fn the_calls_the_host_does_not_serve_are_refused_as_it_refuses_them() {
    let host = host();
    let call = "theme-setup.register-block-pattern";
    host.state(|state| assert!(state.unserved.insert(call)));
    let not_served = SdkError::Failed(crate::test::NOT_SERVED.into());
    let pattern = theme::register_block_pattern("demo/hero", "{}");
    assert_eq!(pattern, Err(not_served));
    // The theme's own mods are served.
    assert_eq!(theme::set_mod("color", &text("red")), Ok(true));
    let read = theme::get_mod("color", Some(&text("blue")));
    assert_eq!(read, Ok(Some(text("red"))));
    assert_eq!(theme::remove_mod("color"), Ok(true));
    host.state(|state| {
        assert!(state.block_styles.is_empty() && state.block_patterns.is_empty());
        assert!(state.mods.is_empty() && state.customized.is_empty());
        // What the host serves is answered, and a test can fail it.
        state.fails.insert("theme-setup.add-editor-style");
    });
    assert_eq!(theme::set_content_width(800), Ok(()));
    assert_eq!(
        theme::add_editor_style(&["editor.css"]),
        Err(failed("theme-setup.add-editor-style"))
    );
}

#[test]
fn a_theme_sets_itself_up() {
    let host = host();
    assert_eq!(theme::add_support("title-tag", &[]), Ok(()));
    assert_eq!(theme::add_support("html5", &[text("search-form")]), Ok(()));
    assert!(theme::remove_support("title-tag"));
    assert!(!theme::remove_support("title-tag"));
    assert_eq!(theme::register_nav_menus(&[("menu-1", "Header")]), Ok(()));
    assert_eq!(theme::register_sidebar("{}"), Ok("sidebar-1".into()));
    assert_eq!(theme::register_sidebar("{}"), Ok("sidebar-2".into()));
    assert_eq!(
        theme::add_image_size("wide", 1200, 0, &Value::Bool(true)),
        Ok(())
    );
    assert_eq!(
        theme::set_post_thumbnail_size(800, 600, &Value::Bool(false)),
        Ok(())
    );
    assert_eq!(theme::add_editor_style(&["editor.css"]), Ok(()));
    assert_eq!(theme::set_content_width(800), Ok(()));
    assert_eq!(theme::register_block_style("core/button", "{}"), Ok(()));
    assert_eq!(theme::register_block_pattern("demo/hero", "{}"), Ok(()));
    let category = theme::register_block_pattern_category("demo", "{\"label\":\"Demo\"}");
    assert_eq!(category, Ok(()));
    assert_eq!(theme::get_mod("color", None), Ok(None));
    assert_eq!(
        theme::get_mod("color", Some(&text("blue"))),
        Ok(Some(text("blue")))
    );
    assert_eq!(theme::set_mod("color", &text("red")), Ok(true));
    assert_eq!(
        theme::get_mod("color", Some(&text("blue"))),
        Ok(Some(text("red")))
    );
    assert_eq!(theme::remove_mod("color"), Ok(true));
    assert_eq!(theme::remove_mod("color"), Ok(false));
    let callbacks = [("sanitize_callback", 2)];
    assert_eq!(
        customize::add(CustomizeKind::Setting, "links", "{}", &callbacks),
        Ok(())
    );
    assert_eq!(
        customize::add(CustomizeKind::Control, "links", "{}", &[]),
        Ok(())
    );
    assert!(customize::remove(CustomizeKind::Setting, "links"));
    assert!(!customize::remove(CustomizeKind::Setting, "links"));
    assert!(!customize::remove(CustomizeKind::Panel, "links"));
    let (section, control) = (CustomizeKind::Section, CustomizeKind::Control);
    assert_eq!(customize::register_type(section, "more", "<li>"), Ok(()));
    assert_eq!(customize::register_panel_type("own", "a", "b"), Ok(()));
    assert_eq!(
        customize::register_type_like(control, "tint", "color"),
        Ok(())
    );
    let first = r#"{"priority":3}"#;
    assert_eq!(customize::change(control, "blogname", first), Ok(()));
    host.state(|state| {
        assert_eq!(
            state.supports,
            [("html5".into(), vec![text("search-form")])]
        );
        assert_eq!(state.nav_menus, [("menu-1".into(), "Header".into())]);
        assert_eq!(
            state.image_sizes,
            [("wide".into(), 1200, 0, Value::Bool(true))]
        );
        assert_eq!(state.thumbnail, Some((800, 600, Value::Bool(false))));
        assert_eq!(state.editor_styles, ["editor.css"]);
        assert_eq!(state.content_width, Some(800));
        assert_eq!(state.block_styles, [("core/button".into(), "{}".into())]);
        assert_eq!(state.block_patterns, [("demo/hero".into(), "{}".into())]);
        let category = ("demo".into(), "{\"label\":\"Demo\"}".into());
        assert_eq!(state.pattern_categories, [category]);
        let left = Customized {
            kind: CustomizeKind::Control,
            id: "links".into(),
            args: "{}".into(),
            callbacks: Vec::new(),
        };
        assert_eq!(state.customized, [left]);
        let types = [
            (CustomizeKind::Section, "more".into(), vec!["<li>".into()]),
            (
                CustomizeKind::Panel,
                "own".into(),
                vec!["a".into(), "b".into()],
            ),
            (CustomizeKind::Control, "tint".into(), vec!["color".into()]),
        ];
        assert_eq!(state.customize_types, types);
        let changed = (CustomizeKind::Control, "blogname".into(), first.into());
        assert_eq!(state.presented, [changed]);
        state.fails.insert("theme-setup.remove-support");
        state.fails.insert("customize.remove");
    });
    assert_eq!(theme::add_support("x", &[]), Ok(()));
    assert!(!theme::remove_support("x"));
    assert!(!customize::remove(CustomizeKind::Control, "links"));
}

#[test]
fn the_lifecycle_and_the_wire() {
    let host: Host<Demo> = Host::default();
    host.state(|state| state.registering = true);
    assert_eq!(options::get("x"), Ok(None));
    host.state(|state| state.registering = false);
    assert_eq!(host.activate(), Ok(()));
    assert_eq!(options::get("demo_active"), Ok(Some(Value::Bool(true))));
    assert_eq!(host.deactivate(), Err("kept".into()));
    drop(host);
    assert_eq!(with(|state| state.options.len()), 0);
    assert_eq!(
        format!("{:?}", SdkError::Denied("a".into())),
        "SdkError::Denied(\"a\")"
    );
    assert_eq!(
        format!("{:?}", SdkError::Invalid("b".into())),
        "SdkError::Invalid(\"b\")"
    );
    assert_eq!(
        format!("{:?}", SdkError::Failed("c".into())),
        "SdkError::Failed(\"c\")"
    );
    let kinds = [
        ObjectKind::Post,
        ObjectKind::User,
        ObjectKind::Term,
        ObjectKind::Comment,
    ];
    assert_eq!(
        format!("{kinds:?}"),
        "[ObjectKind::Post, ObjectKind::User, ObjectKind::Term, ObjectKind::Comment]"
    );
    let hook_kinds = [
        crate::sys::hooks::HookKind::Action,
        crate::sys::hooks::HookKind::Filter,
    ];
    assert_eq!(
        format!("{hook_kinds:?}"),
        "[HookKind::Action, HookKind::Filter]"
    );
    assert_eq!(
        format!("{:?}", [AssetKind::Script, AssetKind::Style]),
        "[AssetKind::Script, AssetKind::Style]"
    );
    use crate::sys::template::PartKind;
    let parts = [
        PartKind::Header,
        PartKind::Footer,
        PartKind::Sidebar,
        PartKind::TemplatePart,
    ];
    assert_eq!(
        format!("{parts:?}"),
        "[PartKind::Header, PartKind::Footer, PartKind::Sidebar, PartKind::TemplatePart]"
    );
    let customized = [
        CustomizeKind::Panel,
        CustomizeKind::Section,
        CustomizeKind::Setting,
        CustomizeKind::Control,
        CustomizeKind::Partial,
    ];
    assert_eq!(
        format!("{customized:?}"),
        "[CustomizeKind::Panel, CustomizeKind::Section, CustomizeKind::Setting, CustomizeKind::Control, CustomizeKind::Partial]"
    );
    let values = [
        Value::Null,
        Value::Bool(true),
        Value::Int(-2),
        Value::Float(1.5),
        text("t"),
        Value::Json("[]".into()),
    ];
    for value in values {
        assert_eq!(Value::__from_wit(value.__to_wit()), value);
    }
}

/// Admin pages and the settings API (SDK 0.4): taken while registering,
/// each kin under its menu, and the sections printed from the host's
/// pieces with the plugin's own callbacks run here.
#[test]
fn menus_between_two_and_hidden_entries() {
    let host = host();
    host.state(|state| state.registering = true);
    let cb = Cb::Append;
    let added = admin::add_menu_page_at(("Page", "Menu"), "read", "own", cb, "dashicons-x", 58.5);
    assert_eq!(added, Ok(()));
    assert_eq!(admin::remove_submenu_page("own", "one"), Ok(()));
    host.state(|state| {
        let page = Page {
            parent: None,
            page_title: "Page".into(),
            menu_title: "Menu".into(),
            capability: "read".into(),
            slug: "own".into(),
            callback: Cb::Append as u32,
            icon: "dashicons-x".into(),
            position: None,
        };
        assert_eq!(state.pages_at, [(page, 58.5)]);
        assert_eq!(state.hidden_items, [("own".into(), "one".into())]);
        state.registering = false;
    });
}

#[test]
fn admin_pages_and_settings() {
    let host = host();
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(
        admin::add_options_page("T", "T", "read", "t", Cb::Append),
        denied
    );
    host.state(|state| state.registering = true);
    let added = [
        admin::add_menu_page(
            "Top",
            "Top",
            "read",
            "top",
            Cb::Append,
            "dashicons-x",
            Some(3),
        ),
        admin::add_submenu_page("top", "Sub", "Sub", "read", "sub", Cb::Append, Some(0)),
        admin::add_dashboard_page("T", "T", "read", "a", Cb::Append),
        admin::add_posts_page("T", "T", "read", "b", Cb::Append),
        admin::add_media_page("T", "T", "read", "c", Cb::Append),
        admin::add_links_page("T", "T", "read", "d", Cb::Append),
        admin::add_pages_page("T", "T", "read", "e", Cb::Append),
        admin::add_comments_page("T", "T", "read", "f", Cb::Append),
        admin::add_theme_page("T", "T", "read", "g", Cb::Append),
        admin::add_plugins_page("T", "T", "read", "h", Cb::Append),
        admin::add_management_page("T", "T", "read", "i", Cb::Append),
        admin::add_options_page("T", "T", "read", "j", Cb::Append),
        admin::register_setting("demo", "demo_x", "{}", Some(Cb::Count as u32)),
        admin::add_settings_section("main", "Main", Some(Cb::Count as u32), "demo"),
        admin::add_settings_field("x", "X", Cb::Append, "demo", "main", "{}"),
    ];
    assert!(added.iter().all(Result::is_ok));
    host.state(|state| {
        let parents: Vec<_> = state.pages.iter().map(|page| page.parent.clone()).collect();
        let files = [
            "top",
            "index.php",
            "edit.php",
            "upload.php",
            "link-manager.php",
            "edit.php?post_type=page",
            "edit-comments.php",
            "themes.php",
            "plugins.php",
            "tools.php",
            "options-general.php",
        ];
        let mut expected = vec![None];
        expected.extend(files.map(|file| Some(file.to_string())));
        assert_eq!(parents, expected);
        assert_eq!(
            state.pages.first(),
            Some(&Page {
                parent: None,
                page_title: "Top".into(),
                menu_title: "Top".into(),
                capability: "read".into(),
                slug: "top".into(),
                callback: Cb::Append as u32,
                icon: "dashicons-x".into(),
                position: Some(3),
            })
        );
        assert_eq!(
            state
                .settings
                .first()
                .map(|s| (s.group.as_str(), s.sanitize)),
            Some(("demo", Some(1)))
        );
        assert_eq!(state.sections.first().map(|s| s.callback), Some(Some(1)));
        assert_eq!(
            state.fields.first().map(|f| f.section.as_str()),
            Some("main")
        );
        state.registering = false;
        state.pieces.insert(
            "demo".into(),
            vec![
                Piece::Markup(b"<h2>".to_vec()),
                Piece::Call((Cb::Append as u32, "{}".into())),
                Piece::Call((Cb::Count as u32, "{}".into())),
            ],
        );
        state
            .printed
            .insert("settings_fields[demo]".into(), b"<input>".to_vec());
    });
    assert_eq!(
        admin::do_settings_sections::<Demo>("demo"),
        b"<h2>+demo".to_vec()
    );
    assert_eq!(
        admin::do_settings_sections::<Demo>("other"),
        Vec::<u8>::new()
    );
    assert_eq!(admin::settings_fields("demo"), Ok(b"<input>".to_vec()));
    assert_eq!(admin::settings_fields("other"), Ok(Vec::new()));
    assert_eq!(admin::wp_die("<p>No.</p>", "Stop", 403), Ok(()));
    let died = Answer::Died("<p>No.</p>".into(), "Stop".into(), 403);
    host.state(|state| assert_eq!(state.answer, Some(died)));
    assert_eq!(admin::wp_safe_redirect("/x", 301), Ok(()));
    let away = Answer::Redirect("/x".into(), 301, "WordPress".into());
    host.state(|state| assert_eq!(state.answer, Some(away)));
    assert!(admin::SUBMIT_BUTTON.contains("value=\"Save Changes\"  />"));
    // Settings errors (SDK 0.9): kept in the order added, read by setting,
    // printed as the host's notices when any is read.
    assert_eq!(admin::settings_errors(""), Vec::<u8>::new());
    assert_eq!(admin::add_settings_error("one", "a", "A", "error"), Ok(()));
    assert_eq!(
        admin::add_settings_error("two", "b", "B", "success"),
        Ok(())
    );
    host.state(|state| state.settings_notice = "<notice>".into());
    let a = (
        "one".to_string(),
        "a".to_string(),
        "A".to_string(),
        "error".to_string(),
    );
    let b = (
        "two".to_string(),
        "b".to_string(),
        "B".to_string(),
        "success".to_string(),
    );
    assert_eq!(admin::get_settings_errors("one"), vec![a.clone()]);
    assert_eq!(admin::get_settings_errors(""), vec![a, b]);
    assert_eq!(admin::get_settings_errors("three"), Vec::new());
    assert_eq!(admin::settings_errors("two"), b"<notice>".to_vec());
    assert_eq!(admin::settings_errors(""), b"<notice>".to_vec());
    assert_eq!(admin::settings_errors("three"), Vec::<u8>::new());
}

/// `admin::enqueue_media` (SDK 0.9): once a request, in a request only, and
/// a failure the test sets.
#[test]
fn enqueue_media_is_once_in_a_request() {
    let host = host();
    host.state(|state| state.registering = true);
    assert!(admin::enqueue_media(None).is_err());
    host.state(|state| state.registering = false);
    host.state(|state| state.fails.insert("admin.enqueue-media"));
    assert!(admin::enqueue_media(None).is_err());
    host.state(|state| state.fails.clear());
    assert_eq!(admin::enqueue_media(Some(7)), Ok(()));
    host.state(|state| assert_eq!(state.media, Some(Some(7))));
    assert_eq!(admin::enqueue_media(None), Ok(()));
    host.state(|state| assert_eq!(state.media, Some(Some(7))));
}

/// A route's answers (SDK 0.5): a response of a status, headers and data,
/// and an error of a code, a message and a status, as the host reads them.
#[test]
fn route_answers_are_the_json_the_host_reads() {
    let response = rest::response(201, &[("Location", "/a\"b")], "{\"x\":1}");
    let json = "{\"status\":201,\"headers\":{\"Location\":\"/a\\\"b\"},\"data\":{\"x\":1}}";
    assert_eq!(response, Value::Json(json.into()));
    assert_eq!(
        rest::response(200, &[], "null"),
        Value::Json("{\"status\":200,\"headers\":{},\"data\":null}".into())
    );
    let error = rest::error("ext_x", "No \"x\".", 409);
    let json = "{\"code\":\"ext_x\",\"message\":\"No \\\"x\\\".\",\"data\":{\"status\":409}}";
    assert_eq!(error, Value::Json(json.into()));
    let links = "{\"self\":{\"href\":\"/x\"}}";
    assert_eq!(
        rest::linked(200, &[], "[]", links),
        Value::Json(format!(
            "{{\"status\":200,\"headers\":{{}},\"data\":[],\"links\":{links}}}"
        ))
    );
}

/// A route with its schema and `$override` (SDK 0.9), in `init` only.
#[test]
fn routes_with_their_options() {
    let host = host();
    let route = rest::Route {
        namespace: "demo/v1",
        path: "/x",
        methods: &["GET"],
        callback: 1,
        permission: 2,
        args: "{}",
        schema: "{\"title\":\"x\"}",
        replace: true,
    };
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(rest::register(&route), denied);
    host.state(|state| state.registering = true);
    assert_eq!(rest::register(&route), Ok(()));
    host.state(|state| {
        let path = state.routes.first().map(|r| r.path.clone());
        assert_eq!(path.as_deref(), Some("/x"));
        assert_eq!(
            state.route_options,
            [("{\"title\":\"x\"}".to_string(), true)]
        );
    });
}

/// Front end URLs: rules and query vars in `init` only, the query vars the
/// test host answers, and the last answer kept.
#[test]
fn front_end_rules_and_answers() {
    use crate::rewrite;
    let host = host();
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(rewrite::add_rule("x$", "index.php?x=1", true), denied);
    assert_eq!(rewrite::add_query_var("x"), denied);
    assert_eq!(rewrite::add_endpoint("x", rewrite::EP_ALL, None), denied);
    assert_eq!(rewrite::add_tag("%x%", "(.+)", ""), denied);
    host.state(|state| state.registering = true);
    assert_eq!(
        rewrite::add_rule("x$", "index.php?x=$matches[1]", false),
        Ok(())
    );
    assert_eq!(rewrite::add_query_var("x"), Ok(()));
    let places = rewrite::EP_PAGES | rewrite::EP_ROOT;
    assert_eq!(rewrite::add_endpoint("a/b", places, Some("b")), Ok(()));
    assert_eq!(rewrite::add_endpoint("c", rewrite::EP_NONE, None), Ok(()));
    assert_eq!(rewrite::add_tag("%x%", "(.+)", "x="), Ok(()));
    let in_init = Err(SdkError::Failed("runs in a request, not in init".into()));
    assert_eq!(rewrite::set_404(), in_init);
    host.state(|state| state.registering = false);
    host.state(|state| {
        let rule = ("x$".into(), "index.php?x=$matches[1]".into(), false);
        assert_eq!(state.rules, [rule]);
        assert_eq!(state.query_vars, ["x"]);
        let endpoints = [
            ("a/b".into(), 4160, Some("b".into())),
            ("c".into(), 0, None),
        ];
        assert_eq!(state.endpoints, endpoints);
        assert_eq!(state.tags, [("%x%".into(), "(.+)".into(), "x=".into())]);
        state.vars.insert("x".into(), "1".into());
    });
    assert_eq!(rewrite::query_var("x").as_deref(), Some("1"));
    assert_eq!(rewrite::query_var("y"), None);
    assert_eq!(rewrite::set_404(), Ok(()));
    assert_eq!(
        host.state(|state| state.answer.clone()),
        Some(Answer::NotFound)
    );
    assert_eq!(rewrite::redirect("/a", 301, "Demo"), Ok(()));
    let moved = Answer::Redirect("/a".into(), 301, "Demo".into());
    assert_eq!(host.state(|state| state.answer.clone()), Some(moved));
    assert_eq!(rewrite::respond(410, &[("X-A", "b")], b"gone"), Ok(()));
    let headers = vec![("X-A".to_string(), "b".to_string())];
    let sent = Answer::Sent(410, headers, b"gone".to_vec());
    use rewrite::*;
    let archives = EP_DATE | EP_YEAR | EP_MONTH | EP_DAY | EP_CATEGORIES | EP_TAGS | EP_AUTHORS;
    assert_eq!(EP_ALL_ARCHIVES, archives);
    let all = EP_PERMALINK | EP_ATTACHMENT | EP_ROOT | EP_COMMENTS | EP_SEARCH | EP_PAGES;
    assert_eq!(EP_ALL, all | archives);
    assert_eq!(host.state(|state| state.answer.clone()), Some(sent));
    assert_eq!(rewrite::respond(rewrite::PAGE_STATUS, &[], b"x"), Ok(()));
    let own = Answer::Sent(0, Vec::new(), b"x".to_vec());
    assert_eq!(host.state(|state| state.answer.clone()), Some(own));
    host.state(|state| state.fails.insert("rewrite.respond"));
    assert_eq!(
        rewrite::respond(200, &[], b""),
        Err(failed("rewrite.respond"))
    );
}

/// A file of the uploads folder is the request's answer, with the name and
/// type it is sent as and whether it is shown inline.
#[test]
fn a_file_is_the_answer() {
    let host = host();
    assert_eq!(files::serve("dl/a.pdf", "a.pdf", None, false), Ok(()));
    let plain = Answer::File("dl/a.pdf".into(), "a.pdf".into(), None, false);
    assert_eq!(host.state(|state| state.answer.clone()), Some(plain));
    assert_eq!(files::serve("dl/b", "b.bin", Some("text/x"), true), Ok(()));
    let typed = Answer::File("dl/b".into(), "b.bin".into(), Some("text/x".into()), true);
    assert_eq!(host.state(|state| state.answer.clone()), Some(typed));
    host.state(|state| state.fails.insert("files.serve"));
    assert_eq!(
        files::serve("dl/a.pdf", "a.pdf", None, false),
        Err(failed("files.serve"))
    );
}

/// The files an extension keeps (SDK 0.9) are bytes in the host's state by
/// folder and name: appended or started over, read in pieces, listed with
/// their sizes, an upload that arrived kept once, and removed.
#[test]
fn kept_files_are_appended_read_listed_and_removed() {
    let host = host();
    let now = host.state(|state| state.now.unsigned_abs());
    assert_eq!(files::append("ext/a.csv", b"ab", false), Ok(2));
    assert_eq!(files::append("ext/a.csv", b"cd", false), Ok(4));
    assert_eq!(files::append("ext/b.csv", b"x", true), Ok(1));
    assert_eq!(files::append("other/c.csv", b"y", false), Ok(1));
    assert_eq!(files::read("ext/a.csv", 1, 2), Ok(b"bc".to_vec()));
    assert_eq!(files::read("ext/a.csv", 3, 9), Ok(b"d".to_vec()));
    assert_eq!(files::read("ext/a.csv", 9, 2), Ok(Vec::new()));
    assert_eq!(
        files::read("ext/none", 0, 1),
        Err(SdkError::Failed("ext/none is not kept".into()))
    );
    // A file one sub folder down is listed in its sub folder only.
    assert_eq!(files::append("ext/day/d.csv", b"w", false), Ok(1));
    let listed = vec![("a.csv".into(), 4, now), ("b.csv".into(), 1, now)];
    assert_eq!(files::list("ext"), Ok(listed));
    assert_eq!(files::list("ext/day"), Ok(vec![("d.csv".into(), 1, now)]));
    assert_eq!(files::append("ext/a.csv", b"z", true), Ok(1));
    host.state(|state| state.uploads.insert("up-1".into(), b"hello".to_vec()));
    assert_eq!(files::keep_upload("up-1", "ext/in.csv"), Ok(5));
    let again = files::keep_upload("up-1", "ext/in.csv");
    assert_eq!(
        again,
        Err(SdkError::Failed(
            "up-1 did not arrive or ext/in.csv is kept".into()
        ))
    );
    // Another that arrived does not take a kept file's place.
    host.state(|state| state.uploads.insert("up-3".into(), b"other".to_vec()));
    assert_eq!(
        files::keep_upload("up-3", "ext/in.csv"),
        Err(SdkError::Failed(
            "up-3 did not arrive or ext/in.csv is kept".into()
        ))
    );
    assert_eq!(files::read("ext/in.csv", 0, 9), Ok(b"hello".to_vec()));
    assert_eq!(
        files::keep_upload("up-2", "ext/x.csv"),
        Err(SdkError::Failed(
            "up-2 did not arrive or ext/x.csv is kept".into()
        ))
    );
    assert_eq!(files::remove("ext/in.csv"), Ok(true));
    assert_eq!(files::remove("ext/in.csv"), Ok(false));
    for call in [
        "files.list",
        "files.read",
        "files.append",
        "files.keep-upload",
        "files.remove",
    ] {
        host.state(|state| state.fails.insert(call));
    }
    assert_eq!(files::list("ext"), Err(failed("files.list")));
    assert_eq!(files::read("ext/a.csv", 0, 1), Err(failed("files.read")));
    assert_eq!(
        files::append("ext/a.csv", b"", false),
        Err(failed("files.append"))
    );
    assert_eq!(
        files::keep_upload("up-1", "ext/z"),
        Err(failed("files.keep-upload"))
    );
    assert_eq!(files::remove("ext/a.csv"), Err(failed("files.remove")));
}

/// The links and the reads of posts, terms and users (SDK 0.6) cross by
/// WordPress's names: `false` and an empty field are none, a count is read
/// from PHP's numeric string, lists stay JSON.
#[test]
fn links_and_reads_cross_by_name() {
    let host = host();
    let json = |json: &str| Value::Json(json.into());
    let values = [
        ("get_permalink[Int(1)]", text("http://site.test/?p=1")),
        ("get_permalink[Int(9)]", Value::Bool(false)),
        (
            "get_term_link[Int(1), Text(\"category\")]",
            text("http://site.test/?cat=1"),
        ),
        (
            "get_term_link[Int(9), Text(\"category\")]",
            Value::Bool(false),
        ),
        (
            "get_author_posts_url[Int(1)]",
            text("http://site.test/?author=1"),
        ),
        (
            "get_search_link[Text(\"a b\")]",
            text("http://site.test/?s=a+b"),
        ),
        (
            "get_post_field[Text(\"comment_status\"), Int(1)]",
            text("open"),
        ),
        ("get_post_field[Text(\"comment_count\"), Int(1)]", text("2")),
        ("get_post_field[Text(\"comment_count\"), Int(9)]", text("")),
        (
            "get_post_field[Text(\"comment_count\"), Int(8)]",
            text("many"),
        ),
        (
            "get_the_author_meta[Text(\"display_name\"), Int(1)]",
            text("Jo"),
        ),
        (
            "the_author_meta[Text(\"display_name\"), Int(1)]",
            text("Jo of PHP"),
        ),
        (
            "get_user_meta[Int(1), Text(\"twitter\"), Bool(true)]",
            text("jo"),
        ),
        (
            "count_user_posts[Int(1), Json(\"[\\\"post\\\",\\\"page\\\"]\"), Bool(true)]",
            text("3"),
        ),
        ("get_users[Json(\"{}\")]", json("[{\"ID\":1}]")),
        ("WP_User_Query[Json(\"{}\")]", json("{\"total_users\":0}")),
        (
            "get_the_terms[Int(1), Text(\"category\")]",
            Value::Bool(false),
        ),
        (
            "get_term[Int(1), Text(\"category\")]",
            json("{\"term_id\":1}"),
        ),
        ("get_terms[Json(\"{}\")]", json("[1]")),
        ("get_post_field[Text(\"post_title\"), Int(1)]", text("Hi")),
        ("the_title_attribute[Int(1)]", text("Hi")),
        ("the_title_attribute[Int(2)]", Value::Null),
        ("force_balance_tags[Text(\"<b>\")]", text("<b></b>")),
    ];
    host.state(|state| {
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    let link = |link: &str| Ok(Some(link.to_string()));
    assert_eq!(reads::get_permalink(1), link("http://site.test/?p=1"));
    assert_eq!(reads::get_permalink(9), Ok(None));
    let term = reads::get_term_link(1, "category");
    assert_eq!(term, link("http://site.test/?cat=1"));
    assert_eq!(reads::get_term_link(9, "category"), Ok(None));
    let author = reads::get_author_posts_url(1);
    assert_eq!(author, Ok("http://site.test/?author=1".into()));
    let search = reads::get_search_link("a b");
    assert_eq!(search, Ok("http://site.test/?s=a+b".into()));
    assert_eq!(reads::comment_status(1), Ok("open".into()));
    assert_eq!(reads::comment_count(1), Ok(Some(2)));
    assert_eq!(reads::comment_count(9), Ok(None));
    let not_a_count = SdkError::Failed("\"many\" is not a count".into());
    assert_eq!(reads::comment_count(8), Err(not_a_count));
    let name = reads::get_the_author_meta("display_name", 1);
    assert_eq!(name, Ok("Jo".into()));
    let printed = reads::the_author_meta("display_name", 1);
    assert_eq!(printed, Ok("Jo of PHP".into()));
    assert_eq!(reads::get_user_meta(1, "twitter"), Ok(text("jo")));
    assert_eq!(reads::count_user_posts(1, &["post", "page"]), Ok(3));
    assert_eq!(reads::get_users("{}"), Ok(json("[{\"ID\":1}]")));
    let counted = Ok(json("{\"total_users\":0}"));
    assert_eq!(reads::wp_user_query("{}"), counted);
    let none = reads::get_the_terms(1, "category");
    assert_eq!(none, Ok(Value::Bool(false)));
    let term = reads::get_term(1, "category");
    assert_eq!(term, Ok(json("{\"term_id\":1}")));
    assert_eq!(reads::get_terms("{}"), Ok(json("[1]")));
    assert_eq!(reads::get_post_field("post_title", 1), Ok("Hi".into()));
    assert_eq!(reads::the_title_attribute(1), Ok(Some("Hi".into())));
    assert_eq!(reads::the_title_attribute(2), Ok(None));
    assert_eq!(reads::force_balance_tags("<b>"), Ok("<b></b>".into()));
    // An ID past PHP's integers names nothing, as the largest of them.
    host.state(|state| {
        let key = format!("get_permalink[Int({})]", i64::MAX);
        state.values.insert(key, Value::Bool(false));
    });
    assert_eq!(reads::get_permalink(u64::MAX), Ok(None));
    host.state(|state| state.fails.insert("context.get"));
    assert_eq!(reads::get_permalink(1), Err(failed("context.get")));
    assert_eq!(reads::comment_count(1), Err(failed("context.get")));
    assert_eq!(reads::the_title_attribute(1), Err(failed("context.get")));
}

/// A plugin's page context and the host's escaping and text functions (SDK
/// 0.6) answer from the answers held for the template tags, by name or by
/// name and arguments; `esc_html()` and `esc_attr()` run in the component.
#[test]
fn a_plugin_reads_the_page_and_escapes() {
    let host = host();
    let escaped = "&lt;a href=&#039;x&#039;&gt;&amp; &amp;&lt;/a&gt;";
    assert_eq!(format::esc_html("<a href='x'>&amp; &</a>"), escaped);
    assert_eq!(format::esc_attr("\"&lt;&"), "&quot;&lt;&amp;");
    let unserved = |name: &str| SdkError::Invalid(format!("{name} is not served by the test host"));
    assert_eq!(context::is_404(), Ok(false));
    assert_eq!(context::request_uri(), Err(unserved("REQUEST_URI")));
    let held = [
        "is_front_page",
        "is_single",
        "is_archive",
        "is_tag",
        "is_search",
        "is_paged",
        "in_the_loop",
        "is_singular[Json(\"[\\\"page\\\",\\\"post\\\"]\")]",
    ];
    host.state(|state| state.conditionals.extend(held.map(String::from)));
    let answers = [
        context::is_front_page(),
        context::is_home(),
        context::is_single(),
        context::is_page(),
        context::is_archive(),
        context::is_category(),
        context::is_tag(),
        context::is_author(),
        context::is_search(),
        context::is_404(),
        context::is_paged(),
        context::is_rtl(),
        context::in_the_loop(),
        context::is_singular(&["page", "post"]),
        context::is_singular(&[]),
        context::is("is_tag", &[]),
    ];
    let answers = answers.map(|answer| answer == Ok(true));
    let expected = [
        true, false, true, false, true, false, true, false, true, false, true, false, true, true,
        false, true,
    ];
    assert_eq!(answers, expected);
    host.state(|state| state.conditionals.insert("is_singular".into()));
    assert_eq!(context::is_singular(&[]), Ok(true));
    assert_eq!(context::is_feed(), Ok(false));
    let supports = "current_theme_supports[Text(\"html5\"), Text(\"script\")]";
    host.state(|state| {
        state
            .conditionals
            .extend(["is_feed", supports].map(String::from))
    });
    assert_eq!(context::is_feed(), Ok(true));
    let html5 = |args: &[&str]| context::current_theme_supports("html5", args);
    assert_eq!((html5(&["script"]), html5(&[])), (Ok(true), Ok(false)));
    host.state(|state| state.fails.insert("context.conditional"));
    assert_eq!(context::is_tag(), Err(failed("context.conditional")));
    let values = [
        ("get_queried_object_id", Value::Int(7)),
        ("get_queried_object", Value::Json("{\"ID\":7}".into())),
        ("get_the_ID", Value::Int(3)),
        ("REQUEST_URI", text("/?p=7")),
        ("home_url[Text(\"/a\")]", text("http://site.test/a")),
        (
            "get_rest_url[Null, Text(\"wp/v2\")]",
            text("http://site.test/wp-json/wp/v2"),
        ),
        ("get_locale", text("en_US")),
        ("esc_url[Text(\"a b\")]", text("http://a%20b")),
        ("esc_url_raw[Text(\"a b&c\")]", text("http://a%20b&c")),
        (
            "esc_url[Text(\"x:y\"), Json(\"[\\\"x\\\",\\\"y\\\"]\")]",
            text("x:y"),
        ),
        (
            "wp_strip_all_tags[Text(\"<b>a</b>\"), Bool(true)]",
            text("a"),
        ),
        ("wptexturize[Text(\"a -- b\")]", text("a \u{2013} b")),
        ("make_clickable[Text(\"a.test\")]", text("<a>a.test</a>")),
        ("strip_shortcodes[Text(\"[gallery]a\")]", text("a")),
        ("do_shortcode[Text(\"[ext]a[/ext]\")]", text("<b>a</b>")),
        ("get_the_excerpt[Int(5)]", text("Five")),
        ("wp_hash[Text(\"d\")]", text("0123")),
        ("wp_hash[Text(\"d\"), Text(\"own\")]", text("4567")),
        ("determine_locale", text("en_US")),
        ("switch_to_locale[Text(\"en_US\")]", Value::Bool(true)),
        ("switch_to_locale[Text(\"de_DE\")]", Value::Bool(false)),
        ("restore_previous_locale", text("en_US")),
        (
            "get_avatar_url[Int(1), Json(\"{\\\"size\\\":96}\")]",
            text("https://avatar/96"),
        ),
        (
            "get_avatar_url[Text(\"a@b.test\")]",
            text("https://avatar/a"),
        ),
    ];
    host.state(|state| {
        state.fails.clear();
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    assert_eq!(context::get_queried_object_id(), Ok(7));
    let queried = context::get_queried_object();
    assert_eq!(queried, Ok(Value::Json("{\"ID\":7}".into())));
    assert_eq!(context::get_the_id(), Ok(Some(3)));
    assert_eq!(context::request_uri(), Ok("/?p=7".into()));
    assert_eq!(context::home_url("/a"), Ok("http://site.test/a".into()));
    let rest = context::get_rest_url("wp/v2");
    assert_eq!(rest, Ok("http://site.test/wp-json/wp/v2".into()));
    assert_eq!(context::get_locale(), Ok("en_US".into()));
    assert_eq!(format::esc_url("a b", None), Ok("http://a%20b".into()));
    let url = format::esc_url("x:y", Some(&["x", "y"]));
    assert_eq!(url, Ok("x:y".into()));
    assert_eq!(
        format::esc_url_raw("a b&c", None),
        Ok("http://a%20b&c".into())
    );
    let stripped = format::wp_strip_all_tags("<b>a</b>", true);
    assert_eq!(stripped, Ok("a".into()));
    assert_eq!(format::wptexturize("a -- b"), Ok("a \u{2013} b".into()));
    let linked = format::make_clickable("a.test");
    assert_eq!(linked, Ok("<a>a.test</a>".into()));
    assert_eq!(format::strip_shortcodes("[gallery]a"), Ok("a".into()));
    let expanded = format::do_shortcode("[ext]a[/ext]");
    assert_eq!(expanded, Ok("<b>a</b>".into()));
    assert_eq!(format::get_the_excerpt(5), Ok("Five".into()));
    let far = SdkError::Invalid(format!("no post {}", u64::MAX));
    assert_eq!(format::get_the_excerpt(u64::MAX), Err(far));
    assert_eq!(format::wp_hash("d"), Ok("0123".into()));
    assert_eq!(format::wp_hash_scheme("d", "own"), Ok("4567".into()));
    assert_eq!(context::determine_locale(), Ok("en_US".into()));
    assert_eq!(context::switch_to_locale("en_US"), Ok(true));
    assert_eq!(context::switch_to_locale("de_DE"), Ok(false));
    let restored = context::restore_previous_locale();
    assert_eq!(restored, Ok(Some("en_US".into())));
    let avatar = format::get_avatar_url(&Value::Int(1), Some(96));
    assert_eq!(avatar, Ok("https://avatar/96".into()));
    let avatar = format::get_avatar_url(&text("a@b.test"), None);
    assert_eq!(avatar, Ok("https://avatar/a".into()));
    // `false`, and an id that is none.
    let values = [
        ("get_the_ID", Value::Bool(false)),
        ("get_queried_object_id", Value::Null),
        ("get_locale", Value::Int(1)),
        ("restore_previous_locale", Value::Bool(false)),
    ];
    host.state(|state| {
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    assert_eq!(context::get_the_id(), Ok(None));
    assert_eq!(context::get_queried_object_id(), Ok(0));
    let not_text = SdkError::Failed("Int(1) is not text".into());
    assert_eq!(context::get_locale(), Err(not_text));
    assert_eq!(context::restore_previous_locale(), Ok(None));
    host.state(|state| state.fails.insert("context.get"));
    assert_eq!(context::get_locale(), Err(failed("context.get")));
    assert_eq!(format::wp_hash("d"), Err(failed("context.get")));
    let scheme = format::wp_hash_scheme("d", "own");
    assert_eq!(scheme, Err(failed("context.get")));
    assert_eq!(context::determine_locale(), Err(failed("context.get")));
    assert_eq!(
        context::switch_to_locale("en_US"),
        Err(failed("context.get"))
    );
    let restored = context::restore_previous_locale();
    assert_eq!(restored, Err(failed("context.get")));
    assert_eq!(context::get_the_id(), Err(failed("context.get")));
    let id = context::get_queried_object_id();
    assert_eq!(id, Err(failed("context.get")));
}

/// The site's URLs (SDK 0.8) answer what the host holds for each name and
/// its arguments: a path, and a scheme or null.
#[test]
fn urls_are_the_host_s() {
    let host = host();
    let held = [
        ("site_url[Text(\"x\"), Text(\"https\")]", "s"),
        ("home_url[Text(\"\"), Null]", "h"),
        ("admin_url[Text(\"edit.php\"), Null]", "a"),
        ("network_site_url[Text(\"\"), Null]", "ns"),
        ("network_home_url[Text(\"\"), Null]", "nh"),
        ("network_admin_url[Text(\"\"), Null]", "na"),
        ("self_admin_url[Text(\"\"), Null]", "sa"),
        ("includes_url[Text(\"js\"), Null]", "i"),
        ("content_url[Text(\"\")]", "c"),
        ("rest_url[Text(\"ext\")]", "r"),
        ("plugins_url[Text(\"a.js\")]", "p"),
        ("plugin_dir_url", "pd"),
        ("plugin_dir_path", "pp"),
        ("plugin_basename", "pb"),
        ("wp_login_url[Text(\"/\"), Bool(true)]", "l"),
        ("wp_registration_url", "rg"),
        ("wp_lostpassword_url[Text(\"\")]", "lp"),
        ("wp_upload_dir[Text(\"2026/05\")]", "u"),
        ("wp_upload_dir[Null]", "n"),
    ];
    host.state(|state| {
        let held = held.map(|(name, url)| (name.to_string(), text(url)));
        state.values.extend(held);
    });
    let answers = [
        urls::site_url("x", Some("https")),
        urls::home_url("", None),
        urls::admin_url("edit.php", None),
        urls::network_site_url("", None),
        urls::network_home_url("", None),
        urls::network_admin_url("", None),
        urls::self_admin_url("", None),
        urls::includes_url("js", None),
        urls::content_url(""),
        urls::rest_url("ext"),
        urls::plugins_url("a.js"),
        urls::plugin_dir_url(),
        urls::plugin_dir_path(),
        urls::plugin_basename(),
        urls::wp_login_url("/", true),
        urls::wp_registration_url(),
        urls::wp_lostpassword_url(""),
        crate::format::text(urls::wp_upload_dir(Some("2026/05"))),
        crate::format::text(urls::wp_upload_dir(None)),
    ];
    let expected = held.map(|(_, url)| Ok(url.to_string()));
    assert_eq!(answers, expected);
}

/// The conditionals SDK 0.8 adds, the request data and the site's
/// information answer what the host holds.
#[test]
fn basics_are_the_host_s() {
    let host = host();
    let held = [
        "is_ssl",
        "is_date",
        "is_month",
        "is_time",
        "is_preview",
        "is_tax",
        "is_admin",
        "is_network_admin",
        "wp_doing_ajax",
        "is_user_logged_in",
    ];
    host.state(|state| state.conditionals.extend(held.map(String::from)));
    let answers = [
        context::is_ssl(),
        context::is_attachment(),
        context::is_date(),
        context::is_day(),
        context::is_month(),
        context::is_year(),
        context::is_time(),
        context::is_embed(),
        context::is_preview(),
        context::is_privacy_policy(),
        context::is_tax(),
        context::is_page_template(),
        context::is_admin(),
        context::is_blog_admin(),
        context::is_network_admin(),
        context::is_multisite(),
        context::wp_doing_ajax(),
        context::wp_doing_cron(),
        context::is_user_logged_in(),
    ];
    let answers = answers.map(|answer| answer == Ok(true));
    let expected = [
        true, false, true, false, true, false, true, false, true, false, true, false, true, false,
        true, false, true, false, true,
    ];
    assert_eq!(answers, expected);
    assert_eq!(context::is_admin_bar_showing(), Ok(false));
    host.state(|state| state.conditionals.extend(["is_favicon".to_string()]));
    let kinds = [
        context::is_robots(),
        context::is_favicon(),
        context::is_trackback(),
    ];
    assert_eq!(kinds, [Ok(false), Ok(true), Ok(false)]);
    host.state(|state| {
        state
            .conditionals
            .extend(["is_admin_bar_showing".to_string()])
    });
    assert_eq!(context::is_admin_bar_showing(), Ok(true));
    host.state(|state| {
        state.values.insert("content_width".into(), Value::Null);
    });
    assert_eq!(context::content_width(), Ok(None));
    host.state(|state| {
        state.values.insert("content_width".into(), Value::Int(800));
    });
    assert_eq!(context::content_width(), Ok(Some(800)));
    // A width that is no `u32` is none.
    for width in [-1, 4_294_967_296] {
        host.state(|state| {
            state
                .values
                .insert("content_width".into(), Value::Int(width));
        });
        assert_eq!(context::content_width(), Ok(None), "{width}");
    }
    let menus = Value::Json("{\"primary\":\"Primary\"}".into());
    host.state(|state| {
        state
            .values
            .insert("get_registered_nav_menus".into(), menus.clone());
    });
    assert_eq!(context::get_registered_nav_menus(), Ok(menus));
    host.state(|state| {
        state.get = "{\"a\":\"1\"}".into();
        state.request = "{\"a\":\"2\"}".into();
        state.cookies.insert("ext_pref".into(), b"dark".to_vec());
    });
    assert_eq!(superglobals::get(), Ok("{\"a\":\"1\"}".into()));
    assert_eq!(superglobals::request(), Ok("{\"a\":\"2\"}".into()));
    assert_eq!(superglobals::cookie("ext_pref"), Ok(Some(b"dark".to_vec())));
    assert_eq!(superglobals::cookie("other"), Ok(None));
    let nonce = ("Nonce".to_string(), b"n1".to_vec());
    host.state(|state| state.request_headers.push(nonce));
    assert_eq!(headers::get_header("nonce"), Ok(Some(b"n1".to_vec())));
    assert_eq!(headers::get_header("other"), Ok(None));
    assert_eq!(headers::set_cookie("ext_pref", b"dark", 9), Ok(()));
    assert_eq!(headers::clear_cookie("ext_c_1"), Ok(()));
    assert_eq!(headers::header("Vary", "Cookie"), Ok(()));
    assert!(!host.state(|state| state.nocache));
    assert_eq!(headers::nocache_headers(), Ok(()));
    host.state(|state| {
        let set = [
            ("ext_pref".into(), b"dark".to_vec(), 9),
            ("ext_c_1".into(), Vec::new(), 0),
        ];
        assert_eq!(state.set_cookies, set);
        assert_eq!(state.sent_headers, [("Vary".into(), "Cookie".into())]);
        assert!(state.nocache);
    });
    let values = [
        ("get_bloginfo[Text(\"name\")]", text("Site")),
        (
            "get_bloginfo[Text(\"name\"), Text(\"display\")]",
            text("Site!"),
        ),
        ("is_plugin_active[Text(\"a/a.php\")]", Value::Bool(true)),
        ("is_plugin_inactive[Text(\"a/a.php\")]", Value::Bool(false)),
        ("wp_get_theme", Value::Json("{\"Name\":\"T\"}".into())),
        ("wp_max_upload_size", Value::Int(1 << 20)),
        (
            r#"wp_get_global_settings[Json("[\"layout\",\"contentSize\"]")]"#,
            text("645px"),
        ),
        (
            r#"wp_get_global_styles[Json("[]"), Json("{\"block_name\":\"core/button\"}")]"#,
            Value::Json("{}".into()),
        ),
        (
            r#"wp_get_global_styles[Json("[]"), Json("{\"transforms\":[\"resolve-variables\"]}")]"#,
            Value::Int(1),
        ),
        (
            r#"wp_get_global_styles[Json("[\"color\"]"), Json("{\"block_name\":\"core/code\",\"transforms\":[\"resolve-variables\"]}")]"#,
            Value::Int(2),
        ),
        (
            r#"wp_get_global_stylesheet[Json("[\"variables\",\"presets\"]")]"#,
            text(":root{--a:1}"),
        ),
        (
            r#"wp_get_global_stylesheet[Json("[]")]"#,
            text(":root{--a:1}body{b:c}"),
        ),
    ];
    host.state(|state| {
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    assert_eq!(site::get_bloginfo("name"), Ok("Site".into()));
    assert_eq!(site::get_bloginfo_display("name"), Ok("Site!".into()));
    assert_eq!(site::is_plugin_active("a/a.php"), Ok(true));
    assert_eq!(site::is_plugin_inactive("a/a.php"), Ok(false));
    let theme = site::wp_get_theme();
    assert_eq!(theme, Ok(Value::Json("{\"Name\":\"T\"}".into())));
    assert_eq!(site::wp_max_upload_size(), Ok(1 << 20));
    let width = site::wp_get_global_settings(&["layout", "contentSize"], None);
    assert_eq!(width, Ok(text("645px")));
    let button = site::wp_get_global_styles(&[], Some("core/button"));
    assert_eq!(button, Ok(Value::Json("{}".into())));
    let resolved = site::wp_get_global_styles_resolved;
    assert_eq!(resolved(&[], None), Ok(Value::Int(1)));
    assert_eq!(resolved(&["color"], Some("core/code")), Ok(Value::Int(2)));
    let sheet = site::wp_get_global_stylesheet;
    assert_eq!(sheet(&["variables", "presets"]), Ok(":root{--a:1}".into()));
    assert_eq!(sheet(&[]), Ok(":root{--a:1}body{b:c}".into()));
    host.state(|state| state.fails.insert("context.get"));
    assert_eq!(site::wp_max_upload_size(), Err(failed("context.get")));
}

/// The asset helpers of SDK 0.8 over what the plugin registered and
/// enqueued, and the Ajax answers as the requests' answers.
#[test]
fn asset_helpers_and_ajax_answers() {
    let host = host();
    let script = Asset {
        kind: AssetKind::Script,
        handle: "a".into(),
        src: "a.js".into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    host.state(|state| {
        state.assets.push(script.clone());
        state.enqueued.push((AssetKind::Script, "a".into()));
    });
    assert_eq!(assets::localize("a", "aData", "{\"n\":1}"), Ok(true));
    assert_eq!(assets::localize("b", "bData", "{}"), Ok(false));
    assert_eq!(assets::is(AssetKind::Script, "a", "enqueued"), Ok(true));
    assert_eq!(assets::is(AssetKind::Script, "a", "done"), Ok(false));
    assert_eq!(assets::dequeue(AssetKind::Script, "a"), Ok(()));
    assert_eq!(assets::is(AssetKind::Script, "a", "enqueued"), Ok(false));
    assert_eq!(assets::is(AssetKind::Script, "a", "registered"), Ok(true));
    assert_eq!(assets::deregister(AssetKind::Script, "a"), Ok(()));
    assert_eq!(assets::is(AssetKind::Script, "a", "registered"), Ok(false));
    let localized = host.state(|state| state.localized.clone());
    assert_eq!(
        localized[0],
        ("a".into(), "aData".into(), "{\"n\":1}".into())
    );
    let answer = || host.state(|state| state.answer.take());
    let json = vec![(
        "Content-Type".to_string(),
        "application/json; charset=UTF-8".to_string(),
    )];
    let html = vec![(
        "Content-Type".to_string(),
        "text/html; charset=UTF-8".to_string(),
    )];
    assert_eq!(ajax::wp_send_json_success(Some("1"), None), Ok(()));
    let sent = |status, headers: &Vec<(String, String)>, body: &str| {
        Some(Answer::Sent(
            status,
            headers.clone(),
            body.as_bytes().to_vec(),
        ))
    };
    assert_eq!(answer(), sent(200, &json, "{\"success\":true,\"data\":1}"));
    assert_eq!(ajax::wp_send_json_error(None, Some(401)), Ok(()));
    assert_eq!(answer(), sent(401, &json, "{\"success\":false}"));
    let referer = "check_ajax_referer[Text(\"a\"), Bool(false)]";
    host.state(|state| state.values.insert(referer.into(), Value::Int(2)));
    assert_eq!(ajax::check_ajax_referer("a", None), Ok(Some(2)));
    let named = "check_ajax_referer[Text(\"a\"), Text(\"n\")]";
    host.state(|state| state.values.insert(named.into(), Value::Bool(false)));
    assert_eq!(ajax::check_ajax_referer("a", Some("n")), Ok(None));
    assert_eq!(answer(), sent(403, &html, "-1"));
}

fn unhex(hex: &str) -> String {
    let pairs = hex.as_bytes().chunks(2);
    let bytes =
        pairs.map(|pair| u8::from_str_radix(core::str::from_utf8(pair).unwrap(), 16).unwrap());
    String::from_utf8(bytes.collect()).unwrap()
}

/// `absint()` of strings and `sanitize_key()` answer as PHP does
/// (`reference/sdk/helpers-golden.php`); other values cast as PHP casts them.
#[test]
fn component_helpers_answer_as_php() {
    let golden = include_str!("../../tests/golden/helpers.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [function, input, output] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let (input, output) = (unhex(input), unhex(output));
        let ours = match function {
            "absint" => crate::wp::absint(&text(&input)).to_string(),
            "sanitize_key" => crate::wp::sanitize_key(&input),
            _ => continue,
        };
        assert_eq!(ours, output, "{function} {input:?}");
        seen += 1;
    }
    assert_eq!(seen, 23);
    let cast = [
        (Value::Int(-3), 3),
        (Value::Float(-2.7), 2),
        (Value::Float(f64::NAN), 0),
        (Value::Bool(true), 1),
        (Value::Bool(false), 0),
        (Value::Null, 0),
    ];
    for (value, expected) in cast {
        assert_eq!(crate::wp::absint(&value), expected, "{value:?}");
    }
}

/// The host's helpers answer what it holds for each.
#[test]
fn host_helpers_are_the_host_s() {
    let host = host();
    let held = [
        ("sanitize_text_field[Text(\" a \")]", "a"),
        ("sanitize_email[Text(\"a b@x.test\")]", "ab@x.test"),
        ("sanitize_title[Text(\"A B\"), Text(\"save\")]", "a-b"),
        ("sanitize_title[Text(\"C\"), Text(\"query\")]", "c"),
        ("sanitize_title[Text(\"<b>\"), Text(\"save\")]", ""),
        ("remove_accents[Text(\"é\")]", "e"),
        ("sanitize_user[Text(\"a+\")]", "a+"),
        ("sanitize_user[Text(\"a+\"), Bool(true)]", "a"),
        (
            "wp_privacy_anonymize_data[Text(\"ip\"), Text(\"192.0.2.9\")]",
            "192.0.2.0",
        ),
        ("esc_js[Text(\"'\")]", "\\'"),
        ("wp_kses_post[Text(\"<b>\")]", "<b></b>"),
        ("wp_kses[Text(\"<i>\"), Text(\"{}\")]", "kept"),
        (
            "add_query_arg[Json(\"{\\\"a\\\":\\\"1\\\",\\\"b\\\":false}\"), Text(\"/x\")]",
            "/x?a=1",
        ),
        (
            "remove_query_arg[Json(\"[\\\"a\\\"]\"), Text(\"/x?a=1\")]",
            "/x",
        ),
    ];
    host.state(|state| {
        let held = held.map(|(name, answer)| (name.to_string(), text(answer)));
        state.values.extend(held);
    });
    let answers = [
        crate::wp::sanitize_text_field(" a "),
        crate::wp::sanitize_email("a b@x.test"),
        crate::wp::sanitize_title("A B"),
        crate::wp::sanitize_title_as("C", "none", "query"),
        crate::wp::sanitize_title_as("<b>", "", "save"),
        crate::wp::remove_accents("é"),
        crate::wp::sanitize_user("a+", false),
        crate::wp::sanitize_user("a+", true),
        crate::wp::wp_privacy_anonymize_data("ip", "192.0.2.9"),
        crate::wp::esc_js("'"),
        crate::wp::wp_kses_post("<b>"),
        crate::wp::wp_kses("<i>", "{}"),
        crate::wp::add_query_arg(&[("a", Some("1")), ("b", None)], "/x"),
        crate::wp::remove_query_arg(&["a"], "/x?a=1"),
    ];
    assert_eq!(answers, held.map(|(_, answer)| Ok(answer.to_string())));
    let empty = crate::wp::sanitize_title_as("<b>", "none", "save");
    assert_eq!(empty, Ok("none".into()));
    assert!(crate::wp::sanitize_title_as("not held", "none", "save").is_err());
}

/// Policy texts (SDK 0.10) are kept as given, and an exporter or eraser is
/// added to the list it is given, after core's.
#[test]
fn personal_data_entries_and_policy_texts() {
    use crate::privacy::{add_policy_content, with_eraser, with_exporter};
    let host = host();
    assert_eq!(add_policy_content("Shop", "<p>We keep orders.</p>"), Ok(()));
    host.state(|state| {
        let kept = ("Shop".to_string(), "<p>We keep orders.</p>".to_string());
        assert_eq!(state.policies, [kept]);
    });
    let entry =
        "\"shop\":{\"exporter_friendly_name\":\"The \\\"shop\\\"\",\"callback\":\"shop_export\"}";
    let core = r#"{"wordpress-user":{"callback":"x"}}"#;
    let with = |list: Value| with_exporter(list, "shop", "The \"shop\"", "shop_export");
    let both = r#"{"wordpress-user":{"callback":"x"},"#;
    assert_eq!(
        with(Value::Json(core.into())),
        Value::Json(alloc::format!("{both}{entry}}}"))
    );
    for empty in ["[]", "{}", " { } "] {
        assert_eq!(
            with(Value::Json(empty.into())),
            Value::Json(alloc::format!("{{{entry}}}")),
            "{empty}"
        );
    }
    assert_eq!(with(Value::Null), with(Value::Json("[]".into())));
    let eraser = r#"{"shop":{"eraser_friendly_name":"Shop","callback":"shop_erase"}}"#;
    assert_eq!(
        with_eraser(Value::Null, "shop", "Shop", "shop_erase"),
        Value::Json(eraser.into())
    );
}

/// The nonce helpers over the current user's nonces and the host's checks.
#[test]
fn nonce_helpers_use_the_current_user_s_nonces() {
    let host = host();
    let field = crate::wp::wp_nonce_field("save", "_wpnonce", false);
    let expected =
        "<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"nonce-save\" />";
    assert_eq!(field, Ok(expected.into()));
    let removed = "remove_query_arg[Json(\"[\\\"_wp_http_referer\\\"]\"), Text(\"/x?a=1\")]";
    host.state(|state| {
        state
            .server
            .insert("REQUEST_URI".into(), Some(b"/x?a=1".to_vec()));
        state.values.insert(removed.into(), Value::from("/x?a=1"));
        state
            .values
            .insert("esc_url[Text(\"/x?a=1\")]".into(), Value::from("/x?a=1"));
    });
    let referer = "<input type=\"hidden\" name=\"_wp_http_referer\" value=\"/x?a=1\" />";
    let with = crate::wp::wp_nonce_field("save", "_wpnonce", true);
    assert_eq!(with, Ok(alloc::format!("{expected}{referer}")));
    let added =
        "add_query_arg[Json(\"{\\\"_wpnonce\\\":\\\"nonce-go\\\"}\"), Text(\"/x?a=1&b=2\")]";
    let checked = "check_admin_referer[Text(\"go\"), Text(\"_wpnonce\")]";
    host.state(|state| {
        state
            .values
            .insert(added.into(), text("/x?a=1&b=2&_wpnonce=nonce-go"));
        state.values.insert(checked.into(), Value::Int(1));
    });
    let url = crate::wp::wp_nonce_url("/x?a=1&amp;b=2", "go", "_wpnonce");
    assert_eq!(url, Ok("/x?a=1&amp;b=2&amp;_wpnonce=nonce-go".into()));
    assert_eq!(
        crate::wp::check_admin_referer("go", "_wpnonce"),
        Ok(Some(1))
    );
    host.state(|state| state.values.insert(checked.into(), Value::Bool(false)));
    assert_eq!(crate::wp::check_admin_referer("go", "_wpnonce"), Ok(None));
    // A host that holds no answer refuses the call.
    assert!(crate::wp::check_admin_referer("other", "_wpnonce").is_err());
    host.state(|state| state.fails.insert("auth.create-nonce"));
    let denied = Err(SdkError::Denied("the host refused the nonce".into()));
    let field = crate::wp::wp_nonce_field("switch_to_user_2", "_wpnonce", false);
    let url = crate::wp::wp_nonce_url("/x", "switch_to_olduser_1", "_wpnonce");
    assert_eq!(field, denied);
    assert_eq!(url, denied);
}

/// The users calls of SDK 0.8 answer what the host holds, and user meta
/// goes through the `meta` interface.
#[test]
fn users_are_the_host_s() {
    let host = host();
    let held = [
        ("wp_get_current_user", "c"),
        ("get_user_by[Text(\"id\"), Int(1)]", "i"),
        ("get_user_by[Text(\"slug\"), Text(\"admin\")]", "s"),
        ("get_user_by[Text(\"login\"), Text(\"admin\")]", "l"),
        ("get_user_by[Text(\"email\"), Text(\"a@b.test\")]", "e"),
        ("wp_rand[Int(1), Int(3)]", "x"),
    ];
    host.state(|state| {
        let held = held.map(|(name, value)| (name.to_string(), Value::from(value)));
        state.values.extend(held);
        state
            .values
            .insert("wp_rand[Int(5), Int(5)]".into(), Value::Int(5));
        state.user = 2;
    });
    let answers = [
        users::wp_get_current_user(),
        users::get_user_by_id(1),
        users::get_user_by_slug("admin"),
        users::get_user_by_login("admin"),
        users::get_user_by_email("a@b.test"),
    ];
    let expected = ["c", "i", "s", "l", "e"].map(|value| Ok(Value::from(value)));
    assert_eq!(answers, expected);
    assert_eq!(users::get_current_user_id(), 2);
    assert_eq!(users::wp_rand(5, 5), Ok(5));
    assert!(users::wp_rand(1, 3).is_err());
    let value = Value::from("v");
    assert_eq!(users::add_user_meta(2, "_ext", &value, false), Ok(Some(1)));
    assert_eq!(users::update_user_meta(2, "_ext", &value), Ok(false));
    let other = Value::from("w");
    assert_eq!(users::update_user_meta(2, "_ext", &other), Ok(true));
    assert_eq!(users::delete_user_meta(2, "_ext", None), Ok(true));
    assert_eq!(users::delete_user_meta(2, "_ext", None), Ok(false));
}

/// A helper whose host answer is not held, or whose call fails, gives the
/// error, whatever the step it was on.
#[test]
fn an_unheld_answer_is_an_error() {
    let host = host();
    assert!(ajax::check_ajax_referer("none", None).is_err());
    assert!(site::is_plugin_active("a/a.php").is_err());
    assert!(site::is_plugin_inactive("a/a.php").is_err());
    assert!(users::wp_rand(9, 9).is_err());
    assert!(crate::wp::wp_nonce_url("/x", "go", "_wpnonce").is_err());
    // No `REQUEST_URI`, then no `remove_query_arg()` answer, then no
    // `esc_url()` answer.
    assert!(crate::wp::wp_nonce_field("save", "_wpnonce", true).is_err());
    host.state(|state| {
        state
            .server
            .insert("REQUEST_URI".into(), Some(b"/x".to_vec()));
    });
    assert!(crate::wp::wp_referer_field().is_err());
    let removed = "remove_query_arg[Json(\"[\\\"_wp_http_referer\\\"]\"), Text(\"/x\")]";
    host.state(|state| state.values.insert(removed.into(), Value::from("/x")));
    assert!(crate::wp::wp_referer_field().is_err());
    host.state(|state| state.fails.insert("dates"));
    assert_eq!(dates::wp_date("Y", None), Err(failed("dates")));
}

/// The random values and the clock, while registering too, and a failing call.
#[test]
fn random_values_come_from_the_host() {
    let host = host();
    host.state(|state| {
        state.registering = true;
        state.now = 7;
    });
    assert_eq!(random::random_bytes(3), Ok(vec![0, 1, 2]));
    assert_eq!(random::random_bytes(2), Ok(vec![3, 4]));
    fn over<T>() -> Result<T, SdkError> {
        Err(SdkError::Invalid("at most 65536 at once".into()))
    }
    assert_eq!(random::random_bytes(65_537), over());
    assert_eq!(
        random::random_bytes(65_536).map(|bytes| bytes.len()),
        Ok(65_536)
    );
    assert_eq!(random::wp_rand(-5, -3), Ok(5));
    assert_eq!(
        random::wp_generate_password(3, true, true),
        Ok("xxx".into())
    );
    assert_eq!(random::wp_generate_password(65_537, false, false), over());
    let uuid = random::wp_generate_uuid4();
    assert_eq!(uuid, Ok("00000000-0000-4000-8000-000000000000".into()));
    assert_eq!(random::microtime(), (7, 0));
    assert_eq!(random::hrtime(), 7_000_000_000);
    host.state(|state| state.fails.insert("random.wp-rand"));
    assert_eq!(random::wp_rand(1, 2), Err(failed("random.wp-rand")));
}

/// A constant the host holds, one it does not, and a failing call.
#[test]
fn constants_come_from_the_host() {
    let host = host();
    host.state(|state| {
        let key = "constant[WC_REMOVE_ALL_DATA]".into();
        state.values.insert(key, Value::Bool(true))
    });
    assert_eq!(
        constants::get("WC_REMOVE_ALL_DATA"),
        Ok(Some(Value::Bool(true)))
    );
    assert_eq!(constants::get("EXT_UNSET"), Ok(None));
    host.state(|state| state.fails.insert("constants.get"));
    assert_eq!(constants::get("EXT_UNSET"), Err(failed("constants.get")));
}

/// An image editor's calls reach the host in order when it saves, and the
/// code of a `WP_Error` comes back.
#[test]
fn an_image_editor_saves_its_steps() {
    use crate::images::Editor;
    let host = host();
    let mut editor = Editor::of_attachment(7);
    editor
        .resize(300, 0, &true.into())
        .crop((1, 2), (3, 4), (5, 6));
    editor
        .rotate(90.0)
        .flip(true, false)
        .set_quality(60)
        .maybe_exif_rotate();
    let saved = Ok(Ok(r#"{"file":"logs/a.png"}"#.to_string()));
    assert_eq!(editor.save("logs/a.png"), saved);
    let editor = Editor::of_file("logs/a.png");
    assert_eq!(editor.save_attachment("{}", Some("b.png")), Ok(Ok(2)));
    let steps = "[(ImageCall::Resize, [Int(300), Int(0), Bool(true)]), \
        (ImageCall::Crop, [Int(1), Int(2), Int(3), Int(4), Int(5), Int(6)]), \
        (ImageCall::Rotate, [Float(90.0)]), \
        (ImageCall::Flip, [Bool(true), Bool(false)]), \
        (ImageCall::SetQuality, [Int(60)]), (ImageCall::MaybeExifRotate, [])]";
    let expected = [
        format!("save Int(7) {steps} logs/a.png"),
        r#"attach Text("logs/a.png") [] {} Some("b.png")"#.to_string(),
    ];
    assert_eq!(host.state(|state| state.edited.clone()), expected);
    host.state(|state| state.edit_error = Some("image_crop_error".into()));
    let error = "image_crop_error".to_string();
    assert_eq!(editor.save("logs/c.png"), Ok(Err(error.clone())));
    assert_eq!(editor.save_attachment("{}", None), Ok(Err(error)));
    host.state(|state| state.fails.insert("images.save"));
    assert_eq!(editor.save("logs/c.png"), Err(failed("images.save")));
}

/// The uploads calls reach the host with their arguments, in a request.
#[test]
fn uploads_are_placed_by_the_host() {
    let host = host();
    assert_eq!(uploads::copy_file("a.png", "b.png"), Ok(true));
    assert_eq!(uploads::insert_attachment("{}", "b.png"), Ok(2));
    assert_eq!(
        uploads::generate_attachment_metadata(2, "b.png"),
        Ok(Value::Int(2))
    );
    assert_eq!(uploads::protect_folder("logs", "deny from all"), Ok(()));
    let calls = host.state(|state| state.placed.clone());
    let expected = [
        "copy a.png b.png",
        "insert b.png {}",
        "generate 2 b.png",
        "protect logs deny from all",
    ];
    assert_eq!(calls, expected);
    host.state(|state| state.fails.insert("uploads.protect-folder"));
    let refused = uploads::protect_folder("logs", "deny from all");
    assert_eq!(refused, Err(failed("uploads.protect-folder")));
}

/// A file of the request is kept by its `tmp_name` only, in its folder.
#[test]
fn files_of_the_request_are_kept_by_the_host() {
    let host = host();
    host.state(|state| {
        state
            .uploads
            .insert("hyscribe-upload-1".into(), b"notes".to_vec());
    });
    host.state(|state| state.uploads.insert("up-2".into(), b"more".to_vec()));
    let kept = uploads::handle_upload("hyscribe-upload-1", "logs").unwrap();
    let json =
        r#"{"file":"logs/hyscribe-upload-1","url":"/logs/hyscribe-upload-1","type":"text\/plain"}"#;
    assert_eq!(kept, Ok(json.to_string()));
    assert_eq!(uploads::media_handle_upload("up-2", 4), Ok(Ok(2)));
    let gone = "Specified file failed upload test.".to_string();
    // A file kept is moved.
    assert_eq!(
        uploads::handle_upload("up-2", "logs"),
        Ok(Err(gone.clone()))
    );
    assert_eq!(
        uploads::handle_upload("/etc/passwd", ""),
        Ok(Err(gone.clone()))
    );
    assert_eq!(
        uploads::media_handle_upload("/etc/passwd", 0),
        Ok(Err(gone))
    );
    let sideloaded = uploads::sideload("logs", "a.css", b"a{}").unwrap();
    assert_eq!(uploads::put_file("logs/a.css", b"a{}"), Ok(true));
    assert_eq!(uploads::delete_file("logs/a.css"), Ok(true));
    let json = r#"{"file":"logs/a.css","url":"/logs/a.css","type":"text\/plain"}"#;
    assert_eq!(sideloaded, Ok(json.to_string()));
    let calls = host.state(|state| state.placed.clone());
    let expected = [
        "handle hyscribe-upload-1 logs",
        "media up-2 4",
        "handle up-2 logs",
        "handle /etc/passwd ",
        "media /etc/passwd 0",
        "sideload logs a.css 3",
        "put logs/a.css 3",
        "delete logs/a.css",
    ];
    assert_eq!(calls, expected);
    host.state(|state| state.fails.insert("uploads.handle-upload"));
    let refused = uploads::handle_upload("hyscribe-upload-1", "");
    assert_eq!(refused, Err(failed("uploads.handle-upload")));
    host.state(|state| state.fails.insert("uploads.media-handle-upload"));
    let refused = uploads::media_handle_upload("hyscribe-upload-1", 0);
    assert_eq!(refused, Err(failed("uploads.media-handle-upload")));
    host.state(|state| state.fails.insert("uploads.put-file"));
    assert_eq!(
        uploads::put_file("logs/a.css", b"a"),
        Err(failed("uploads.put-file"))
    );
    host.state(|state| state.fails.insert("uploads.delete-file"));
    assert_eq!(
        uploads::delete_file("logs/a.css"),
        Err(failed("uploads.delete-file"))
    );
    host.state(|state| state.handled = b"notes".to_vec());
    assert_eq!(uploads::read_handled(1, 2), Ok(b"ot".to_vec()));
    assert_eq!(uploads::read_handled(9, 2), Ok(Vec::new()));
    host.state(|state| state.fails.insert("uploads.read-handled"));
    let refused = uploads::read_handled(0, 1);
    assert_eq!(refused, Err(failed("uploads.read-handled")));
    host.state(|state| state.fails.insert("uploads.sideload"));
    let refused = uploads::sideload("logs", "a.css", b"a");
    assert_eq!(refused, Err(failed("uploads.sideload")));
}

/// `db::transaction()` of `work`.
fn unit(
    work: impl FnOnce(db::Begun) -> Result<db::Begun, SdkError> + 'static,
) -> Result<db::Begun, SdkError> {
    type Work = Box<dyn FnOnce(db::Begun) -> Result<db::Begun, SdkError>>;
    db::transaction::<_, _>(Box::new(work) as Work)
}

/// What `db::transaction()` did: its work kept or undone, refused in
/// another of the plugin's, and told when it is a savepoint.
#[test]
fn transactions() {
    let host = host();
    assert_eq!(unit(Ok), Ok(db::Begun::Transaction));
    host.state(|state| state.nested = true);
    let undone = unit(|begun| {
        assert_eq!(begun, db::Begun::Savepoint);
        unit(Ok)
    });
    assert_eq!(
        undone,
        Err(SdkError::Invalid("a transaction is open".into()))
    );
    host.state(|state| {
        assert_eq!(state.transactions, ["begin", "commit", "begin", "rollback"]);
        state.fails.insert("transactions.commit");
        state.fails.insert("transactions.rollback");
    });
    assert_eq!(unit(Ok), Err(failed("transactions.commit")));
    host.state(|state| state.transactions.clear());
    let lost = unit(|_| Err(SdkError::Denied("no".into())));
    assert_eq!(lost, Err(failed("transactions.rollback")));
    host.state(|state| state.fails.insert("transactions.begin"));
    assert_eq!(unit(Ok), Err(failed("transactions.begin")));
}

/// A declared index is there once, until it is dropped.
#[test]
fn core_table_indexes() {
    let host = host();
    let index = "comments.shop_type";
    assert_eq!(
        [db::add_index(index), db::add_index(index)],
        [Ok(true), Ok(false)]
    );
    host.state(|state| assert!(state.indexes.contains(index)));
    assert_eq!(
        [db::drop_index(index), db::drop_index(index)],
        [Ok(true), Ok(false)]
    );
}

/// A plugin's image sizes: added in `init` only.
#[test]
fn image_sizes_are_added_in_init() {
    use crate::image_sizes;
    let host = host();
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(image_sizes::add("wide", 1, 2, &Value::Bool(true)), denied);
    host.state(|state| state.registering = true);
    assert_eq!(image_sizes::add("wide", 1, 2, &Value::Bool(true)), Ok(()));
    host.state(|state| {
        assert_eq!(
            state.image_sizes,
            [("wide".into(), 1, 2, Value::Bool(true))]
        );
    });
}

/// PHP's own answers, as `WP_Widget` makes them.
#[test]
fn a_widget_s_fields_are_named_as_php_names_them() {
    use crate::widgets::{field_id, field_name};
    for (field, id, name) in [
        ("title", "widget-w-2-title", "widget-w[2][title]"),
        ("a[b]", "widget-w-2-a-b", "widget-w[2][a][b]"),
        ("a[]", "widget-w-2-a", "widget-w[2][a][]"),
        ("a[b][]", "widget-w-2-a-b", "widget-w[2][a][b][]"),
    ] {
        assert_eq!(field_id("w", "2", field), id);
        assert_eq!(field_name("w", "2", field), name);
    }
}

/// A plugin's widgets and page templates: added in `init` only; the
/// theme's parts are what the host printed.
#[test]
fn widgets_and_page_templates_are_added_in_init() {
    use crate::plugin_templates::{self, ThemePartKind};
    use crate::widgets;
    let host = host();
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(widgets::register("w", "W", "widget_w", "d", 3u32), denied);
    assert_eq!(widgets::register_form("w", 5u32, 6u32), denied);
    assert_eq!(plugin_templates::add("t.php", 4u32), denied);
    host.state(|state| state.registering = true);
    assert_eq!(widgets::register("w", "W", "widget_w", "d", 3u32), Ok(()));
    assert_eq!(widgets::register_form("w", 5u32, 6u32), Ok(()));
    assert_eq!(plugin_templates::add("t.php", 4u32), Ok(()));
    host.state(|state| {
        let widget = ("w".into(), "W".into(), "widget_w".into(), "d".into(), 3);
        assert_eq!(state.widgets, [widget]);
        assert_eq!(state.widget_forms, [("w".into(), 5, 6)]);
        assert_eq!(state.page_templates, [("t.php".into(), 4)]);
        state
            .printed
            .insert("theme-part[header]".into(), b"<h>".to_vec());
        state
            .printed
            .insert("theme-part[footer-big]".into(), b"<f>".to_vec());
    });
    let early = plugin_templates::theme_part(ThemePartKind::Header, None);
    assert_eq!(
        early,
        Err(SdkError::Failed("runs in a request, not in init".into()))
    );
    host.state(|state| state.registering = false);
    let header = plugin_templates::theme_part(ThemePartKind::Header, None);
    assert_eq!(header, Ok(b"<h>".to_vec()));
    let footer = plugin_templates::theme_part(ThemePartKind::Footer, Some("big"));
    assert_eq!(footer, Ok(b"<f>".to_vec()));
    let none = plugin_templates::theme_part(ThemePartKind::Footer, None);
    assert_eq!(none, Ok(Vec::new()));
    host.state(|state| {
        let printed = &mut state.printed;
        printed.insert("theme-part[sidebar-shop]".into(), b"<s>".to_vec());
    });
    let sidebar = plugin_templates::get_sidebar(Some("shop"));
    assert_eq!(sidebar, Ok(b"<s>".to_vec()));
    assert_eq!(
        format!("{:?}", ThemePartKind::Header),
        "ThemePartKind::Header"
    );
    assert_eq!(
        format!("{:?}", ThemePartKind::Footer),
        "ThemePartKind::Footer"
    );
}

/// A plugin's block templates: registered and unregistered in `init` only.
#[test]
fn block_templates_are_registered_in_init() {
    use crate::block_templates::{self, TemplateArgs};
    let host = host();
    let args = TemplateArgs {
        title: Some("Product".into()),
        content: b"<!-- wp:post-title /-->".to_vec(),
        ..TemplateArgs::default()
    };
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(
        block_templates::register("shop//single-product", &args),
        denied
    );
    assert_eq!(block_templates::unregister("shop//single-product"), denied);
    host.state(|state| state.registering = true);
    assert_eq!(
        block_templates::register("shop//single-product", &args),
        Ok(())
    );
    assert_eq!(block_templates::register("shop//page-cart", &args), Ok(()));
    host.state(|state| assert_eq!(state.block_templates.len(), 2));
    assert_eq!(block_templates::unregister("shop//single-product"), Ok(()));
    host.state(|state| {
        assert_eq!(
            state.block_templates,
            [("shop//page-cart".into(), args.clone())]
        );
    });
}

/// A plugin's template parts: registered in `init` only.
#[test]
fn block_template_parts_are_registered_in_init() {
    use crate::block_templates::{self, PartArgs};
    let host = host();
    let args = PartArgs {
        title: Some("Checkout Header".into()),
        area: Some("header".into()),
        content: b"<!-- wp:site-title /-->".to_vec(),
        ..PartArgs::default()
    };
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(
        block_templates::register_part("shop//checkout-header", &args),
        denied
    );
    host.state(|state| state.registering = true);
    assert_eq!(
        block_templates::register_part("shop//checkout-header", &args),
        Ok(())
    );
    host.state(|state| {
        assert_eq!(
            state.block_template_parts,
            [("shop//checkout-header".into(), args.clone())]
        );
    });
}

/// A token's HMAC crosses as hex, read back as its bytes; what is not hex,
/// or not whole bytes, fails.
#[test]
fn salt_hmacs_cross_as_hex() {
    let host = host();
    let values = [
        ("hmac_sha256_salt[Text(\"a\")]", text("00ff1a9B")),
        ("hmac_sha256_salt[Text(\"b\")]", text("0g")),
        ("hmac_sha256_salt[Text(\"c\")]", text("abc")),
        ("hmac_sha256_salt[Text(\"d\")]", Value::Int(1)),
        ("hmac_sha256_salt[Text(\"e\")]", text("g0")),
    ];
    host.state(|state| {
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    assert_eq!(format::hmac_sha256_salt("a"), Ok(vec![0, 255, 26, 155]));
    let not_hex = |hex: &str| Err(SdkError::Failed(format!("{hex} is not hex")));
    assert_eq!(format::hmac_sha256_salt("b"), not_hex("0g"));
    assert_eq!(format::hmac_sha256_salt("c"), not_hex("abc"));
    assert_eq!(format::hmac_sha256_salt("e"), not_hex("g0"));
    let not_text = SdkError::Failed("Int(1) is not text".into());
    assert_eq!(format::hmac_sha256_salt("d"), Err(not_text));
}

/// Dashboard widgets and admin bar items (SDK 0.9) are kept as given, in
/// `init` only.
#[test]
fn dashboard_widgets_and_bar_nodes() {
    let host = host();
    let denied = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(
        admin::add_dashboard_widget("w", "W", Cb::Append, "read", ("", "")),
        denied
    );
    assert_eq!(
        admin::add_admin_bar_node(("n", ""), ("N", "/"), "", ("both", 5)),
        denied
    );
    host.state(|state| state.registering = true);
    let added = [
        admin::add_dashboard_widget("w", "W", Cb::Append, "read", ("side", "high")),
        admin::add_admin_bar_node(
            ("n", "site-name"),
            ("N", "/n/"),
            "edit_posts",
            ("front", 31),
        ),
    ];
    assert!(added.iter().all(Result::is_ok));
    assert_eq!(admin::set_admin_bar_node_class("n", "open"), Ok(()));
    assert_eq!(admin::set_admin_bar_node_class("other", "x"), Ok(()));
    host.state(|state| {
        let widget = crate::test::Widget {
            id: "w".into(),
            name: "W".into(),
            callback: Cb::Append as u32,
            capability: "read".into(),
            context: "side".into(),
            priority: "high".into(),
        };
        assert_eq!(state.dashboard_widgets, [widget]);
        let node = crate::test::BarNode {
            id: "n".into(),
            parent: "site-name".into(),
            title: "N".into(),
            href: "/n/".into(),
            capability: "edit_posts".into(),
            screens: "front".into(),
            priority: 31,
            class: "open".into(),
        };
        assert_eq!(state.bar_nodes, [node]);
    });
}

/// Meta boxes (SDK 0.10) are kept as given in `init` and in a request alike.
#[test]
fn meta_boxes_are_kept_in_init_and_in_requests() {
    let host = host();
    let posts = ["post".to_string()];
    for registering in [true, false] {
        host.state(|state| state.registering = registering);
        assert_eq!(
            admin::add_meta_box("b", "B", Cb::Append, &posts, ("side", "high")),
            Ok(())
        );
        assert_eq!(admin::remove_meta_box("b", &posts, "side"), Ok(()));
    }
    host.state(|state| {
        let added = crate::test::MetaBox {
            id: "b".into(),
            title: "B".into(),
            callback: Cb::Append as u32,
            screens: vec!["post".into()],
            context: "side".into(),
            priority: "high".into(),
        };
        assert_eq!(state.meta_boxes, [added.clone(), added]);
        let gone = (
            "b".to_string(),
            vec!["post".to_string()],
            "side".to_string(),
        );
        assert_eq!(state.removed_meta_boxes, [gone.clone(), gone]);
        state.fails.insert("admin.add-meta-box");
        state.fails.insert("admin.remove-meta-box");
    });
    let failed = |call: &str| Err(SdkError::Failed(format!("{call} failed in the test host")));
    assert_eq!(
        admin::add_meta_box("c", "C", Cb::Append, &posts, ("", "")),
        failed("admin.add-meta-box")
    );
    assert_eq!(
        admin::remove_meta_box("c", &posts, "side"),
        failed("admin.remove-meta-box")
    );
    host.state(|state| assert_eq!(state.meta_boxes.len(), 2));
}

/// Help tabs and the sidebar (SDK 0.10) are kept as given, in a request only.
#[test]
fn help_is_kept_in_requests_only() {
    let host = host();
    host.state(|state| state.registering = true);
    let refused = Err(SdkError::Failed("runs in a request, not in init".into()));
    assert_eq!(admin::add_help_tab("t", "T", "<p>C</p>", 5), refused);
    assert_eq!(admin::set_help_sidebar("<p>S</p>"), refused);
    host.state(|state| state.registering = false);
    assert_eq!(admin::add_help_tab("t", "T", "<p>C</p>", 5), Ok(()));
    assert_eq!(admin::set_help_sidebar("<p>S</p>"), Ok(()));
    host.state(|state| {
        let tab = crate::test::HelpTab {
            id: "t".into(),
            title: "T".into(),
            content: "<p>C</p>".into(),
            priority: 5,
        };
        assert_eq!(state.help_tabs, [tab]);
        assert_eq!(state.help_sidebar.as_deref(), Some("<p>S</p>"));
    });
}

/// A plugin's patterns and categories are kept by the test host, the last of
/// a name kept, until taken out.
#[test]
fn block_patterns_are_registered_and_taken_out() {
    use crate::block_patterns as patterns;
    let host = host();
    for args in ["{}", "{\"title\":\"Hero\"}"] {
        assert_eq!(patterns::register("demo/hero", args), Ok(()));
        assert_eq!(patterns::register_category("demo", args), Ok(()));
    }
    host.state(|state| {
        let hero = "{\"title\":\"Hero\"}".to_string();
        assert_eq!(state.block_patterns, [("demo/hero".into(), hero.clone())]);
        assert_eq!(state.pattern_categories, [("demo".into(), hero)]);
    });
    assert_eq!(patterns::unregister("demo/none"), Ok(false));
    assert_eq!(patterns::unregister("demo/hero"), Ok(true));
    assert_eq!(patterns::unregister("demo/hero"), Ok(false));
    assert_eq!(patterns::unregister_category("demo"), Ok(true));
    assert_eq!(patterns::unregister_category("demo"), Ok(false));
}

/// The Interactivity API's state and configuration are kept by the test
/// host as sent, and a read answers an empty list.
#[test]
fn interactivity_calls_reach_the_host() {
    use crate::interactivity;
    let host = host();
    assert_eq!(
        interactivity::state("demo/cart", Some("[1]")),
        Ok("[1]".into())
    );
    assert_eq!(interactivity::state("demo/cart", None), Ok("[]".into()));
    assert_eq!(
        interactivity::config("demo/cart", Some("{}")),
        Ok("{}".into())
    );
    host.state(|state| {
        let seen = |kind: &str, data: Option<&str>| {
            (
                kind.to_string(),
                "demo/cart".to_string(),
                data.map(Into::into),
            )
        };
        assert_eq!(
            state.interactivity,
            [
                seen("state", Some("[1]")),
                seen("state", None),
                seen("config", Some("{}"))
            ]
        );
    });
    assert_eq!(interactivity::derive("demo/cart", "a.b", 4u32), Ok(()));
    host.state(|state| {
        assert_eq!(state.derived, [("demo/cart".into(), "a.b".into(), 4)]);
    });
    host.state(|state| state.fails.insert("interactivity.config"));
    assert_eq!(
        interactivity::config("demo/cart", None),
        Err(failed("interactivity.config"))
    );
    host.state(|state| state.registering = true);
    assert_eq!(
        interactivity::state("demo/cart", None),
        Err(SdkError::Failed("runs in a request, not in init".into()))
    );
}

/// `wp_interactivity_data_wp_context()`: the namespace escaped and first,
/// the context's strings escaped as the `JSON_HEX_*` flags escape them, and
/// an empty context `{}`.
#[test]
fn the_context_attribute_is_escaped_as_php_escapes_it() {
    use crate::interactivity::data_wp_context;
    assert_eq!(
        data_wp_context(r#"{"a":1}"#, "x/y"),
        "data-wp-context='x/y::{\"a\":1}'"
    );
    assert_eq!(
        data_wp_context(r#"{"n":"a\"b'c<d>e&f\\gé"}"#, "a\"b"),
        r#"data-wp-context='a&quot;b::{"n":"a\u0022b\u0027c\u003Cd\u003Ee\u0026f\\gé"}'"#
    );
    for empty in ["", "{}", "[]", " null "] {
        assert_eq!(data_wp_context(empty, ""), "data-wp-context='{}'");
    }
}

/// `not_handled()` sends the page the host draws as a `501` that no one
/// caches, from a page view or an Ajax action alike.
#[test]
fn not_handled_sends_the_hosts_page() {
    use crate::rewrite;
    let host = host();
    let unserved = SdkError::Invalid("not_handled_page is not served by the test host".into());
    assert_eq!(rewrite::not_handled(), Err(unserved));
    host.state(|state| {
        state
            .values
            .insert("not_handled_page".into(), Value::Int(1))
    });
    let no_page = SdkError::Failed("Int(1) is no page".into());
    assert_eq!(rewrite::not_handled(), Err(no_page));
    host.state(|state| {
        state
            .values
            .insert("not_handled_page".into(), text("<p>No</p>"))
    });
    let headers = [
        ("Content-Type", "text/html; charset=UTF-8"),
        ("Expires", "Wed, 11 Jan 1984 05:00:00 GMT"),
        (
            "Cache-Control",
            "no-cache, must-revalidate, max-age=0, no-store, private",
        ),
    ]
    .map(|(name, value)| (name.to_string(), value.to_string()))
    .to_vec();
    let sent = Some(Answer::Sent(501, headers, b"<p>No</p>".to_vec()));
    assert_eq!(rewrite::not_handled(), Ok(()));
    assert_eq!(host.state(|state| state.answer.take()), sent);
    assert_eq!(ajax::not_handled(), Ok(()));
    assert_eq!(host.state(|state| state.answer.take()), sent);
}

/// The taxonomies and terms an extension discovers cross by name, a bool
/// as a bool and the rest as JSON.
#[test]
fn taxonomies_cross_by_name() {
    let host = host();
    let json = |json: &str| Value::Json(json.into());
    let values = [
        ("taxonomy_exists[Text(\"category\")]", Value::Bool(true)),
        ("taxonomy_exists[Text(\"nope\")]", Value::Bool(false)),
        ("taxonomy_exists[Text(\"odd\")]", Value::Int(1)),
        (
            "get_taxonomy[Text(\"category\")]",
            json("{\"name\":\"category\"}"),
        ),
        ("get_taxonomy[Text(\"nope\")]", Value::Bool(false)),
        (
            "get_taxonomies[Json(\"{}\"), Text(\"names\")]",
            json("[\"category\"]"),
        ),
        (
            "get_object_taxonomies[Text(\"post\"), Text(\"objects\")]",
            json("{\"category\":{}}"),
        ),
        (
            "get_term_by[Text(\"slug\"), Text(\"a\"), Text(\"category\")]",
            json("{\"term_id\":1}"),
        ),
        (
            "get_term_by[Text(\"id\"), Int(9), Text(\"category\")]",
            Value::Bool(false),
        ),
        (
            "get_term_children[Int(3), Text(\"category\")]",
            json("[4,5]"),
        ),
    ];
    host.state(|state| {
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    assert_eq!(reads::taxonomy_exists("category"), Ok(true));
    assert_eq!(reads::taxonomy_exists("nope"), Ok(false));
    let odd = SdkError::Failed("Int(1) is no bool".into());
    assert_eq!(reads::taxonomy_exists("odd"), Err(odd));
    assert!(reads::taxonomy_exists("unserved").is_err());
    assert_eq!(
        reads::get_taxonomy("category"),
        Ok(json("{\"name\":\"category\"}"))
    );
    assert_eq!(reads::get_taxonomy("nope"), Ok(Value::Bool(false)));
    assert_eq!(
        reads::get_taxonomies("{}", "names"),
        Ok(json("[\"category\"]"))
    );
    let objects = reads::get_object_taxonomies("post", "objects");
    assert_eq!(objects, Ok(json("{\"category\":{}}")));
    let by_slug = reads::get_term_by("slug", &text("a"), "category");
    assert_eq!(by_slug, Ok(json("{\"term_id\":1}")));
    let none = reads::get_term_by("id", &Value::Int(9), "category");
    assert_eq!(none, Ok(Value::Bool(false)));
    let below = reads::get_term_children(3, "category");
    assert_eq!(below, Ok(json("[4,5]")));
}

/// The post types the manifest reads cross by name and by their filters.
#[test]
fn post_types_cross_by_name() {
    let host = host();
    let json = |json: &str| Value::Json(json.into());
    let values = [
        (
            "get_post_type_object[Text(\"book\")]",
            json("{\"name\":\"book\"}"),
        ),
        ("get_post_type_object[Text(\"nope\")]", Value::Bool(false)),
        (
            "get_post_types[Json(\"{\\\"public\\\":true}\"), Text(\"names\")]",
            json("{\"book\":\"book\"}"),
        ),
    ];
    host.state(|state| {
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    let book = reads::get_post_type_object("book");
    assert_eq!(book, Ok(json("{\"name\":\"book\"}")));
    let none = reads::get_post_type_object("nope");
    assert_eq!(none, Ok(Value::Bool(false)));
    assert!(reads::get_post_type_object("unserved").is_err());
    let names = reads::get_post_types("{\"public\":true}", "names");
    assert_eq!(names, Ok(json("{\"book\":\"book\"}")));
}

/// Any user's capabilities cross as a bool, the user as a PHP integer.
#[test]
fn another_user_s_capabilities_cross_as_a_bool() {
    let host = host();
    let values = [
        ("user_can[Int(2), Text(\"edit_posts\")]", Value::Bool(true)),
        (
            "user_can[Int(2), Text(\"edit_post\"), Int(5)]",
            Value::Bool(false),
        ),
        (
            "user_can[Int(9223372036854775807), Text(\"read\")]",
            Value::Int(1),
        ),
    ];
    host.state(|state| {
        let values = values.map(|(name, value)| (name.to_string(), value));
        state.values.extend(values);
    });
    assert_eq!(users::user_can(2, "edit_posts", &[]), Ok(true));
    assert_eq!(users::user_can(2, "edit_post", &[Value::Int(5)]), Ok(false));
    let odd = SdkError::Failed("Int(1) is no bool".into());
    assert_eq!(users::user_can(u64::MAX, "read", &[]), Err(odd));
    assert!(users::user_can(3, "read", &[]).is_err());
}

#[test]
fn the_current_screen_is_the_state_s() {
    let host = host();
    assert_eq!(admin::get_current_screen(), None);
    let screen = admin::Screen {
        id: "edit-post".into(),
        base: "edit".into(),
        post_type: "post".into(),
        ..admin::Screen::default()
    };
    host.state(|state| state.screen = Some(screen.clone()));
    assert_eq!(admin::get_current_screen(), Some(screen));
}
